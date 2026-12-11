//! Files: listings, opening, attachments, pinned downloads.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::path::RelPath;
use crate::protocol::fs::{DirEntry, DirListing, EntryKind, FileBody, FileContent, FileList};
use crate::protocol::projects::{Folder, FolderListing, ProjectId};
use crate::protocol::search::{FileMatches, LineMatch, SearchEvent, SearchId, SearchQuery};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::{BoxFuture, EventSink, FsService, Opener, Result, SearchCancel};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Text files in memory, keyed by root and relative path. Directories are
/// implied by file paths. Records watch calls.
#[derive(Debug, Default)]
pub struct MemoryFs {
    files: Mutex<BTreeMap<(PathBuf, String), (String, u64)>>,
    /// Directories made by `create`; others exist only through their files.
    dirs: Mutex<BTreeSet<(PathBuf, String)>>,
    /// The bytes of files that are not text, such as images; `read_file`
    /// answers them as binaries.
    binaries: Mutex<BTreeMap<(PathBuf, String), Vec<u8>>>,
    /// Everything `trash` moved away, as `path` under `root`.
    pub trashed: Mutex<Vec<PathBuf>>,
    clock: Mutex<u64>,
    /// Projects currently watched, with the sink they emit to.
    pub watched: Mutex<Vec<(ProjectId, EventSink)>>,
    /// Project roots whose folder is gone: `watch` answers `NotFound`.
    pub gone: Mutex<BTreeSet<PathBuf>>,
    /// The cancel flag of every search started, for tests that cancel.
    pub searches: Mutex<Vec<SearchCancel>>,
    /// Paths under a root that are links leading out of it.
    pub links_out: Mutex<BTreeSet<(PathBuf, String)>>,
    /// Paths under a root that `list_dir` lists as links.
    pub links: Mutex<BTreeSet<(PathBuf, String)>>,
    /// Absolute links for `real_path`: a path at or below the first leads
    /// to the same place below the second.
    pub leads: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// Paths `real_path` finds neither a folder nor a plain file (a device,
    /// a pipe).
    pub specials: Mutex<BTreeSet<PathBuf>>,
    /// Paths under a root that `read_part` cannot read (no read permission).
    pub unreadable: Mutex<BTreeSet<(PathBuf, String)>>,
    /// A link added to `leads` by the next `read_file` or `read_part`: a file swapped while
    /// it is read.
    pub swap_on_read: Mutex<Option<(PathBuf, PathBuf)>>,
}

impl MemoryFs {
    /// Adds or replaces a file.
    pub fn put(&self, root: &Path, path: &str, text: &str) {
        lock(&self.binaries).remove(&(root.to_path_buf(), path.to_owned()));
        let mtime = self.tick();
        lock(&self.files).insert(
            (root.to_path_buf(), path.to_owned()),
            (text.to_owned(), mtime),
        );
    }

    /// Adds or replaces a file that is not text.
    pub fn put_bytes(&self, root: &Path, path: &str, bytes: &[u8]) {
        self.put(root, path, "");
        lock(&self.binaries).insert((root.to_path_buf(), path.to_owned()), bytes.to_vec());
    }

    fn tick(&self) -> u64 {
        let mut clock = lock(&self.clock);
        *clock += 1;
        *clock
    }

    /// Whether a file or directory is at `path`.
    fn exists(&self, root: &Path, path: &RelPath) -> bool {
        let inside = |p: &String| p == path.as_str() || p.starts_with(&format!("{path}/"));
        lock(&self.files)
            .keys()
            .any(|(r, p)| r == root && inside(p))
            || lock(&self.dirs).iter().any(|(r, p)| r == root && inside(p))
    }

    /// Copies (or with `keep: false` moves) everything at `from` to `to`.
    fn carry(&self, root: &Path, from: &RelPath, to: &RelPath, keep: bool) -> Result<()> {
        if !self.exists(root, from) {
            return Err(not_found(from));
        }
        if self.exists(root, to) {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{to} exists"),
            ));
        }
        let moved = |p: &String| {
            if p == from.as_str() {
                Some(to.to_string())
            } else {
                p.strip_prefix(&format!("{from}/"))
                    .map(|rest| format!("{to}/{rest}"))
            }
        };
        let mut files = lock(&self.files);
        let picked: Vec<_> = files
            .iter()
            .filter(|((r, _), _)| r == root)
            .filter_map(|((_, p), v)| moved(p).map(|n| (p.clone(), n, v.clone())))
            .collect();
        for (old, new, value) in picked {
            if !keep {
                files.remove(&(root.to_path_buf(), old));
            }
            files.insert((root.to_path_buf(), new), value);
        }
        let mut dirs = lock(&self.dirs);
        let picked: Vec<_> = dirs
            .iter()
            .filter(|(r, _)| r == root)
            .filter_map(|(_, p)| moved(p).map(|n| (p.clone(), n)))
            .collect();
        for (old, new) in picked {
            if !keep {
                dirs.remove(&(root.to_path_buf(), old));
            }
            dirs.insert((root.to_path_buf(), new));
        }
        Ok(())
    }

    pub fn watched_ids(&self) -> Vec<ProjectId> {
        lock(&self.watched)
            .iter()
            .map(|(id, _)| id.clone())
            .collect()
    }
}

impl MemoryFs {
    /// The home folder `list_folders` lists when given no path.
    pub const HOME: &str = test_path!("/home/fake");
}

impl FsService for MemoryFs {
    /// `~/` is [`MemoryFs::HOME`]; one of `leads` is followed; a folder is
    /// one that holds a file or was created.
    fn real_path(&self, path: String) -> BoxFuture<'_, Result<crate::RealPath>> {
        Box::pin(async move {
            let mut real = match path.strip_prefix("~/") {
                Some(rest) => Path::new(Self::HOME).join(rest),
                None => PathBuf::from(&path),
            };
            if let Some((from, to)) = lock(&self.leads)
                .iter()
                .find(|(from, _)| real.starts_with(from))
            {
                real = to.join(real.strip_prefix(from).unwrap_or(Path::new("")));
            }
            let all: Vec<PathBuf> = lock(&self.files)
                .keys()
                .map(|(r, p)| r.join(p))
                .chain(lock(&self.dirs).iter().map(|(r, p)| r.join(p)))
                .collect();
            let folder = all.iter().any(|f| f != &real && f.starts_with(&real));
            let special = lock(&self.specials).contains(&real);
            if !folder && !special && !all.contains(&real) {
                return Err(ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("no such file: {path}"),
                ));
            }
            Ok(crate::RealPath {
                path: real,
                folder,
                file: !folder && !special,
            })
        })
    }
    /// A path leaves `root` when it is, or is below, one of `links_out`.
    fn stay_inside(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            let links = lock(&self.links_out);
            Ok(paths.iter().all(|path| {
                !links.iter().any(|(r, link)| {
                    *r == root
                        && (path.as_str() == link || path.as_str().starts_with(&format!("{link}/")))
                })
            }))
        })
    }
    /// The new folder counts as created under `parent` as its root, so
    /// `list_folders(parent)` finds it.
    fn create_folder(&self, parent: PathBuf, name: String) -> BoxFuture<'_, Result<PathBuf>> {
        Box::pin(async move {
            let path = parent.join(&name);
            let taken = lock(&self.dirs).iter().any(|(r, p)| r.join(p) == path)
                || lock(&self.files)
                    .keys()
                    .any(|(r, p)| r.join(p).starts_with(&path));
            if taken {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("{} exists", path.display()),
                ));
            }
            lock(&self.dirs).insert((parent, name));
            Ok(path)
        })
    }

    /// Folders are the directories that hold files or were created, under
    /// any root; the folder must hold something to be found.
    fn list_folders(&self, path: Option<PathBuf>) -> BoxFuture<'_, Result<FolderListing>> {
        Box::pin(async move {
            let path = path.unwrap_or_else(|| PathBuf::from(Self::HOME));
            let all: Vec<PathBuf> = lock(&self.files)
                .keys()
                .map(|(r, p)| r.join(p))
                .chain(lock(&self.dirs).iter().map(|(r, p)| r.join(p)))
                .collect();
            let mut found = false;
            let mut folders: BTreeMap<String, bool> = BTreeMap::new();
            for full in &all {
                let Ok(rest) = full.strip_prefix(&path) else {
                    continue;
                };
                found = true;
                let mut parts = rest.iter().filter_map(|c| c.to_str());
                let (Some(name), Some(next)) = (parts.next(), parts.next()) else {
                    continue;
                };
                if !name.starts_with('.') {
                    *folders.entry(name.to_owned()).or_default() |= next == ".git";
                }
            }
            if !found {
                return Err(ProtocolError::new(ErrorCode::NotFound, "no such folder"));
            }
            Ok(FolderListing {
                parent: path.parent().map(|p| p.display().to_string()),
                path: path.display().to_string(),
                folders: folders
                    .into_iter()
                    .map(|(name, git)| Folder { name, git })
                    .collect(),
                truncated: false,
            })
        })
    }

    fn list_dir(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<DirListing>> {
        Box::pin(async move {
            let prefix = if path.is_root() {
                String::new()
            } else {
                format!("{path}/")
            };
            let mut entries: BTreeMap<String, EntryKind> = BTreeMap::new();
            for (r, p) in lock(&self.files).keys() {
                if *r != root {
                    continue;
                }
                if let Some(rest) = p.strip_prefix(&prefix) {
                    if let Some((dir, _)) = rest.split_once('/') {
                        entries.insert(dir.to_owned(), EntryKind::Dir);
                    } else {
                        entries.entry(rest.to_owned()).or_insert(EntryKind::File);
                    }
                }
            }
            for (r, p) in lock(&self.dirs).iter() {
                if let Some(rest) = p.strip_prefix(&prefix).filter(|_| *r == root) {
                    let name = rest.split('/').next().unwrap_or(rest);
                    entries.insert(name.to_owned(), EntryKind::Dir);
                }
            }
            if entries.is_empty() && !path.is_root() && !self.exists(&root, &path) {
                return Err(not_found(&path));
            }
            for (r, p) in lock(&self.links).iter() {
                if let Some(name) = p.strip_prefix(&prefix).filter(|_| *r == root) {
                    entries.insert(name.to_owned(), EntryKind::Symlink);
                }
            }
            let mut entries: Vec<DirEntry> = entries
                .into_iter()
                .map(|(name, kind)| DirEntry {
                    name,
                    kind,
                    ignored: false,
                    git: None,
                    renamed_from: None,
                })
                .collect();
            entries.sort_by_key(|e| (e.kind != EntryKind::Dir, e.name.clone()));
            Ok(DirListing {
                path: path.to_string(),
                entries,
            })
        })
    }

    fn read_file(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<FileContent>> {
        Box::pin(async move {
            use base64::Engine as _;
            if let Some(swap) = lock(&self.swap_on_read).take() {
                lock(&self.leads).push(swap);
            }
            let key = (root, path.to_string());
            let files = lock(&self.files);
            let (text, mtime) = files.get(&key).ok_or_else(|| not_found(&path))?;
            let (size, body) = match lock(&self.binaries).get(&key) {
                Some(bytes) => (
                    bytes.len(),
                    FileBody::Binary {
                        mime: "application/octet-stream".to_owned(),
                        base64: base64::engine::general_purpose::STANDARD.encode(bytes),
                    },
                ),
                None => (text.len(), FileBody::Text { text: text.clone() }),
            };
            Ok(FileContent {
                path: path.to_string(),
                size: size as u64,
                mtime_ms: *mtime,
                body,
            })
        })
    }

    fn read_part(
        &self,
        root: PathBuf,
        path: RelPath,
        offset: u64,
        max: u64,
    ) -> BoxFuture<'_, Result<(Vec<u8>, u64)>> {
        Box::pin(async move {
            if let Some(swap) = lock(&self.swap_on_read).take() {
                lock(&self.leads).push(swap);
            }
            // As the real one: a link out of the root, or a folder, is no
            // file to read.
            if lock(&self.links_out).contains(&(root.clone(), path.to_string())) {
                return Err(ProtocolError::new(
                    ErrorCode::Forbidden,
                    format!("{path} points outside the project"),
                ));
            }
            if lock(&self.unreadable).contains(&(root.clone(), path.to_string())) {
                return Err(ProtocolError::new(
                    ErrorCode::Internal,
                    format!("{path}: permission denied"),
                ));
            }
            let key = (root, path.to_string());
            let folder = lock(&self.files)
                .keys()
                .any(|(r, p)| *r == key.0 && p.starts_with(&format!("{}/", key.1)));
            if folder {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    format!("{path} is not a plain file"),
                ));
            }
            let bytes = match lock(&self.binaries).get(&key) {
                Some(bytes) => bytes.clone(),
                None => lock(&self.files)
                    .get(&key)
                    .ok_or_else(|| not_found(&path))?
                    .0
                    .clone()
                    .into_bytes(),
            };
            let size = bytes.len() as u64;
            let from = usize::try_from(offset.min(size)).unwrap_or(usize::MAX);
            let to = usize::try_from(offset.saturating_add(max).min(size)).unwrap_or(usize::MAX);
            Ok((bytes[from..to].to_vec(), size))
        })
    }

    fn list_files(
        &self,
        root: PathBuf,
        offset: u32,
        limit: u32,
    ) -> BoxFuture<'_, Result<FileList>> {
        Box::pin(async move {
            let files = lock(&self.files);
            let all: Vec<&String> = files
                .keys()
                .filter(|(r, _)| *r == root)
                .map(|(_, p)| p)
                .collect();
            Ok(FileList {
                total: u32::try_from(all.len()).unwrap_or(u32::MAX),
                paths: all
                    .into_iter()
                    .skip(offset as usize)
                    .take(limit as usize)
                    .cloned()
                    .collect(),
                version: *lock(&self.clock),
            })
        })
    }

    fn write_file(
        &self,
        root: PathBuf,
        path: RelPath,
        text: String,
        expected_mtime_ms: Option<u64>,
    ) -> BoxFuture<'_, Result<u64>> {
        Box::pin(async move {
            let key = (root, path.to_string());
            let current = lock(&self.files).get(&key).map(|(_, mtime)| *mtime);
            // A file deleted since the client read it is a conflict too.
            if expected_mtime_ms.is_some_and(|expected| current != Some(expected)) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("{path} changed on disk"),
                ));
            }
            let mtime = self.tick();
            lock(&self.binaries).remove(&key);
            lock(&self.files).insert(key, (text, mtime));
            Ok(mtime)
        })
    }

    fn create(&self, root: PathBuf, path: RelPath, dir: bool) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if self.exists(&root, &path) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("{path} exists"),
                ));
            }
            if dir {
                lock(&self.dirs).insert((root, path.to_string()));
            } else {
                let mtime = self.tick();
                lock(&self.files).insert((root, path.to_string()), (String::new(), mtime));
            }
            Ok(())
        })
    }

    fn create_file(
        &self,
        root: PathBuf,
        path: RelPath,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if self.exists(&root, &path) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("{path} exists"),
                ));
            }
            let mtime = self.tick();
            let key = (root, path.to_string());
            let text = match String::from_utf8(bytes) {
                Ok(text) => text,
                Err(e) => {
                    lock(&self.binaries).insert(key.clone(), e.into_bytes());
                    String::new()
                }
            };
            lock(&self.files).insert(key, (text, mtime));
            Ok(())
        })
    }

    fn rename(&self, root: PathBuf, from: RelPath, to: RelPath) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.carry(&root, &from, &to, false) })
    }

    fn copy(&self, root: PathBuf, from: RelPath, to: RelPath) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.carry(&root, &from, &to, true) })
    }

    fn trash(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            for path in paths {
                if !self.exists(&root, &path) {
                    return Err(not_found(&path));
                }
                let inside = |p: &String| p == path.as_str() || p.starts_with(&format!("{path}/"));
                lock(&self.files).retain(|(r, p), _| *r != root || !inside(p));
                lock(&self.binaries).retain(|(r, p), _| *r != root || !inside(p));
                lock(&self.dirs).retain(|(r, p)| *r != root || !inside(p));
                lock(&self.trashed).push(path.under(&root));
            }
            Ok(())
        })
    }

    /// Literal text only (case-insensitive for ASCII); `include` and
    /// `exclude` must be empty. Emits every result in one event, then
    /// `search.done`, before it returns.
    fn search(
        &self,
        id: SearchId,
        root: PathBuf,
        query: SearchQuery,
        sink: EventSink,
        cancel: SearchCancel,
    ) -> Result<()> {
        if query.regex || query.whole_word || !query.include.is_empty() || !query.exclude.is_empty()
        {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "the fake file service searches for literal text only",
            ));
        }
        let fold = |text: &str| {
            if query.case_sensitive {
                text.to_owned()
            } else {
                text.to_ascii_lowercase()
            }
        };
        lock(&self.searches).push(cancel.clone());
        let pattern = fold(&query.pattern);
        let utf16 = |text: &str, byte: usize| u32::try_from(text[..byte].encode_utf16().count());
        let mut files = Vec::new();
        for ((r, path), (text, _)) in lock(&self.files).iter() {
            if *r != root || cancel.is_cancelled() {
                continue;
            }
            let mut lines = Vec::new();
            for (n, line) in text.lines().enumerate() {
                let folded = fold(line);
                let ranges: Vec<[u32; 2]> = folded
                    .match_indices(&pattern)
                    .filter_map(|(at, m)| {
                        Some([utf16(line, at).ok()?, utf16(line, at + m.len()).ok()?])
                    })
                    .collect();
                if !ranges.is_empty() {
                    lines.push(LineMatch {
                        line: u32::try_from(n + 1).unwrap_or(u32::MAX),
                        text: line.to_owned(),
                        column: 0,
                        ranges,
                    });
                }
            }
            if !lines.is_empty() {
                files.push(FileMatches {
                    path: path.clone(),
                    lines,
                });
            }
        }
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let (file_count, line_count) = (
            count(files.len()),
            count(files.iter().map(|f| f.lines.len()).sum()),
        );
        if !files.is_empty() {
            sink.emit(SearchEvent::Results { id, files });
        }
        sink.emit(SearchEvent::Done {
            id,
            files: file_count,
            lines: line_count,
            truncated: false,
            cancelled: cancel.is_cancelled(),
        });
        Ok(())
    }

    fn watch(&self, project: ProjectId, root: PathBuf, sink: EventSink) -> Result<()> {
        if lock(&self.gone).contains(&root) {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                format!("{}: No such file or directory", root.display()),
            ));
        }
        lock(&self.watched).push((project, sink));
        Ok(())
    }

    fn unwatch(&self, project: &ProjectId) {
        lock(&self.watched).retain(|(id, _)| id != project);
    }
}

/// Records every file (as `path` under `root`, symlinks unresolved) and URL
/// it is asked to open.
#[derive(Debug, Default)]
pub struct RecordingOpener {
    pub opened: Mutex<Vec<(PathBuf, Option<u32>)>>,
    pub urls: Mutex<Vec<String>>,
    pub revealed: Mutex<Vec<PathBuf>>,
    /// Files opened in the default app (`None`) or in a picked app.
    pub handed: Mutex<Vec<(PathBuf, Option<PathBuf>)>>,
}

impl Opener for RecordingOpener {
    fn open_in_editor(&self, root: &Path, path: &RelPath, line: Option<u32>) -> Result<()> {
        lock(&self.opened).push((path.under(root), line));
        Ok(())
    }
    fn open_url(&self, url: &str) -> Result<()> {
        lock(&self.urls).push(url.to_owned());
        Ok(())
    }
    fn reveal(&self, root: &Path, path: &RelPath) -> Result<()> {
        lock(&self.revealed).push(path.under(root));
        Ok(())
    }
    fn open_default(&self, root: &Path, path: &RelPath) -> Result<()> {
        lock(&self.handed).push((path.under(root), None));
        Ok(())
    }
    fn open_with(&self, root: &Path, path: &RelPath, app: &Path) -> Result<()> {
        lock(&self.handed).push((path.under(root), Some(app.to_path_buf())));
        Ok(())
    }
}
