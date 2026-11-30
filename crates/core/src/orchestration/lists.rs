//! One `review.list` reading for requests that wait at the same time.
//!
//! Reviews, the agents panel and the task view each read `review.list` on
//! every `review.changed` and `fs.changed`, and a reading snapshots every
//! open item's worktree. A request that arrives while a reading runs waits
//! for it and then takes the next reading, together with every other
//! request that waited: that reading starts after they all arrived, so it
//! shows each of them the project as it was then or later.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::protocol::projects::ProjectId;
use crate::protocol::review::ReviewItem;
use crate::services::Result;

#[derive(Debug, Default)]
pub(crate) struct Lists {
    turns: Mutex<HashMap<ProjectId, Arc<Turn>>>,
}

#[derive(Debug, Default)]
struct Turn {
    /// Numbers the requests in the order they arrived.
    asked: AtomicU64,
    /// The last reading: the number of the first request that arrived after
    /// it started, and what it read.
    last: tokio::sync::Mutex<Option<(u64, Result<Vec<ReviewItem>>)>>,
}

impl Lists {
    /// What `read` gives for `project`, from a reading that started after
    /// this call.
    pub(crate) async fn read<F, R>(&self, project: &ProjectId, read: F) -> Result<Vec<ReviewItem>>
    where
        F: FnOnce() -> R,
        R: Future<Output = Result<Vec<ReviewItem>>>,
    {
        let turn = {
            let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(turns.entry(project.clone()).or_default())
        };
        let mine = turn.asked.fetch_add(1, Ordering::SeqCst);
        let mut last = turn.last.lock().await;
        if let Some((after, read)) = last.as_ref()
            && *after > mine
        {
            return read.clone();
        }
        let after = turn.asked.load(Ordering::SeqCst);
        let got = read().await;
        *last = Some((after, got.clone()));
        got
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[tokio::test]
    async fn requests_that_wait_together_share_the_next_reading() {
        let lists = Lists::default();
        let project = ProjectId("p1".into());
        let readings = AtomicUsize::new(0);
        let (go, wait) = tokio::sync::oneshot::channel::<()>();
        let read = || async {
            readings.fetch_add(1, Ordering::SeqCst);
            Ok(Vec::new())
        };
        // The first reading holds on until the others have arrived.
        let first = lists.read(&project, || async {
            let _ = wait.await;
            readings.fetch_add(1, Ordering::SeqCst);
            Ok(Vec::new())
        });
        let release = async {
            let _ = go.send(());
        };
        // Polled in order: the first takes the reading, the next two wait.
        let (a, b, c, ()) = tokio::join!(
            first,
            lists.read(&project, read),
            lists.read(&project, read),
            release
        );
        assert!(a.is_ok() && b.is_ok() && c.is_ok());
        // One reading for the first, one for both that waited.
        assert_eq!(readings.load(Ordering::SeqCst), 2);
        // A request after them all reads again.
        assert!(lists.read(&project, read).await.is_ok());
        assert_eq!(readings.load(Ordering::SeqCst), 3);
    }
}
