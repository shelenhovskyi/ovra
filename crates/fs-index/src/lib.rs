//! File access for projects: directory listings that honour `.gitignore`,
//! git status, reading, writing, creating, renaming, copying and trashing
//! files, and watching for changes.
//!
//! Contract: `ovra_services::FsService`; the in-memory reference
//! behaviour is `ovra_services::fakes::MemoryFs`. Paths arrive validated, and
//! symlinks are not followed outside the root. Blocking work runs on tokio's
//! blocking pool.

mod attachments;
mod edit;
mod file_list;
mod files;
mod folders;
mod git;
mod import;
mod listing;
mod resolve;
mod search;
mod watch;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ovra_services::path::RelPath;
use ovra_services::protocol::fs::{DirListing, FileContent, FileList};
use ovra_services::protocol::projects::{FolderListing, ProjectId};
use ovra_services::protocol::search::{SearchId, SearchQuery};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{BoxFuture, EventSink, FsService, RealPath, Result, SearchCancel};

use crate::watch::{SharedFiles, Timing, Watch};

pub use crate::attachments::AttachmentFolders;
pub use crate::import::drops::Drops;
pub use crate::import::{Clash, Imported};

/// The real file service.
#[derive(Debug, Default)]
pub struct FsIndex {
    watches: Mutex<HashMap<ProjectId, Watch>>,
    timing: Timing,
    trash: edit::Trash,
}

impl FsIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Shorter delays, so watcher tests finish quickly.
    #[cfg(test)]
    fn fast() -> Self {
        Self {
            timing: Timing {
                git_quiet: std::time::Duration::from_millis(100),
                ..Timing::default()
            },
            ..Self::default()
        }
    }

    /// Trashes through `trash` instead of the system trash.
    #[cfg(test)]
    fn with_trash(trash: edit::Trash) -> Self {
        Self {
            trash,
            ..Self::default()
        }
    }

    /// Copies the drop `id` (paths the person dropped onto the window,
    /// kept in `drops`) into the folder `into` of the project at `root`,
    /// as of `now` (see `import`). Only the desktop app calls this; it is
    /// not part of `FsService`, so no client frame reaches it. Blocks.
    pub fn import_drop(
        &self,
        drops: &Drops,
        id: &str,
        now: std::time::Instant,
        root: &Path,
        into: &RelPath,
        clash: Clash,
    ) -> Result<Imported> {
        let to = import::Target { root, into, clash };
        import::import_drop(drops, id, now, &to, &self.trash, import::LIMITS)
    }

    fn watches(&self) -> MutexGuard<'_, HashMap<ProjectId, Watch>> {
        self.watches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Something from the watch on `root`, if it is watched.
    fn watched<T>(&self, root: &PathBuf, get: impl FnOnce(&Watch) -> T) -> Option<T> {
        self.watches()
            .values()
            .find(|w| &w.given_root == root)
            .map(get)
    }
}

fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> BoxFuture<'static, Result<T>> {
    Box::pin(async move {
        tokio::task::spawn_blocking(work)
            .await
            .unwrap_or_else(|e| Err(ProtocolError::new(ErrorCode::Internal, e.to_string())))
    })
}

impl FsService for FsIndex {
    fn list_dir(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<DirListing>> {
        if path.is_root() {
            self.watched(&root, Watch::remind_unwatched);
        }
        let watched = self.watched(&root, |w| (Arc::clone(&w.git), Arc::clone(&w.dirs)));
        blocking(move || {
            let status = match watched {
                Some((cache, dirs)) => {
                    // A listed directory is one the user looks at: watch it
                    // now rather than when the background walk gets there.
                    if let Ok((_, dir)) = resolve::existing(&root, &path)
                        && dir.is_dir()
                    {
                        dirs.add(&dir);
                    }
                    cache.now_or_later()
                }
                None => git::Repo::discover(&resolve::root(&root)?).and_then(|r| r.status()),
            };
            listing::list(&root, &path, status.as_ref())
        })
    }

    fn stay_inside(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<bool>> {
        blocking(move || {
            Ok(paths
                .iter()
                .all(|path| resolve::for_write(&root, path).is_ok()))
        })
    }

    fn read_file(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<FileContent>> {
        blocking(move || files::read(&root, &path))
    }

    fn read_part(
        &self,
        root: PathBuf,
        path: RelPath,
        offset: u64,
        max: u64,
    ) -> BoxFuture<'_, Result<(Vec<u8>, u64)>> {
        blocking(move || files::read_part(&root, &path, offset, max))
    }

    fn list_files(
        &self,
        root: PathBuf,
        offset: u32,
        limit: u32,
    ) -> BoxFuture<'_, Result<FileList>> {
        let watched = self.watched(&root, |w| Arc::clone(&w.files));
        blocking(move || match watched.as_deref().map(SharedFiles::lock) {
            // Version 0: the watcher is still indexing.
            Some(files) if files.version > 0 => {
                Ok(file_list::page(&files.paths, offset, limit, files.version))
            }
            _ => {
                let files = file_list::scan(&resolve::root(&root)?);
                Ok(file_list::page(&files, offset, limit, 0))
            }
        })
    }

    fn write_file(
        &self,
        root: PathBuf,
        path: RelPath,
        text: String,
        expected_mtime_ms: Option<u64>,
    ) -> BoxFuture<'_, Result<u64>> {
        blocking(move || files::write(&root, &path, &text, expected_mtime_ms))
    }

    fn create(&self, root: PathBuf, path: RelPath, dir: bool) -> BoxFuture<'_, Result<()>> {
        blocking(move || edit::create(&root, &path, dir))
    }

    fn create_file(
        &self,
        root: PathBuf,
        path: RelPath,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<()>> {
        blocking(move || edit::create_file(&root, &path, &bytes))
    }

    fn rename(&self, root: PathBuf, from: RelPath, to: RelPath) -> BoxFuture<'_, Result<()>> {
        blocking(move || edit::rename(&root, &from, &to))
    }

    fn copy(&self, root: PathBuf, from: RelPath, to: RelPath) -> BoxFuture<'_, Result<()>> {
        blocking(move || edit::copy(&root, &from, &to))
    }

    fn trash(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        let trash = self.trash.clone();
        blocking(move || edit::trash(&root, &paths, &trash))
    }

    fn search(
        &self,
        id: SearchId,
        root: PathBuf,
        query: SearchQuery,
        sink: EventSink,
        cancel: SearchCancel,
    ) -> Result<()> {
        let plan = search::Plan::new(&query)?;
        let watched = self.watched(&root, |w| Arc::clone(&w.files));
        let run = search::Run {
            id,
            plan,
            root: resolve::root(&root)?,
            sink,
            cancel,
        };
        std::thread::Builder::new()
            .name("ovra-search".into())
            .spawn(move || {
                // Copied under the lock; a walk while indexing runs without it.
                let cached = watched.as_deref().and_then(|files| {
                    let files = files.lock();
                    (files.version > 0).then(|| files.paths.iter().cloned().collect())
                });
                let files: Vec<String> =
                    cached.unwrap_or_else(|| file_list::scan(&run.root).into_iter().collect());
                run.run(&files);
            })
            .map(drop)
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, format!("cannot search: {e}")))
    }

    fn watch(&self, project: ProjectId, root: PathBuf, sink: EventSink) -> Result<()> {
        let watch = Watch::start(project.clone(), root, sink, self.timing)?;
        self.watches().insert(project, watch);
        Ok(())
    }

    fn unwatch(&self, project: &ProjectId) {
        self.watches().remove(project);
    }

    fn list_folders(&self, path: Option<PathBuf>) -> BoxFuture<'_, Result<FolderListing>> {
        blocking(move || folders::list(path))
    }

    fn create_folder(&self, parent: PathBuf, name: String) -> BoxFuture<'_, Result<PathBuf>> {
        blocking(move || folders::create(&parent, &name))
    }

    fn real_path(&self, path: String) -> BoxFuture<'_, Result<RealPath>> {
        blocking(move || folders::real(&path))
    }
}

#[cfg(test)]
mod tests;
