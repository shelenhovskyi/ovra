//! The only ways a test waits for other tasks, threads or processes
//! (`scripts/check_test_waits.py` keeps every other `yield_now` out).
//!
//! A wait for something to happen looks at it, not at a count of
//! scheduler turns: [`until`] and its kin give other tasks turns until the
//! condition holds, and fail after [`LIMIT`] of real time naming what never
//! came. A count of turns runs out on a loaded machine, where the work
//! behind the condition (a blocking thread, a process, git) is slower.
//!
//! A check that something does NOT happen has no condition to wait on: it
//! uses [`settle`] (or [`stays`]), which gives every ready task [`TURNS`]
//! turns first. That proves nothing about work in another thread or
//! process: wait for that work to end (with [`until`]) before settling.
//! [`a_turn`] steps two futures joined in one task in a known order.

use std::time::{Duration, Instant};

/// How long a wait looks before it fails: real time, so a paused tokio
/// clock does not stop it, and under the 3 s a test may run
/// (`.config/nextest.toml`), so the failure names what never came.
pub const LIMIT: Duration = Duration::from_secs(2);

/// The turns [`settle`] gives other tasks: more than any chain of tasks
/// in the tests needs to hand a value on without waiting for a thread, a
/// process or the clock.
pub const TURNS: usize = 100;

/// Waits until `done` holds, giving other tasks turns between looks.
///
/// # Panics
/// After [`LIMIT`] of real time, naming `what`.
pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    until_some(what, || done().then_some(())).await;
}

/// Waits until `found` gives a value, and returns it.
///
/// # Panics
/// After [`LIMIT`] of real time, naming `what`.
pub async fn until_some<T>(what: &str, found: impl FnMut() -> Option<T>) -> T {
    within(LIMIT, what, found).await
}

async fn within<T>(limit: Duration, what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let begun = Instant::now();
    loop {
        if let Some(value) = found() {
            return value;
        }
        assert!(begun.elapsed() < limit, "waited {limit:?} for {what}");
        tokio::task::yield_now().await;
    }
}

/// [`until`] for a look that is itself async (a request to the core, a read).
///
/// # Panics
/// After [`LIMIT`] of real time, naming `what`.
pub async fn until_async(what: &str, mut done: impl AsyncFnMut() -> bool) {
    until_some_async(what, async || done().await.then_some(())).await;
}

/// [`until_some`] for a look that is itself async.
///
/// # Panics
/// After [`LIMIT`] of real time, naming `what`.
pub async fn until_some_async<T>(what: &str, mut found: impl AsyncFnMut() -> Option<T>) -> T {
    let begun = Instant::now();
    loop {
        if let Some(value) = found().await {
            return value;
        }
        assert!(begun.elapsed() < LIMIT, "waited {LIMIT:?} for {what}");
        tokio::task::yield_now().await;
    }
}

/// [`until`] for a test without a tokio runtime: waits on another thread
/// or a process, letting other threads run between looks.
///
/// # Panics
/// After [`LIMIT`] of real time, naming `what`.
pub fn until_blocking(what: &str, done: impl FnMut() -> bool) {
    blocking_within(LIMIT, what, done);
}

fn blocking_within(limit: Duration, what: &str, mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(begun.elapsed() < limit, "waited {limit:?} for {what}");
        std::thread::yield_now();
    }
}

/// Gives every ready task [`TURNS`] turns: before a check that something
/// did NOT happen, or for in-memory work that leaves nothing to look at.
/// Never a wait for a thread, a process or the clock: use [`until`].
pub async fn settle() {
    for _ in 0..TURNS {
        tokio::task::yield_now().await;
    }
}

/// Gives up exactly one turn: steps a future joined with a fake that takes
/// one turn too (`MemoryWorktrees::slow_snapshot`), so the two interleave
/// in a known order. Never a wait for another task: use [`until`] or
/// [`settle`].
pub async fn a_turn() {
    tokio::task::yield_now().await;
}

/// Checks that `holds` stays true while every ready task gets [`TURNS`]
/// turns: a check that something does NOT happen, made after every turn.
///
/// # Panics
/// On the first turn after which `holds` is false, naming `what`.
pub async fn stays(what: &str, mut holds: impl FnMut() -> bool) {
    for turn in 0..TURNS {
        assert!(holds(), "{what} changed after {turn} turns");
        tokio::task::yield_now().await;
    }
    assert!(holds(), "{what} changed after {TURNS} turns");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn until_returns_once_another_task_made_it_true() {
        let seen = Arc::new(AtomicUsize::new(0));
        let task = tokio::spawn({
            let seen = Arc::clone(&seen);
            async move {
                for _ in 0..3 {
                    tokio::task::yield_now().await;
                }
                seen.store(1, Ordering::SeqCst);
            }
        });
        until("the task's mark", || seen.load(Ordering::SeqCst) == 1).await;
        task.await.expect("task");
        until_async("an async look", async || true).await;
        let value = until_some_async("a value", async || Some(7)).await;
        assert_eq!(value, 7);
    }

    const SHORT: Duration = Duration::from_millis(5);

    #[tokio::test(start_paused = true)]
    #[should_panic(expected = "waited 5ms for a mark that never comes")]
    async fn a_wait_fails_naming_what_never_came_even_with_the_clock_paused() {
        within(SHORT, "a mark that never comes", || None::<()>).await;
    }

    #[test]
    #[should_panic(expected = "waited 5ms for a thread's mark")]
    fn a_blocking_wait_fails_naming_what_never_came() {
        blocking_within(SHORT, "a thread's mark", || false);
    }

    #[tokio::test]
    async fn stays_fails_on_the_turn_the_thing_happened() {
        let seen = Arc::new(AtomicUsize::new(0));
        tokio::spawn({
            let seen = Arc::clone(&seen);
            async move { seen.store(1, Ordering::SeqCst) }
        });
        let caught = tokio::spawn(async move {
            stays("the mark", || seen.load(Ordering::SeqCst) == 0).await;
        })
        .await;
        let panic = caught.expect_err("it changed").into_panic();
        let text = panic.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(text.starts_with("the mark changed after"), "{text}");
    }
}
