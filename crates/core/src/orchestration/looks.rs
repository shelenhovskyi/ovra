//! Looks of watched folders kept between review readings.
//!
//! `Worktrees::look` reads the whole working tree (about 90 ms on 100k
//! files), and Reviews read it for every open item on every `review.list`
//! and `review.diff`. While a folder is watched (an open project's checkout,
//! a running worker's worktree) its look is kept until the watch reports
//! any change there, so those readings reuse it.
//!
//! Only what is shown reads a kept look ([`Looks::shown`]). Whatever
//! decides (keep, undo, discard a part, bring in changes) takes its own
//! look or snapshot and checks it against what the person saw
//! (fingerprints, the hunk's lines), so a look kept a moment too long can
//! only show an older diff, never keep or undo the wrong one.
//!
//! A look is kept only when it started after the watch walked the whole
//! folder (before that, a change in a folder not yet watched has no event)
//! and no change was reported while it was taken. A folder with folders
//! beyond the OS watch limit (polled, so changes arrive late) keeps none.
//! Every `review.changed` drops all kept looks before clients hear it
//! (`Core::emit`): a worker's change is announced by its watch, and Ovra's
//! own writes (a discarded part, Discard, Bring in changes) by the
//! decision, so the reading that follows never reuses an older look.
//!
//! A kept look is dropped after [`MAX_AGE`] whatever happens, for changes
//! no watch reports: `.git/info/exclude` and the global excludes file,
//! folders the file watcher skips but git does not (`.ignore` files),
//! tracked files in ignored folders, events the OS dropped, and a
//! worker's index, which lies outside its worktree.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::broadcast;
use tokio::time::Instant;

use crate::protocol::Event;
use crate::protocol::fs::FsEvent;
use crate::protocol::projects::ProjectId;
use crate::services::{Result, Worktrees};

/// How long a kept look may be reused.
pub(super) const MAX_AGE: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
pub(crate) struct Looks {
    slots: Mutex<HashMap<PathBuf, Slot>>,
    /// Hands out generations: one counter for every slot, so a look taken
    /// under an earlier watch of the same folder never matches a later one.
    generations: std::sync::atomic::AtomicU64,
}

#[derive(Debug)]
struct Slot {
    /// The watch's id, as its events name it.
    watch: ProjectId,
    /// Changes with every change reported in the folder.
    generation: u64,
    /// The watch walked the whole folder.
    walked: bool,
    /// Some folders are polled: changes arrive late.
    limited: bool,
    kept: Option<(String, Instant)>,
    /// Stops the task that reads the watch's events.
    reader: Option<tokio::task::AbortHandle>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            reader.abort();
        }
    }
}

impl Looks {
    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn generation(&self) -> u64 {
        self.generations
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    /// A review item changed: no kept look is reused from now on.
    pub(crate) fn forget_all(&self) {
        let mut slots = self.lock();
        for slot in slots.values_mut() {
            slot.changed(self.generation());
        }
    }

    /// `dir` is watched as `watch`, whose events arrive on `events`. Call
    /// before the watch starts, with a receiver taken before it starts, so
    /// that no event is missed. Without a runtime nothing is kept.
    pub(crate) fn watching(
        self: &std::sync::Arc<Self>,
        dir: PathBuf,
        watch: ProjectId,
        events: broadcast::Receiver<Event>,
    ) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let looks = std::sync::Arc::downgrade(self);
        let reader = runtime.spawn(read(looks, dir.clone(), events));
        let generation = self.generation();
        self.lock().insert(
            dir,
            Slot {
                watch,
                generation,
                walked: false,
                limited: false,
                kept: None,
                reader: Some(reader.abort_handle()),
            },
        );
    }

    /// The watch `watch` ended.
    pub(crate) fn unwatched(&self, watch: &ProjectId) {
        self.lock().retain(|_, slot| slot.watch != *watch);
    }

    /// What the watch `watch` on `dir` reported (`None`: events were lost).
    pub(crate) fn heard(&self, dir: &Path, event: Option<&FsEvent>) {
        let mut slots = self.lock();
        let Some(slot) = slots.get_mut(dir) else {
            return;
        };
        let of = |project: &ProjectId| *project == slot.watch;
        match event {
            Some(FsEvent::FilesChanged { project, .. }) if of(project) => {
                slot.walked = true;
                slot.changed(self.generation());
            }
            Some(FsEvent::WatchLimited { project, unwatched }) if of(project) => {
                slot.limited = *unwatched > 0;
                slot.changed(self.generation());
            }
            Some(FsEvent::Changed { project, .. } | FsEvent::GitChanged { project })
                if of(project) =>
            {
                slot.changed(self.generation());
            }
            Some(_) => {}
            None => slot.changed(self.generation()),
        }
    }

    /// The watch's events stopped: `dir` keeps no look from now on.
    fn closed(&self, dir: &Path) {
        if let Some(slot) = self.lock().get_mut(dir) {
            slot.walked = false;
            slot.changed(self.generation());
        }
    }

    /// The look of `dir` to show: the kept one if nothing changed since it
    /// was taken, else a new one, kept if `dir` is watched.
    pub(crate) async fn shown(&self, worktrees: &dyn Worktrees, dir: &Path) -> Result<String> {
        if let Some(tree) = self.kept(dir) {
            return Ok(tree);
        }
        self.take(worktrees, dir).await
    }

    /// The kept look of `dir`, if there is one still good.
    pub(crate) fn kept(&self, dir: &Path) -> Option<String> {
        let slots = self.lock();
        let (tree, at) = slots.get(dir)?.kept.as_ref()?;
        (at.elapsed() < MAX_AGE).then(|| tree.clone())
    }

    /// A new look of `dir`, kept for [`Self::shown`] when nothing changed
    /// while it was taken.
    pub(crate) async fn take(&self, worktrees: &dyn Worktrees, dir: &Path) -> Result<String> {
        let started = {
            let slots = self.lock();
            slots
                .get(dir)
                .filter(|s| s.walked && !s.limited)
                .map(|s| (s.generation, Instant::now()))
        };
        let tree = worktrees.look(dir.to_path_buf()).await?;
        if let Some((generation, at)) = started
            && let Some(slot) = self.lock().get_mut(dir)
            && slot.generation == generation
            && slot.walked
            && !slot.limited
        {
            slot.kept = Some((tree.clone(), at));
        }
        Ok(tree)
    }
}

impl Slot {
    fn changed(&mut self, generation: u64) {
        self.generation = generation;
        self.kept = None;
    }
}

/// Feeds the watch's events to `looks` until the slot or the core goes.
async fn read(looks: std::sync::Weak<Looks>, dir: PathBuf, mut events: broadcast::Receiver<Event>) {
    loop {
        let event = events.recv().await;
        let Some(looks) = looks.upgrade() else {
            return;
        };
        match event {
            Ok(Event::Fs(event)) => looks.heard(&dir, Some(&event)),
            Ok(_) => {}
            Err(broadcast::error::RecvError::Lagged(_)) => looks.heard(&dir, None),
            // The watch ended: nothing tells of changes any more.
            Err(broadcast::error::RecvError::Closed) => {
                looks.closed(&dir);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests;
