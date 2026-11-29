use std::path::Path;
use std::sync::Arc;

use tokio::sync::broadcast;

use super::*;
use crate::fakes::MemoryWorktrees;

const DIR: &str = "/p";

fn watch() -> ProjectId {
    ProjectId("p1".into())
}

fn files_changed() -> FsEvent {
    FsEvent::FilesChanged {
        project: watch(),
        added: Vec::new(),
        removed: Vec::new(),
        version: 1,
    }
}

/// Looks of `DIR` watched as `p1`, with the sender of its events.
fn watched() -> (Arc<Looks>, broadcast::Sender<Event>) {
    let looks = Arc::new(Looks::default());
    let (tx, rx) = broadcast::channel(4);
    looks.watching(DIR.into(), watch(), rx);
    (looks, tx)
}

/// Lets the reader task take what was sent.
async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

async fn shown(looks: &Looks, wt: &MemoryWorktrees) -> String {
    looks.shown(wt, Path::new(DIR)).await.expect("look")
}

#[tokio::test]
async fn a_look_is_kept_until_the_watch_reports_a_change() {
    let wt = MemoryWorktrees::default();
    wt.put(DIR, "a.rs", "one");
    let (looks, tx) = watched();

    // Before the watch walked the folder, nothing is kept.
    let first = shown(&looks, &wt).await;
    wt.put(DIR, "a.rs", "two");
    let second = shown(&looks, &wt).await;
    assert_ne!(first, second);

    tx.send(files_changed().into()).expect("send");
    settle().await;
    let kept = shown(&looks, &wt).await;
    // Unreported, the change below is not seen: the look is reused.
    wt.put(DIR, "a.rs", "three");
    assert_eq!(shown(&looks, &wt).await, kept);

    // Another watch's change and other events change nothing.
    let other = FsEvent::Changed {
        project: ProjectId("p2".into()),
        paths: vec!["a.rs".into()],
    };
    tx.send(other.into()).expect("send");
    settle().await;
    assert_eq!(shown(&looks, &wt).await, kept);

    for event in [
        FsEvent::Changed {
            project: watch(),
            paths: vec!["a.rs".into()],
        },
        FsEvent::GitChanged { project: watch() },
    ] {
        wt.put(DIR, "a.rs", &format!("{event:?}"));
        let before = shown(&looks, &wt).await;
        tx.send(event.into()).expect("send");
        settle().await;
        let after = shown(&looks, &wt).await;
        assert_ne!(after, before, "a change is seen");
        wt.put(DIR, "a.rs", "later");
        assert_eq!(shown(&looks, &wt).await, after, "and kept again");
    }
}

/// `looks` reads `DIR` anew.
async fn fresh(looks: &Looks, wt: &MemoryWorktrees, n: usize) {
    let a = shown(looks, wt).await;
    wt.put(DIR, "a.rs", &n.to_string());
    assert_ne!(shown(looks, wt).await, a, "case {n}");
}

#[tokio::test]
async fn polled_folders_lost_events_and_ended_watches_keep_nothing() {
    let wt = MemoryWorktrees::default();
    wt.put(DIR, "a.rs", "zero");
    let dir = Path::new(DIR);

    // Beyond the watch limit.
    let (looks, _tx) = watched();
    looks.heard(dir, Some(&files_changed()));
    looks.heard(
        dir,
        Some(&FsEvent::WatchLimited {
            project: watch(),
            unwatched: 3,
        }),
    );
    fresh(&looks, &wt, 1).await;
    // Everything watched again.
    looks.heard(
        dir,
        Some(&FsEvent::WatchLimited {
            project: watch(),
            unwatched: 0,
        }),
    );
    let kept = shown(&looks, &wt).await;
    wt.put(DIR, "a.rs", "unreported");
    assert_eq!(shown(&looks, &wt).await, kept);

    // Events lost (a lagging reader).
    looks.heard(dir, None);
    assert_ne!(shown(&looks, &wt).await, kept);

    // The watch ended: by the core, or its events stopped.
    looks.unwatched(&watch());
    fresh(&looks, &wt, 2).await;
    let (looks, tx) = watched();
    tx.send(files_changed().into()).expect("send");
    settle().await;
    drop(tx);
    settle().await;
    fresh(&looks, &wt, 3).await;
}

#[tokio::test(start_paused = true)]
async fn a_kept_look_expires() {
    let wt = MemoryWorktrees::default();
    wt.put(DIR, "a.rs", "one");
    let (looks, _tx) = watched();
    looks.heard(Path::new(DIR), Some(&files_changed()));
    let kept = shown(&looks, &wt).await;
    wt.put(DIR, "a.rs", "info/exclude changed, say");
    tokio::time::advance(MAX_AGE - Duration::from_millis(1)).await;
    assert_eq!(shown(&looks, &wt).await, kept);
    tokio::time::advance(Duration::from_millis(1)).await;
    assert_ne!(shown(&looks, &wt).await, kept);
}

#[tokio::test]
async fn a_change_while_looking_is_not_kept() {
    let wt = MemoryWorktrees::default();
    wt.put(DIR, "a.rs", "one");
    let (looks, _tx) = watched();
    let dir = Path::new(DIR);
    looks.heard(dir, Some(&files_changed()));
    // The fake's slow look yields once: the change lands in between.
    wt.slow_snapshot
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let looking = looks.take(&wt, dir);
    let change = async {
        tokio::task::yield_now().await;
        looks.heard(dir, Some(&FsEvent::GitChanged { project: watch() }));
    };
    let (taken, ()) = tokio::join!(looking, change);
    taken.expect("look");
    assert_eq!(looks.kept(dir), None);
}
