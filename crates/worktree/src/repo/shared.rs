//! One `git status` for callers who ask at once: the top bar's branch and
//! the Git panel both read it on every change git reports.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ovra_core::protocol::git::RepoStatus;
use ovra_core::services::{BoxFuture, Result};

type Answer = Result<Option<RepoStatus>>;

/// Per repository folder, callers take numbers as they ask. A run that
/// started after a caller asked answers that caller too, so callers at once
/// cost at most two runs: the one under way, then one for all who waited.
#[derive(Debug, Default)]
pub(super) struct SharedStatus(Mutex<HashMap<PathBuf, Arc<Slot>>>);

#[derive(Debug, Default)]
struct Slot {
    asked: AtomicU64,
    /// The last run: the highest number taken before it started, and its answer.
    last: tokio::sync::Mutex<Option<(u64, Answer)>>,
}

impl SharedStatus {
    pub(super) async fn read(
        &self,
        root: PathBuf,
        run: impl FnOnce(PathBuf) -> BoxFuture<'static, Answer>,
    ) -> Answer {
        let slot = Arc::clone(
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(root.clone())
                .or_default(),
        );
        let mine = slot.asked.fetch_add(1, Ordering::SeqCst) + 1;
        let mut last = slot.last.lock().await;
        if let Some((covers, answer)) = last.as_ref()
            && *covers >= mine
        {
            return answer.clone();
        }
        let covers = slot.asked.load(Ordering::SeqCst);
        let answer = run(root).await;
        *last = Some((covers, answer.clone()));
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tokio::sync::Notify;

    #[tokio::test]
    async fn callers_at_once_share_the_next_run() {
        let shared = Arc::new(SharedStatus::default());
        let runs = Arc::new(AtomicUsize::new(0));
        let go = Arc::new(Notify::new());
        let read = |shared: Arc<SharedStatus>| {
            let (runs, go) = (Arc::clone(&runs), Arc::clone(&go));
            tokio::spawn(async move {
                shared
                    .read(PathBuf::from("/repo"), move |_| {
                        Box::pin(async move {
                            let n = runs.fetch_add(1, Ordering::SeqCst) + 1;
                            go.notified().await;
                            Ok(Some(RepoStatus {
                                branch: Some(format!("run-{n}")),
                                ..RepoStatus::default()
                            }))
                        })
                    })
                    .await
            })
        };
        let first = read(Arc::clone(&shared));
        while runs.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        // Asked while the first run was under way: it may miss their change.
        let later = [read(Arc::clone(&shared)), read(Arc::clone(&shared))];
        tokio::task::yield_now().await;
        go.notify_one();
        let branch = |a: std::result::Result<Answer, tokio::task::JoinError>| {
            a.expect("joins").expect("reads").and_then(|s| s.branch)
        };
        assert_eq!(branch(first.await).as_deref(), Some("run-1"));
        while runs.load(Ordering::SeqCst) < 2 {
            tokio::task::yield_now().await;
        }
        go.notify_one();
        for answer in later {
            assert_eq!(branch(answer.await).as_deref(), Some("run-2"));
        }
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }
}
