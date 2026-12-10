//! Files: listings, opening, attachments, pinned downloads.

use super::*;
use crate::path::RelPath;
use crate::protocol::fs::{DirListing, FileContent, FileList};
use crate::protocol::projects::{FolderListing, ProjectId};
use crate::protocol::search::{SearchId, SearchQuery};
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// File access, `.gitignore` handling, git status and watching
/// (implemented by `ovra-fs-index`). Paths are already validated.
pub trait FsService: Send + Sync + Debug {
    fn list_dir(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<DirListing>>;
    fn read_file(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<FileContent>>;
    /// Up to `max` bytes of a file from byte `offset` on, and the file's size.
    fn read_part(
        &self,
        root: PathBuf,
        path: RelPath,
        offset: u64,
        max: u64,
    ) -> BoxFuture<'_, Result<(Vec<u8>, u64)>>;
    /// A page of the project's non-ignored files; `limit` is already capped.
    fn list_files(&self, root: PathBuf, offset: u32, limit: u32)
    -> BoxFuture<'_, Result<FileList>>;
    /// Returns the new modification time in Unix milliseconds.
    fn write_file(
        &self,
        root: PathBuf,
        path: RelPath,
        text: String,
        expected_mtime_ms: Option<u64>,
    ) -> BoxFuture<'_, Result<u64>>;
    /// `fs.create`: an empty file or directory, with missing parents.
    /// Fails with `conflict` if `path` exists.
    fn create(&self, root: PathBuf, path: RelPath, dir: bool) -> BoxFuture<'_, Result<()>>;
    /// A new file holding `bytes`, with missing parents (`context.attach`).
    /// Fails with `conflict` if `path` exists; never follows a link at
    /// `path` or out of `root`.
    fn create_file(
        &self,
        root: PathBuf,
        path: RelPath,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<()>>;
    /// `fs.rename`: moves `from` to `to` (which must not exist), creating
    /// missing parents. Neither may resolve outside `root` through a
    /// symlinked parent; `from` itself is moved as a link.
    fn rename(&self, root: PathBuf, from: RelPath, to: RelPath) -> BoxFuture<'_, Result<()>>;
    /// `fs.copy`: copies a file or tree to `to` (which must not exist);
    /// symlinks are copied as links.
    fn copy(&self, root: PathBuf, from: RelPath, to: RelPath) -> BoxFuture<'_, Result<()>>;
    /// `fs.trash`: moves each path to the system trash, in order.
    fn trash(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>>;
    /// Starts searching the contents of the files `list_files` lists and
    /// returns at once. Results go to `sink` as `search.results` events,
    /// then one `search.done`. Fails with `bad_request`, emitting nothing,
    /// for a query it cannot run (an invalid regex or glob). The pattern is
    /// already checked to be non-empty.
    fn search(
        &self,
        id: SearchId,
        root: PathBuf,
        query: SearchQuery,
        sink: EventSink,
        cancel: SearchCancel,
    ) -> Result<()>;
    /// Starts emitting `fs.changed` / `fs.git_changed` for a project.
    fn watch(&self, project: ProjectId, root: PathBuf, sink: EventSink) -> Result<()>;
    fn unwatch(&self, project: &ProjectId);
    /// `projects.folders`: the folders in the absolute `path`, or in the
    /// home folder when it is `None`; no hidden ones.
    fn list_folders(&self, path: Option<PathBuf>) -> BoxFuture<'_, Result<FolderListing>>;
    /// `projects.create`: makes the empty folder `name` (one plain name,
    /// checked by the core) inside the existing folder `parent`; answers
    /// its full path. `conflict` when something by that name is there.
    fn create_folder(&self, parent: PathBuf, name: String) -> BoxFuture<'_, Result<PathBuf>>;
    /// Whether every one of `paths`, followed through links, stays inside
    /// `root` (for one that does not exist yet: its deepest existing
    /// folder). Quiet calls without a sandbox ask when it does not
    /// (`docs/specs/unsandboxed-rules.md`).
    fn stay_inside(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<bool>>;
    /// Where the absolute `path` (`~/` for the home folder) leads, followed
    /// through every link, and what is there: for a link
    /// outside every project that the person pressed. `not_found` when
    /// nothing is there.
    fn real_path(&self, path: String) -> BoxFuture<'_, Result<RealPath>>;
}

/// What [`FsService::real_path`] finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealPath {
    /// Absolute, with no link left in it.
    pub path: PathBuf,
    pub folder: bool,
    /// A regular file: not a folder, device, pipe or socket.
    pub file: bool,
}

/// Set by the core when a client cancels a search; the search stops soon
/// after. Clones share the flag.
#[derive(Debug, Clone, Default)]
pub struct SearchCancel(Arc<AtomicBool>);

impl SearchCancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Whether no clone is left but this one: the search ended.
    pub(crate) fn is_alone(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }
}

/// Hands files to other applications (implemented by `ovra-opener`).
pub trait Opener: Send + Sync + Debug {
    /// Opens the file `path` under `root` in the user's external editor, at
    /// `line` when supported. Symlinks are resolved first, and a file that
    /// resolves outside `root` is refused (`Forbidden`), so a symlink in a
    /// project cannot hand an outside file to the editor. This does not
    /// stop the system's default handler from running a program that is
    /// inside the project.
    fn open_in_editor(&self, root: &Path, path: &RelPath, line: Option<u32>) -> Result<()>;
    /// Opens a web page in the system browser. The core passes only
    /// `http://` and `https://` URLs.
    fn open_url(&self, url: &str) -> Result<()>;
    /// Shows `path` under `root` in the system file manager. Like
    /// [`Opener::open_in_editor`], a path that resolves outside `root` is
    /// refused.
    fn reveal(&self, root: &Path, path: &RelPath) -> Result<()>;
    /// Opens the file `path` under `root` in the system's default app for
    /// its type, skipping `$VISUAL` and `$EDITOR`. Refused like
    /// [`Opener::open_in_editor`] outside `root`, and refused (`Forbidden`)
    /// for a file the default app would run as a program.
    fn open_default(&self, root: &Path, path: &RelPath) -> Result<()>;
    /// Opens the file `path` under `root` in `app`, an absolute path to an
    /// application the person picked. Refused like [`Opener::open_default`];
    /// `Unavailable` where the platform has no way to name the app.
    fn open_with(&self, root: &Path, path: &RelPath, app: &Path) -> Result<()>;
}

/// A file Ovra fetches when it is first needed, pinned by its hash:
/// a language grammar named in `languages/downloads.json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Pinned {
    /// SHA-256 of the file, lowercase hex.
    pub sha256: String,
    /// Its exact length in bytes.
    pub size: u64,
    /// Where it can be fetched, tried in order; each serves the same bytes.
    pub urls: Vec<String>,
}

/// Files fetched on first use and kept in Ovra's data folder (implemented
/// by `ovra-ext-host`). Blocking: the core calls it on a blocking thread
/// and checks the hash of what it returns again.
pub trait PinnedFiles: Send + Sync + Debug {
    /// The bytes of `pin`: the kept copy when it still matches, otherwise
    /// the first of its `urls` that serves exactly those bytes, kept for
    /// next time. Never returns bytes that do not match the pin.
    fn get(&self, pin: &Pinned) -> Result<Vec<u8>>;
}

/// Files the person pasted or dropped into a message box, kept in Ovra's
/// data folder, one folder per project (`docs/specs/attachments.md`;
/// implemented by `ovra-fs-index`). Paths are inside the project's folder.
pub trait Attachments: Send + Sync + Debug {
    /// The folder of `project`'s attachments, made or not; `None` where
    /// none are kept.
    fn folder(&self, project: &ProjectId) -> Option<PathBuf>;
    /// Makes the folder of `project`'s attachments when missing.
    fn make_folder(&self, project: &ProjectId) -> Result<()>;
    /// Writes `bytes` as the new file `path`; `Conflict` when it exists.
    /// Never follows a link.
    fn create(&self, project: &ProjectId, path: &RelPath, bytes: &[u8]) -> Result<()>;
    /// Whether `path` is a plain file or folder there, which no link
    /// leads to (the root is the folder itself).
    fn is_plain(&self, project: &ProjectId, path: &RelPath) -> bool;
    /// The bytes of the file `path`, never through a link.
    fn read(&self, project: &ProjectId, path: &RelPath) -> Result<Vec<u8>>;
    /// Marks `path` used now: what clean-up counts from.
    fn touch(&self, project: &ProjectId, path: &RelPath) -> Result<()>;
    /// Every attachment, of every project with a folder.
    fn list(&self) -> Result<Vec<AttachmentFile>>;
    /// Removes the files; a folder left empty goes too.
    fn remove(&self, project: &ProjectId, paths: &[RelPath]) -> Result<()>;
    /// Moves what the folder `from` (a project's old `.ovra-attachments`)
    /// holds into `project`'s folder, under the same names (a name taken
    /// already is numbered), and removes `from` with its `.gitignore`.
    /// Links and special files are left out. How many files moved.
    fn adopt(&self, project: &ProjectId, from: &Path) -> Result<usize>;
}

/// One file of [`Attachments::list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentFile {
    pub project: ProjectId,
    pub path: RelPath,
    pub bytes: u64,
    /// When it was made or last used, in Unix milliseconds.
    pub used_ms: u64,
}

impl FsService for Unavailable {
    fn stay_inside(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move { self.err() })
    }
    fn real_path(&self, _: String) -> BoxFuture<'_, Result<RealPath>> {
        Box::pin(async move { self.err() })
    }
    fn list_folders(&self, _: Option<PathBuf>) -> BoxFuture<'_, Result<FolderListing>> {
        Box::pin(async move { self.err() })
    }
    fn create_folder(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<PathBuf>> {
        Box::pin(async move { self.err() })
    }
    fn list_dir(&self, _: PathBuf, _: RelPath) -> BoxFuture<'_, Result<DirListing>> {
        Box::pin(async move { self.err() })
    }
    fn read_file(&self, _: PathBuf, _: RelPath) -> BoxFuture<'_, Result<FileContent>> {
        Box::pin(async move { self.err() })
    }
    fn read_part(
        &self,
        _: PathBuf,
        _: RelPath,
        _: u64,
        _: u64,
    ) -> BoxFuture<'_, Result<(Vec<u8>, u64)>> {
        Box::pin(async move { self.err() })
    }
    fn list_files(&self, _: PathBuf, _: u32, _: u32) -> BoxFuture<'_, Result<FileList>> {
        Box::pin(async move { self.err() })
    }
    fn search(
        &self,
        _: SearchId,
        _: PathBuf,
        _: SearchQuery,
        _: EventSink,
        _: SearchCancel,
    ) -> Result<()> {
        self.err()
    }
    fn write_file(
        &self,
        _: PathBuf,
        _: RelPath,
        _: String,
        _: Option<u64>,
    ) -> BoxFuture<'_, Result<u64>> {
        Box::pin(async move { self.err() })
    }
    fn create(&self, _: PathBuf, _: RelPath, _: bool) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn create_file(&self, _: PathBuf, _: RelPath, _: Vec<u8>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn rename(&self, _: PathBuf, _: RelPath, _: RelPath) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn copy(&self, _: PathBuf, _: RelPath, _: RelPath) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn trash(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn watch(&self, _: ProjectId, _: PathBuf, _: EventSink) -> Result<()> {
        self.err()
    }
    fn unwatch(&self, _: &ProjectId) {}
}

impl Opener for Unavailable {
    fn open_default(&self, _: &Path, _: &RelPath) -> Result<()> {
        self.err()
    }
    fn open_with(&self, _: &Path, _: &RelPath, _: &Path) -> Result<()> {
        self.err()
    }
    fn open_in_editor(&self, _: &Path, _: &RelPath, _: Option<u32>) -> Result<()> {
        self.err()
    }
    fn open_url(&self, _: &str) -> Result<()> {
        self.err()
    }
    fn reveal(&self, _: &Path, _: &RelPath) -> Result<()> {
        self.err()
    }
}

impl Attachments for Unavailable {
    fn folder(&self, _: &ProjectId) -> Option<PathBuf> {
        None
    }
    fn make_folder(&self, _: &ProjectId) -> Result<()> {
        self.err()
    }
    fn create(&self, _: &ProjectId, _: &RelPath, _: &[u8]) -> Result<()> {
        self.err()
    }
    fn is_plain(&self, _: &ProjectId, _: &RelPath) -> bool {
        false
    }
    fn read(&self, _: &ProjectId, _: &RelPath) -> Result<Vec<u8>> {
        self.err()
    }
    fn touch(&self, _: &ProjectId, _: &RelPath) -> Result<()> {
        self.err()
    }
    fn list(&self) -> Result<Vec<AttachmentFile>> {
        self.err()
    }
    fn remove(&self, _: &ProjectId, _: &[RelPath]) -> Result<()> {
        self.err()
    }
    fn adopt(&self, _: &ProjectId, _: &Path) -> Result<usize> {
        self.err()
    }
}

impl PinnedFiles for Unavailable {
    fn get(&self, _: &Pinned) -> Result<Vec<u8>> {
        self.err()
    }
}
