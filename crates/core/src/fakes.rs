//! In-memory fakes of every service, for tests in this and other crates
//! (enable the `fakes` feature in `[dev-dependencies]`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

mod attachments;
mod browser;
mod code;
mod db;
mod desktop;
mod ext;
mod forge;
mod git;
mod lsp;
mod ondevice;
mod pinned;
mod power;
mod remote;
mod servers;
mod simulator;
mod ssh;
mod tools;
mod tunnels;
mod worktrees;

/// An absolute path for tests on every OS, as a `&'static str`: the Unix
/// path itself, or with a drive in front on Windows (`C:/work/a`), where
/// `/work/a` is not absolute. Compare built paths as `Path`s, not strings.
#[macro_export]
macro_rules! test_path {
    ($path:literal) => {
        if cfg!(windows) {
            concat!("C:", $path)
        } else {
            $path
        }
    };
}

pub use attachments::MemoryAttachments;
pub use browser::{FAKE_PNG, FakeBrowser, FakePage};
pub use code::FakeCodeRunner;
pub use db::FakeDatabases;
pub use desktop::FakeDesktopApps;
pub use ext::FakeExtensions;
pub use forge::MemoryForge;
pub use git::MemoryGit;
pub use lsp::{FakeLanguageServers, FakeServer, HostRecord};
pub use ondevice::FakeOnDevice;
pub use pinned::FakePinnedFiles;
pub use power::{FakeBackups, FakeCrashReports, FakeKeepAwake, FakePowerSource};
pub use remote::FakeRemote;
pub use servers::{FakeDevServer, FakeDevServers};
pub use simulator::{FAKE_SCREEN, FakeSimulators, Typed};
pub use ssh::MemoryRemoteHosts;
#[cfg(test)]
pub(crate) use tools::before_hook;
pub use tools::tool;
pub use tunnels::FakeTunnels;
pub use worktrees::MemoryWorktrees;

use crate::path::RelPath;
use crate::protocol::agents::{
    AgentMessage, AgentSettings, AgentStatus, ContextBreakdown, PlanWindow, ProjectAgentConfig,
    ResumePoint, SandboxReport, SessionId, TurnUsage,
};
use crate::protocol::audit::{AuditEntry, AuditEvent, AuditOrder, AuditRange};
use crate::protocol::catalog::{Plugin, ServerPins};
use crate::protocol::fs::{DirEntry, DirListing, EntryKind, FileBody, FileContent, FileList};
use crate::protocol::levels::Level;
use crate::protocol::netproxy::{AllowedHost, Allowlist};
use crate::protocol::permissions::Decision;
use crate::protocol::policy::Policy;
use crate::protocol::projects::{
    Folder, FolderListing, Groups, Project, ProjectId, ProjectState, ProjectStatePatch,
};
use crate::protocol::search::{FileMatches, LineMatch, SearchEvent, SearchId, SearchQuery};
use crate::protocol::secrets::{SecretInfo, SecretStoreStatus, SecretValue};
use crate::protocol::terminals::{TermSize, TerminalId, TerminalsEvent};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{
    AgentHost, AgentImage, AgentRuntime, AgentSpec, AuditLog, BeforeTool, BoxFuture, CommandLine,
    EventSink, ExtProfile, FsService, LoopbackGrant, NetProxy, NetReporter, NetStarted, Opener,
    ProjectStore, Result, ResumeCommand, RunningAgent, Sandbox, SandboxProfile, SandboxStatus,
    SearchCancel, Secrets, ServerProfile, SessionStore, StoredSession, TerminalService, ToolRole,
};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn not_found(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("{what} not found"))
}

/// Projects kept in memory; ids are `p1`, `p2`, ... and time is a counter.
#[derive(Debug, Default)]
pub struct MemoryProjects {
    state: Mutex<(Vec<Project>, u64)>,
    saved: Mutex<BTreeMap<ProjectId, ProjectState>>,
    settings: Mutex<AgentSettings>,
    trusted: Mutex<BTreeMap<ProjectId, ProjectAgentConfig>>,
    policies: Mutex<BTreeMap<ProjectId, Policy>>,
    allowlists: Mutex<BTreeMap<ProjectId, Allowlist>>,
    servers: Mutex<BTreeMap<ProjectId, ServerPins>>,
    groups: Mutex<Groups>,
    /// Projects ever added, so ids are never reused.
    added: Mutex<u64>,
    /// Where `add` finds a folder really is, as a link would point.
    pub links: Mutex<BTreeMap<String, String>>,
}

impl ProjectStore for MemoryProjects {
    fn list(&self) -> Result<Vec<Project>> {
        let mut list = lock(&self.state).0.clone();
        list.sort_by_key(|p| std::cmp::Reverse(p.last_opened_ms));
        Ok(list)
    }

    fn add(&self, root: &Path) -> Result<Project> {
        let mut state = lock(&self.state);
        let root = root.to_string_lossy().into_owned();
        let root = lock(&self.links).get(&root).cloned().unwrap_or(root);
        if let Some(existing) = state.0.iter().find(|p| p.root == root) {
            return Ok(existing.clone());
        }
        let mut added = lock(&self.added);
        *added += 1;
        // The folder's name on every platform (`\` separates on Windows).
        let name = Path::new(&root)
            .file_name()
            .map_or_else(|| root.clone(), |n| n.to_string_lossy().into_owned());
        let project = Project {
            id: ProjectId(format!("p{added}")),
            name,
            parent: None,
            root,
            last_opened_ms: None,
            trusted: false,
        };
        state.0.push(project.clone());
        Ok(project)
    }

    fn remove(&self, id: &ProjectId) -> Result<()> {
        let mut state = lock(&self.state);
        let before = state.0.len();
        state.0.retain(|p| &p.id != id);
        if state.0.len() == before {
            return Err(not_found(&id.0));
        }
        lock(&self.saved).remove(id);
        lock(&self.trusted).remove(id);
        Ok(())
    }

    fn get(&self, id: &ProjectId) -> Result<Project> {
        lock(&self.state)
            .0
            .iter()
            .find(|p| &p.id == id)
            .cloned()
            .ok_or_else(|| not_found(&id.0))
    }

    fn touch(&self, id: &ProjectId) -> Result<Project> {
        let mut state = lock(&self.state);
        state.1 += 1;
        let now = state.1;
        let project = state
            .0
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or_else(|| not_found(&id.0))?;
        project.last_opened_ms = Some(now);
        Ok(project.clone())
    }

    fn state(&self, id: &ProjectId) -> Result<ProjectState> {
        self.get(id)?;
        Ok(lock(&self.saved).get(id).cloned().unwrap_or_default())
    }

    fn update_state(&self, id: &ProjectId, patch: ProjectStatePatch) -> Result<()> {
        self.get(id)?;
        patch.apply(lock(&self.saved).entry(id.clone()).or_default());
        Ok(())
    }

    fn set_trusted(&self, id: &ProjectId, trusted: Option<ProjectAgentConfig>) -> Result<Project> {
        let mut state = lock(&self.state);
        let project = state
            .0
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or_else(|| not_found(&id.0))?;
        project.trusted = trusted.is_some();
        let project = project.clone();
        let mut configs = lock(&self.trusted);
        match trusted {
            Some(config) => configs.insert(id.clone(), config),
            None => configs.remove(id),
        };
        Ok(project)
    }

    fn trusted_config(&self, id: &ProjectId) -> Result<Option<ProjectAgentConfig>> {
        self.get(id)?;
        Ok(lock(&self.trusted).get(id).cloned())
    }

    fn agent_settings(&self) -> Result<AgentSettings> {
        Ok(lock(&self.settings).clone())
    }

    fn policy(&self, id: &ProjectId) -> Result<Policy> {
        self.get(id)?;
        Ok(lock(&self.policies).get(id).cloned().unwrap_or_default())
    }

    fn set_policy(&self, id: &ProjectId, policy: &Policy) -> Result<()> {
        self.get(id)?;
        lock(&self.policies).insert(id.clone(), policy.clone());
        Ok(())
    }

    fn set_agent_settings(&self, settings: AgentSettings) -> Result<()> {
        *lock(&self.settings) = settings;
        Ok(())
    }

    fn allowlist(&self, id: &ProjectId) -> Result<Allowlist> {
        self.get(id)?;
        Ok(lock(&self.allowlists).get(id).cloned().unwrap_or_default())
    }

    fn set_allowlist(&self, id: &ProjectId, allowlist: &Allowlist) -> Result<()> {
        self.get(id)?;
        lock(&self.allowlists).insert(id.clone(), allowlist.clone());
        Ok(())
    }

    fn servers(&self, id: &ProjectId) -> Result<ServerPins> {
        self.get(id)?;
        Ok(lock(&self.servers).get(id).cloned().unwrap_or_default())
    }

    fn set_servers(&self, id: &ProjectId, servers: &ServerPins) -> Result<()> {
        self.get(id)?;
        lock(&self.servers).insert(id.clone(), servers.clone());
        Ok(())
    }

    fn groups(&self) -> Result<Groups> {
        Ok(lock(&self.groups).clone())
    }

    fn set_groups(&self, groups: &Groups) -> Result<()> {
        *lock(&self.groups) = groups.clone();
        Ok(())
    }

    fn rename(&self, id: &ProjectId, name: &str) -> Result<Project> {
        let mut state = lock(&self.state);
        let project = state
            .0
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or_else(|| not_found(&id.0))?;
        name.clone_into(&mut project.name);
        Ok(project.clone())
    }

    fn relocate(&self, id: &ProjectId, root: &Path) -> Result<Project> {
        let mut state = lock(&self.state);
        let root = root.to_string_lossy().into_owned();
        if !state.0.iter().any(|p| &p.id == id) {
            return Err(not_found(&id.0));
        }
        if state.0.iter().any(|p| p.root == root && &p.id != id) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                format!("{root} is another project's folder"),
            ));
        }
        let Some(project) = state.0.iter_mut().find(|p| &p.id == id) else {
            return Err(not_found(&id.0));
        };
        project.root = root;
        Ok(project.clone())
    }
}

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
    fn real_path(&self, path: String) -> BoxFuture<'_, Result<crate::services::RealPath>> {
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
            Ok(crate::services::RealPath {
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
            let key = (root, path.to_string());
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

    fn watch(&self, project: ProjectId, _root: PathBuf, sink: EventSink) -> Result<()> {
        lock(&self.watched).push((project, sink));
        Ok(())
    }

    fn unwatch(&self, project: &ProjectId) {
        lock(&self.watched).retain(|(id, _)| id != project);
    }
}

/// A sandbox that limits nothing: it records each profile and marks the
/// command line with `OVRA_FAKE_SANDBOX=1`, or fails when `fails`.
#[derive(Debug)]
pub struct FakeSandbox {
    pub status: SandboxStatus,
    pub fails: bool,
    pub wrapped: Mutex<Vec<SandboxProfile>>,
    /// The profile of each language server it wrapped.
    pub servers: Mutex<Vec<ServerProfile>>,
    /// The profile of each background run it wrapped.
    pub exts: Mutex<Vec<ExtProfile>>,
}

impl FakeSandbox {
    pub fn available() -> Self {
        Self {
            status: SandboxStatus::Available {
                name: "fake".into(),
                gaps: Vec::new(),
            },
            fails: false,
            wrapped: Mutex::default(),
            servers: Mutex::default(),
            exts: Mutex::default(),
        }
    }
}

impl Sandbox for FakeSandbox {
    fn status(&self) -> SandboxStatus {
        self.status.clone()
    }

    fn wrap(&self, profile: &SandboxProfile, mut line: CommandLine) -> Result<CommandLine> {
        lock(&self.wrapped).push(profile.clone());
        if self.fails {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "the fake sandbox fails",
            ));
        }
        line.env
            .push(("OVRA_FAKE_SANDBOX".into(), Some("1".into())));
        Ok(line)
    }

    fn contains_shell_commands(&self) -> bool {
        true
    }

    fn wrap_server(&self, profile: &ServerProfile, mut line: CommandLine) -> Result<CommandLine> {
        lock(&self.servers).push(profile.clone());
        if self.fails {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "the fake sandbox fails",
            ));
        }
        line.env
            .push(("OVRA_FAKE_SANDBOX".into(), Some("1".into())));
        Ok(line)
    }

    fn wrap_ext(&self, profile: &ExtProfile, mut line: CommandLine) -> Result<CommandLine> {
        lock(&self.exts).push(profile.clone());
        if self.fails || !self.wraps_ext() {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "the fake sandbox fails",
            ));
        }
        line.env
            .push(("OVRA_FAKE_SANDBOX".into(), Some("1".into())));
        Ok(line)
    }

    fn wraps_ext(&self) -> bool {
        matches!(self.status, SandboxStatus::Available { .. })
    }
}

/// A netproxy that proxies nothing: it records what each session's proxy
/// allows, hands out `fake-proxy:<session>` addresses, keeps each session's
/// reporter for tests to refuse through, and fails to start when `fails`
/// or when the session's proxy already runs.
#[derive(Debug, Default)]
pub struct FakeNetProxy {
    pub base: Vec<AllowedHost>,
    pub fails: bool,
    /// Running proxies: what each allows besides `base`, its reporter and
    /// the secrets it adds.
    pub running: Mutex<BTreeMap<SessionId, FakeProxyRun>>,
    /// Each running proxy's loopback grants: port and generation. Grants
    /// for a session without a running proxy are ignored.
    pub grants: Mutex<BTreeMap<SessionId, Vec<(u16, u64)>>>,
    /// Every start: the session, the agent it was started for, and how
    /// many hosts and secrets it was given besides `base`.
    pub starts: Mutex<Vec<ProxyStart>>,
    /// The browser doors opened, by session, with the sites each alone
    /// may reach; a door goes when its session's proxy stops.
    pub browsers: Mutex<BTreeMap<SessionId, Vec<AllowedHost>>>,
    /// Every fetch: the hosts it might reach and its URL.
    pub fetches: Mutex<Vec<(Vec<String>, String)>>,
}

/// One proxy start: the session, its agent, and how many hosts and secrets
/// it was given besides `base`.
pub type ProxyStart = (
    SessionId,
    Option<crate::protocol::agents::AgentKind>,
    usize,
    usize,
);

/// One fake proxy: its allowlist, reporter and secret bindings.
pub type FakeProxyRun = (Allowlist, NetReporter, Vec<SecretInfo>);

impl NetProxy for FakeNetProxy {
    fn base(&self) -> Allowlist {
        Allowlist {
            hosts: self.base.clone(),
        }
    }

    fn start(
        &self,
        session: SessionId,
        agent: Option<crate::protocol::agents::AgentKind>,
        allow: Allowlist,
        refusals: NetReporter,
        secrets: Vec<SecretInfo>,
    ) -> BoxFuture<'_, Result<NetStarted>> {
        lock(&self.starts).push((session.clone(), agent, allow.hosts.len(), secrets.len()));
        Box::pin(async move {
            if self.fails {
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "the fake netproxy fails",
                ));
            }
            let address = format!("fake-proxy:{}", session.0);
            let mut running = lock(&self.running);
            if running.contains_key(&session) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "the session's proxy already runs",
                ));
            }
            let ca_bundle = (!secrets.is_empty()).then(|| PathBuf::from("/fake-proxy/ca.pem"));
            running.insert(session, (allow, refusals, secrets));
            Ok(NetStarted { address, ca_bundle })
        })
    }

    /// Like `start`, without `base`: each host on 443 only.
    fn start_hosts(
        &self,
        session: SessionId,
        hosts: Vec<String>,
        refusals: NetReporter,
    ) -> BoxFuture<'_, Result<NetStarted>> {
        let allow = Allowlist {
            hosts: hosts
                .into_iter()
                .map(|host| AllowedHost {
                    host,
                    port: Some(443),
                })
                .collect(),
        };
        self.start(session, None, allow, refusals, Vec::new())
    }

    /// Answers `200` with `got <url>` for an `https://` URL to one of
    /// `hosts`, refuses any other.
    fn fetch(
        &self,
        hosts: Vec<String>,
        url: String,
        max: usize,
    ) -> BoxFuture<'_, Result<crate::services::Fetched>> {
        lock(&self.fetches).push((hosts.clone(), url.clone()));
        Box::pin(async move {
            let host = url
                .strip_prefix("https://")
                .and_then(|rest| rest.split('/').next())
                .unwrap_or("");
            if !hosts.iter().any(|h| h == host) {
                return Err(ProtocolError::new(
                    ErrorCode::Forbidden,
                    format!("{url} is not on the tool's hosts"),
                ));
            }
            let mut body = format!("got {url}").into_bytes();
            let cut = body.len() > max;
            body.truncate(max);
            Ok(crate::services::Fetched {
                status: 200,
                body,
                cut,
            })
        })
    }

    fn update(&self, session: &SessionId, allow: Allowlist) {
        if let Some(running) = lock(&self.running).get_mut(session) {
            running.0 = allow;
        }
    }

    fn grant(&self, session: &SessionId, grants: Vec<LoopbackGrant>) {
        // Like the real one: a session without a running proxy has nothing
        // to grant to.
        if !lock(&self.running).contains_key(session) {
            return;
        }
        let ports = grants.iter().map(|g| (g.port, g.generation)).collect();
        lock(&self.grants).insert(session.clone(), ports);
    }

    /// `fake-browser:<session>`, for a session whose proxy runs.
    fn browser(&self, session: &SessionId) -> BoxFuture<'_, Result<NetStarted>> {
        let session = session.clone();
        Box::pin(async move {
            if !lock(&self.running).contains_key(&session) {
                return Err(ProtocolError::new(
                    ErrorCode::NotFound,
                    "the session has no netproxy",
                ));
            }
            lock(&self.browsers).entry(session.clone()).or_default();
            Ok(NetStarted {
                address: format!("fake-browser:{}", session.0),
                ca_bundle: None,
            })
        })
    }

    fn allow_browser(&self, session: &SessionId, site: AllowedHost) {
        if !lock(&self.running).contains_key(session) {
            return;
        }
        let mut browsers = lock(&self.browsers);
        let sites = browsers.entry(session.clone()).or_default();
        if !sites.contains(&site) {
            sites.push(site);
        }
    }

    fn stop(&self, session: &SessionId) {
        lock(&self.grants).remove(session);
        lock(&self.running).remove(session);
        lock(&self.browsers).remove(session);
    }
}

/// An audit log in memory; `seq` counts up from 1, `at_ms` from 1 or
/// from just after [`MemoryAudit::starting_at`].
#[derive(Debug, Default)]
pub struct MemoryAudit {
    entries: Mutex<Vec<AuditEntry>>,
    start_ms: u64,
}

impl MemoryAudit {
    /// A log whose entries are dated just after `start_ms`, one ms apart.
    pub fn starting_at(start_ms: u64) -> Self {
        Self {
            start_ms,
            ..Self::default()
        }
    }
}

impl AuditLog for MemoryAudit {
    fn append(
        &self,
        project: &ProjectId,
        session: Option<&SessionId>,
        event: AuditEvent,
    ) -> Result<AuditEntry> {
        let mut entries = lock(&self.entries);
        let seq = entries.len() as u64 + 1;
        let entry = AuditEntry {
            seq,
            at_ms: self.start_ms + seq,
            project: project.clone(),
            session: session.cloned(),
            event,
        };
        entries.push(entry.clone());
        Ok(entry)
    }

    fn list(
        &self,
        project: &ProjectId,
        range: AuditRange,
        limit: usize,
    ) -> Result<Vec<AuditEntry>> {
        let entries = lock(&self.entries);
        let mut kept: Vec<AuditEntry> = entries
            .iter()
            .filter(|e| {
                &e.project == project
                    && (range.session.is_none() || e.session == range.session)
                    && range.after.is_none_or(|a| e.seq > a)
                    && range.before.is_none_or(|b| e.seq < b)
            })
            .cloned()
            .collect();
        if range.order == AuditOrder::NewestFirst {
            kept.reverse();
        }
        kept.truncate(limit);
        Ok(kept)
    }
}

/// Secrets in memory, always available.
#[derive(Debug, Default)]
pub struct MemorySecrets {
    secrets: Mutex<BTreeMap<(ProjectId, String), (SecretInfo, SecretValue)>>,
}

impl Secrets for MemorySecrets {
    fn status(&self) -> SecretStoreStatus {
        SecretStoreStatus::Available {
            name: "memory".into(),
        }
    }

    fn list(&self, project: &ProjectId) -> Result<Vec<SecretInfo>> {
        Ok(lock(&self.secrets)
            .iter()
            .filter(|((p, _), _)| p == project)
            .map(|(_, (info, _))| info.clone())
            .collect())
    }

    fn set(&self, project: &ProjectId, secret: SecretInfo, value: SecretValue) -> Result<()> {
        let key = (project.clone(), secret.name.clone());
        lock(&self.secrets).insert(key, (secret, value));
        Ok(())
    }

    fn remove(&self, project: &ProjectId, name: &str) -> Result<()> {
        lock(&self.secrets)
            .remove(&(project.clone(), name.to_owned()))
            .map(|_| ())
            .ok_or_else(|| no_secret(name))
    }

    fn remove_project(&self, project: &ProjectId) -> Result<()> {
        lock(&self.secrets).retain(|(p, _), _| p != project);
        Ok(())
    }

    fn value(&self, project: &ProjectId, name: &str) -> Result<SecretValue> {
        lock(&self.secrets)
            .get(&(project.clone(), name.to_owned()))
            .map(|(_, value)| value.clone())
            .ok_or_else(|| no_secret(name))
    }
}

fn no_secret(name: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("no secret named {name}"))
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

/// Long runs that run nothing: each waits until a test ends it with
/// [`FakeLongRuns::end`], and its log holds what the test said it wrote.
#[derive(Default)]
pub struct FakeLongRuns {
    /// Each run started: its id, line and log.
    pub started: Mutex<Vec<(String, CommandLine, PathBuf)>>,
    /// Each run stopped, by id.
    pub stopped: Mutex<Vec<String>>,
    /// Called once as the next run starts, before it runs.
    pub on_start: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    ended: Mutex<BTreeMap<String, crate::services::LongRunEnded>>,
    logs: Mutex<BTreeMap<PathBuf, String>>,
}

impl std::fmt::Debug for FakeLongRuns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeLongRuns").finish_non_exhaustive()
    }
}

impl FakeLongRuns {
    /// Run `id` writes `output` to its log, still running.
    pub fn write(&self, id: &str, output: &str) {
        let log = lock(&self.started)
            .iter()
            .find(|(run, _, _)| run == id)
            .map(|(_, _, log)| log.clone());
        if let Some(log) = log {
            lock(&self.logs).entry(log).or_default().push_str(output);
        }
    }

    /// Ends run `id` with `code`, its log holding `output`.
    pub fn end(&self, id: &str, code: Option<i32>, output: &str) {
        let log = lock(&self.started)
            .iter()
            .find(|(run, _, _)| run == id)
            .map(|(_, _, log)| log.clone());
        if let Some(log) = log {
            lock(&self.logs).insert(log, output.to_owned());
        }
        let ended = lock(&self.ended).remove(id);
        if let Some(ended) = ended {
            ended(code);
        }
    }
}

impl crate::services::LongRuns for FakeLongRuns {
    fn start(
        &self,
        id: &str,
        line: CommandLine,
        log: PathBuf,
        ended: crate::services::LongRunEnded,
    ) -> Result<()> {
        let on_start = lock(&self.on_start).take();
        if let Some(on_start) = on_start {
            on_start();
        }
        lock(&self.started).push((id.to_owned(), line, log));
        lock(&self.ended).insert(id.to_owned(), ended);
        Ok(())
    }

    fn tail(&self, log: &Path, max: usize) -> Result<(String, bool)> {
        let all = lock(&self.logs).get(log).cloned().unwrap_or_default();
        let mut from = all.len().saturating_sub(max);
        while !all.is_char_boundary(from) {
            from += 1;
        }
        Ok((all[from..].to_owned(), from > 0))
    }

    fn read_at(&self, log: &Path, from: u64, max: usize) -> Result<Vec<u8>> {
        let text = lock(&self.logs).get(log).cloned().unwrap_or_default();
        let from = usize::try_from(from).unwrap_or(usize::MAX).min(text.len());
        let to = from.saturating_add(max).min(text.len());
        Ok(text.as_bytes()[from..to].to_vec())
    }

    fn stop(&self, id: &str) {
        lock(&self.stopped).push(id.to_owned());
        self.end(id, None, "");
    }
}

/// Terminals that echo their input back as output; ids are `t1`, `t2`, ...
/// The scrollback is everything echoed so far.
#[derive(Debug, Default)]
pub struct EchoTerminals {
    open: Mutex<Vec<EchoTerminal>>,
    opened: Mutex<u64>,
    /// The command each terminal of `open_command` runs, by id.
    pub commands: Mutex<Vec<(TerminalId, CommandLine)>>,
}

#[derive(Debug)]
struct EchoTerminal {
    id: TerminalId,
    cwd: PathBuf,
    size: TermSize,
    sink: EventSink,
    output: String,
    seq: u64,
    exited: bool,
}

impl EchoTerminals {
    /// Working directory and size of each open terminal.
    pub fn open_terminals(&self) -> Vec<(TerminalId, PathBuf, TermSize)> {
        lock(&self.open)
            .iter()
            .map(|t| (t.id.clone(), t.cwd.clone(), t.size))
            .collect()
    }

    /// The program in terminal `id` exits; its screen stays readable.
    pub fn exit(&self, id: &TerminalId) {
        let _ = self.with(id, |t| t.exited = true);
    }

    fn with<T>(&self, id: &TerminalId, f: impl FnOnce(&mut EchoTerminal) -> T) -> Result<T> {
        let mut open = lock(&self.open);
        let terminal = open
            .iter_mut()
            .find(|t| &t.id == id)
            .ok_or_else(|| not_found(format!("terminal {}", id.0)))?;
        Ok(f(terminal))
    }
}

impl TerminalService for EchoTerminals {
    fn open_command(
        &self,
        command: CommandLine,
        size: TermSize,
        sink: EventSink,
    ) -> Result<TerminalId> {
        let id = self.open(command.cwd.clone(), size, sink)?;
        lock(&self.commands).push((id.clone(), command));
        Ok(id)
    }

    fn open_agent(&self, line: CommandLine, size: TermSize, sink: EventSink) -> Result<TerminalId> {
        self.open_command(line, size, sink)
    }

    /// The echoed input's last `rows` lines, the cursor after it.
    fn screen(&self, id: &TerminalId, history: usize) -> Result<crate::services::TermScreen> {
        self.with(id, |t| {
            let lines: Vec<&str> = t.output.split(['\r', '\n']).collect();
            let keep = usize::from(t.size.rows) + history;
            let shown = &lines[lines.len().saturating_sub(keep)..];
            let last = shown.last().map_or(0, |l| l.chars().count());
            crate::services::TermScreen {
                text: shown.join("\n").trim_end().to_owned(),
                cursor: (
                    u16::try_from(shown.len().saturating_sub(1)).unwrap_or(u16::MAX),
                    u16::try_from(last).unwrap_or(u16::MAX),
                ),
                seq: t.seq,
                alternate: false,
                running: !t.exited,
            }
        })
    }

    fn open(&self, cwd: PathBuf, size: TermSize, sink: EventSink) -> Result<TerminalId> {
        let mut opened = lock(&self.opened);
        *opened += 1;
        let id = TerminalId(format!("t{opened}"));
        lock(&self.open).push(EchoTerminal {
            id: id.clone(),
            cwd,
            size,
            sink,
            output: String::new(),
            seq: 0,
            exited: false,
        });
        Ok(id)
    }

    fn input(&self, id: &TerminalId, data: &str) -> Result<()> {
        self.with(id, |t| {
            t.seq += 1;
            t.output.push_str(data);
            t.sink.emit(TerminalsEvent::Output {
                id: id.clone(),
                data: data.to_owned(),
                seq: t.seq,
            });
        })
    }

    fn resize(&self, id: &TerminalId, new: TermSize) -> Result<()> {
        self.with(id, |t| t.size = new)
    }

    fn close(&self, id: &TerminalId) -> Result<()> {
        let sink = self.with(id, |t| t.sink.clone())?;
        lock(&self.open).retain(|t| &t.id != id);
        sink.emit(TerminalsEvent::Exited {
            id: id.clone(),
            code: Some(0),
        });
        Ok(())
    }

    fn scrollback(&self, id: &TerminalId) -> Result<(String, u64)> {
        self.with(id, |t| (t.output.clone(), t.seq))
    }

    fn running(&self) -> usize {
        lock(&self.open).len()
    }
}

/// Sessions kept in memory; share one between two cores to test a restart.
#[derive(Debug, Default)]
pub struct MemorySessions {
    sessions: Mutex<Vec<(StoredSession, Vec<AgentMessage>)>>,
    orchestration: Mutex<BTreeMap<String, String>>,
    direct: Mutex<Option<String>>,
}

impl SessionStore for MemorySessions {
    fn load(&self, max_messages: usize) -> Result<Vec<(StoredSession, Vec<AgentMessage>)>> {
        Ok(lock(&self.sessions)
            .iter()
            .map(|(session, messages)| {
                let skip = messages.len().saturating_sub(max_messages);
                (session.clone(), messages[skip..].to_vec())
            })
            .collect())
    }

    fn save(&self, session: &StoredSession) -> Result<()> {
        let mut sessions = lock(&self.sessions);
        match sessions
            .iter_mut()
            .find(|(s, _)| s.info.id == session.info.id)
        {
            Some((kept, _)) => *kept = session.clone(),
            None => sessions.push((session.clone(), Vec::new())),
        }
        Ok(())
    }

    fn append(&self, session: &SessionId, message: &AgentMessage) -> Result<()> {
        let mut sessions = lock(&self.sessions);
        let (_, messages) = sessions
            .iter_mut()
            .find(|(s, _)| &s.info.id == session)
            .ok_or_else(|| not_found(format!("session {}", session.0)))?;
        messages.push(message.clone());
        Ok(())
    }

    fn count(&self, session: &SessionId) -> Result<u64> {
        Ok(lock(&self.sessions)
            .iter()
            .find(|(s, _)| &s.info.id == session)
            .map_or(0, |(_, m)| m.len() as u64))
    }

    fn messages(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>> {
        let skip = usize::try_from(skip).unwrap_or(usize::MAX);
        Ok(lock(&self.sessions)
            .iter()
            .find(|(s, _)| &s.info.id == session)
            .map(|(_, m)| m.iter().skip(skip).take(take).cloned().collect())
            .unwrap_or_default())
    }

    fn texts(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>> {
        let all = self.messages(session, skip, take)?;
        Ok(all
            .into_iter()
            .filter(|m| {
                matches!(
                    m,
                    AgentMessage::UserText { .. } | AgentMessage::AssistantText { .. }
                )
            })
            .collect())
    }

    fn remove(&self, session: &SessionId) -> Result<()> {
        lock(&self.sessions).retain(|(s, _)| &s.info.id != session);
        Ok(())
    }

    fn load_orchestration(&self) -> Result<Vec<(String, String)>> {
        Ok(lock(&self.orchestration).clone().into_iter().collect())
    }

    fn save_orchestration(&self, changed: &[(String, String)], gone: &[String]) -> Result<()> {
        let mut parts = lock(&self.orchestration);
        for key in gone {
            parts.remove(key);
        }
        parts.extend(changed.iter().cloned());
        Ok(())
    }

    fn load_direct(&self) -> Result<Option<String>> {
        Ok(lock(&self.direct).clone())
    }

    fn save_direct(&self, json: &str) -> Result<()> {
        *lock(&self.direct) = Some(json.to_owned());
        Ok(())
    }
}

/// One step of a [`ScriptedAgent`] turn.
#[derive(Debug, Clone)]
pub enum Step {
    /// Writes assistant text.
    Say(&'static str),
    /// Writes assistant text a few words at a time, then the whole message,
    /// as an agent that streams its text does.
    Stream(&'static str),
    /// Starts writing assistant text a few words at a time and is still
    /// writing it when the turn is interrupted or the session stopped, so
    /// a front end can see text that streams in.
    Partial(&'static str),
    /// Asks to use a tool. If allowed, reports a successful result; if
    /// denied, an error result with the denial message. An allowed call of
    /// one of Ovra's tools (`mcp__ovra__<name>`, input = its arguments) goes
    /// to the IDE tools and reports their answer; an allowed `Write`
    /// (`file_path` relative to the session's folder, `content`) goes to
    /// the [`ScriptedAgent::writes_files`] writer, if any.
    Use {
        tool: &'static str,
        input: serde_json::Value,
    },
    /// Fails the session.
    Fail(&'static str),
    /// Goes on after this many milliseconds (of paused time in a test).
    Wait(u64),
    /// Marks this name done in the agent's [`Signals`].
    Signal(&'static str),
    /// Goes on once a session sharing the agent's [`Signals`] ran
    /// `Signal` with this name (at once if one did already).
    Until(&'static str),
    /// Reports what runs in the background from now on: one command per
    /// entry, its text both id and description; empty when nothing does.
    /// `stop_background` takes one out; its output is `output of <id>`.
    /// An entry starting `watch:` is a watch, not a command.
    Background(&'static [&'static str]),
}

/// An agent that plays a script: turn 0 on start, turn N on the N-th
/// message; a worker answers a message that is only a note from Ovra with
/// an empty turn instead. After the last turn it waits idle. It reports `scripted-<id>` as
/// its own session id, or keeps the one it resumes. An interrupt skips the rest of
/// the turn. Needs a Tokio runtime.
#[derive(Default)]
pub struct ScriptedAgent {
    turns: Vec<Vec<Step>>,
    /// Scripts for sessions with IDE tools of a role, instead of `turns`.
    roles: Vec<(ToolRole, Vec<Vec<Step>>)>,
    writer: Option<Arc<Writer>>,
    signals: Signals,
    hooks: bool,
    /// Every spec it was started with.
    pub started: Mutex<Vec<AgentSpec>>,
    /// Set, each turn's end says where the conversation stands
    /// (`<own id>#<n>`, the process's n-th turn), and a branch at a reply
    /// (`resume_at`) reports `<resumed>@<reply>` as its own id.
    pub points: AtomicBool,
    /// Every side question's spec, in order; each is answered
    /// `Aside: <question>`...
    pub asides: Mutex<Vec<AgentSpec>>,
    /// ...once this is notified, if set.
    pub aside_gate: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// The Coordinator's turns (`converse`) answer once this is notified, if set.
    pub converse_gate: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// The Coordinator's look after a report (`answer_once` without a
    /// `<message>`) answers once this is notified, if set.
    pub follow_gate: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// A tool call each kept-conversation answer runs before it writes,
    /// told to its `partial` first.
    pub converse_doing: Mutex<Option<crate::protocol::agents::Activity>>,
    /// What `ask_once` answers; `None` refuses, as a runtime that cannot.
    pub once: Mutex<Option<String>>,
    /// Every `ask_once` spec, in order.
    pub asked_once: Mutex<Vec<AgentSpec>>,
    /// Every `answer_once` spec, in order. A message (the text inside
    /// `<message>` marks) that ends with `?` is answered `Answer: <message>`
    /// and the facts' git line if it names a branch; one that starts with
    /// "Also" goes to the last task the facts label (`TASK Tn`); one that
    /// starts with "Remember " keeps the rest (`REMEMBER preference: ...`)
    /// under a short reply; one that
    /// starts with "Resume" goes on with every stopped or failed line the
    /// facts label (`RESUME T1 A1 A3`); one that starts with a word in
    /// brackets (`[TASK A2] ...`) answers that word; any other asks for a
    /// task. The Coordinator's look after a report (no `<message>`) goes
    /// on with every failed line when the person's last line says "Take it
    /// on", writes a note for "Keep me posted", and is quiet otherwise.
    pub answered_once: Mutex<Vec<AgentSpec>>,
    /// Set, `answer_once` fails with it.
    pub answer_error: Mutex<Option<String>>,
    /// `converse` (the Coordinator's kept conversation): the conversation
    /// each turn went on with (`None` for a new one), in order.
    pub conversed: Mutex<Vec<Option<String>>>,
    /// The context each `converse` turn says it read; 1000 when unset.
    pub context_tokens: Mutex<Option<u64>>,
    /// Set, `converse` fails with it when it goes on with a conversation.
    pub resume_error: Mutex<Option<String>>,
    /// How much of the plan's five-hour window running sessions say is
    /// used (`plan_usage`); 42 when unset.
    pub plan_used: Arc<Mutex<Option<u32>>>,
    /// The images sent with messages after a start, in order.
    pub images: Arc<Mutex<Vec<AgentImage>>>,
    /// Every level a running session was asked for, in order.
    pub levels: Arc<Mutex<Vec<Level>>>,
    /// What `project_config` reports for every project...
    pub config: Mutex<ProjectAgentConfig>,
    /// ...except for these folders.
    pub configs: Mutex<BTreeMap<PathBuf, ProjectAgentConfig>>,
    /// The sandbox it reports after each spawn (`None`: without one).
    pub sandbox: Mutex<Option<SandboxReport>>,
    /// The other accounts' folders it finds (`AgentRuntime::config_dirs`).
    pub config_dirs: Mutex<Vec<PathBuf>>,
    /// The conversations it finds in every folder, as kept, newest first
    /// (`AgentRuntime::conversations`).
    pub conversations: Mutex<Vec<crate::protocol::agents::TerminalConversation>>,
    /// Every `resume_command` asked, in order; each answers
    /// `claude --resume <id>` in its folder.
    pub resume_commands: Mutex<Vec<ResumeCommand>>,
    /// The plugins it finds installed, for every account.
    pub plugins: Mutex<Vec<Plugin>>,
    /// The person's own MCP servers it finds, for every account and project.
    pub own_servers: Mutex<Vec<crate::services::OwnServer>>,
    /// The account folder each `own_servers` call named, in order.
    pub own_servers_asked: Mutex<Vec<Option<PathBuf>>>,
    /// What its marketplaces offer (`AgentRuntime::market`).
    pub market: Mutex<crate::services::MarketListing>,
    /// Every plugin installed and marketplace added, in order:
    /// `install <id>`, `add <source>`.
    pub plugin_calls: Mutex<Vec<String>>,
    /// The account folder it names (`AgentRuntime::account_dir`), for
    /// every account; `None`: none.
    pub account: Mutex<Option<PathBuf>>,
    /// The provider it stands in for; `None`: Claude, able to do everything.
    provider: Option<crate::protocol::agents::ProviderInfo>,
    /// Providers it also stands in for, after the first.
    also: Vec<crate::protocol::agents::ProviderInfo>,
    /// What `setup` says of a provider; one not listed is ready.
    pub setups:
        Mutex<BTreeMap<crate::protocol::agents::AgentKind, crate::protocol::agents::SetupState>>,
    /// Every cloud session started, in order; the n-th is `session_cloudn`.
    pub cloud_starts: Mutex<Vec<crate::services::CloudStart>>,
    /// Every message sent to a cloud session, in order.
    pub cloud_sends: Mutex<Vec<crate::services::CloudSend>>,
    /// Set, `cloud_start` fails with it.
    pub cloud_error: Mutex<Option<String>>,
}

/// Writes a file for an allowed `Write` step: the absolute path and text.
type Writer = dyn Fn(&Path, &str) -> std::io::Result<()> + Send + Sync;

impl std::fmt::Debug for ScriptedAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptedAgent")
            .field("turns", &self.turns)
            .field("roles", &self.roles)
            .field("configs", &self.configs)
            .field("writes_files", &self.writer.is_some())
            .finish_non_exhaustive()
    }
}

impl ScriptedAgent {
    pub fn new(turns: Vec<Vec<Step>>) -> Self {
        Self {
            turns,
            ..Self::default()
        }
    }

    /// Stands in for `provider` instead of Claude, such as an ACP agent
    /// without an enforced policy.
    #[must_use]
    pub fn as_provider(mut self, provider: crate::protocol::agents::ProviderInfo) -> Self {
        self.provider = Some(provider);
        self
    }

    /// Stands in for `provider` too, such as Codex for a team's parts.
    #[must_use]
    pub fn also_provider(mut self, provider: crate::protocol::agents::ProviderInfo) -> Self {
        self.also.push(provider);
        self
    }

    /// Sessions with IDE tools of `role` play `turns` instead.
    #[must_use]
    pub fn for_role(mut self, role: ToolRole, turns: Vec<Vec<Step>>) -> Self {
        self.roles.push((role, turns));
        self
    }

    /// Allowed `Write` steps call `writer`; the core itself never touches
    /// files, so a front end that wants real changes passes one.
    #[must_use]
    pub fn writes_files(
        mut self,
        writer: impl Fn(&Path, &str) -> std::io::Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.writer = Some(Arc::new(writer));
        self
    }

    /// `Signal` and `Until` steps of this agent's sessions meet those of
    /// every agent given the same `signals`, so one session can wait for
    /// another's step instead of for a guessed time.
    #[must_use]
    pub fn shares_signals(mut self, signals: &Signals) -> Self {
        self.signals = signals.clone();
        self
    }

    /// `Use` steps pass through the `PreToolUse` hook first
    /// ([`AgentHost::before_tool`]) and settle after their result, as the
    /// real runtime does, so direct mode knows the agent changed a file.
    #[must_use]
    pub fn runs_hooks(mut self) -> Self {
        self.hooks = true;
        self
    }
}

/// The pid [`ScriptedAgent`] reports for a session: 1000 plus its number
/// (`s3` runs as 1003).
pub fn fake_pid(session: &SessionId) -> u32 {
    1000 + session
        .0
        .trim_start_matches('s')
        .parse::<u32>()
        .unwrap_or(0)
}

impl AgentRuntime for ScriptedAgent {
    fn account_dir(&self, _: Option<PathBuf>) -> Option<PathBuf> {
        lock(&self.account).clone()
    }

    fn conversations(
        &self,
        _: crate::protocol::agents::AgentKind,
        _: PathBuf,
        _: Option<PathBuf>,
        limit: usize,
    ) -> BoxFuture<'_, Vec<crate::protocol::agents::TerminalConversation>> {
        let mut found = lock(&self.conversations).clone();
        found.truncate(limit);
        Box::pin(async move { found })
    }

    fn resume_command(&self, resume: ResumeCommand) -> BoxFuture<'_, Result<CommandLine>> {
        let line = CommandLine {
            program: PathBuf::from("claude"),
            args: vec!["--resume".into(), resume.id.clone().into()],
            env: Vec::new(),
            cwd: resume.cwd.clone(),
        };
        lock(&self.resume_commands).push(resume);
        Box::pin(async move { Ok(line) })
    }

    /// Claude's saved calls, mapped as its runtime maps them.
    fn tool_call(
        &self,
        _: crate::protocol::agents::AgentKind,
        name: &str,
        input: &serde_json::Value,
    ) -> crate::protocol::agents::ToolCall {
        tool(name, input.clone()).call
    }

    /// Claude, able to do everything, like the runtime it stands in for,
    /// unless it stands in for another provider.
    fn providers(&self) -> Vec<crate::protocol::agents::ProviderInfo> {
        use crate::protocol::agents::{AgentKind, Capabilities, ProviderInfo};
        if let Some(provider) = &self.provider {
            let mut all = vec![provider.clone()];
            all.extend(self.also.iter().cloned());
            return all;
        }
        let all = Capabilities {
            approvals: true,
            enforced_policy: true,
            ide_tools: true,
            read_only_role: true,
            resume: true,
            fork: true,
            interrupt: true,
            text_deltas: true,
            subagents: true,
            usage: true,
            cost: true,
            billing: true,
            accounts: true,
            images: true,
            folder_when_allowed: false,
        };
        let mut providers = vec![ProviderInfo {
            id: AgentKind::Claude,
            name: "Claude".to_owned(),
            capabilities: all,
            terminal: None,
        }];
        providers.extend(self.also.iter().cloned());
        providers
    }

    fn setup(
        &self,
        agent: crate::protocol::agents::AgentKind,
        path: Option<PathBuf>,
        _: Option<PathBuf>,
    ) -> BoxFuture<'_, crate::protocol::agents::AgentSetup> {
        let state = lock(&self.setups)
            .get(&agent)
            .cloned()
            .unwrap_or(crate::protocol::agents::SetupState::Ready);
        Box::pin(async move {
            crate::protocol::agents::AgentSetup {
                path: path.map(|p| p.to_string_lossy().into_owned()),
                executable: None,
                version: None,
                state,
                billing: None,
                api_key_in_env: false,
                install: None,
            }
        })
    }

    fn start(&self, spec: AgentSpec, host: AgentHost) -> Result<Box<dyn RunningAgent>> {
        let own = match (&spec.resume, &spec.resume_at) {
            (Some(from), Some(at)) => format!("{from}@{at}"),
            (Some(id), None) => id.clone(),
            (None, _) => format!("scripted-{}", spec.session.0),
        };
        let points = self.points.load(Ordering::SeqCst).then(|| own.clone());
        host.agent_session(own);
        // Like the real runtime, which reports after each spawn.
        host.sandboxed(lock(&self.sandbox).clone());
        host.process(fake_pid(&spec.session));
        let turns = self
            .roles
            .iter()
            .find(|(role, _)| Some(*role) == spec.tools)
            .map_or_else(|| self.turns.clone(), |(_, turns)| turns.clone());
        let background = Background::default();
        let tools = Tools {
            role: spec.tools,
            cwd: spec.cwd.clone(),
            writer: self.writer.clone(),
            hooks: self.hooks,
            background: background.clone(),
            signals: self.signals.clone(),
        };
        // A session in a terminal draws a prompt and echoes what is typed.
        let screen = spec.terminal.then(|| host.clone());
        if let Some(screen) = &screen {
            screen.screen("> ");
        }
        lock(&self.started).push(spec);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Option<String>>();
        let interrupted = Arc::new(Interrupted::default());
        let process = ScriptedProcess {
            tx,
            interrupted: interrupted.clone(),
            images: self.images.clone(),
            levels: self.levels.clone(),
            screen,
            host: host.clone(),
            background,
            plan_used: self.plan_used.clone(),
        };
        tokio::spawn(async move {
            let mut turns = turns.into_iter();
            let mut next = turns.next();
            let mut ended = 0;
            loop {
                if let Some(steps) = next.take() {
                    host.status(AgentStatus::Working);
                    interrupted.flag.store(false, Ordering::SeqCst);
                    if !play(&host, &tools, steps, &interrupted).await {
                        return;
                    }
                }
                // As the Claude runtime: a stopped turn says so before it ends.
                if interrupted.flag.load(Ordering::SeqCst) {
                    host.message(AgentMessage::Interrupted);
                }
                ended += 1;
                host.message(AgentMessage::TurnEnd {
                    usage: TurnUsage::default(),
                    point: points.as_ref().map(|own| ResumePoint {
                        conversation: own.clone(),
                        message: format!("{own}#{ended}"),
                    }),
                });
                host.status(AgentStatus::Idle);
                match rx.recv().await {
                    // A worker reads a note from Ovra alone (an overlap,
                    // say) in a turn of its own that does nothing, so the
                    // note does not play the turn meant for a reply.
                    Some(Some(text))
                        if tools.role == Some(ToolRole::Worker) && only_a_note(&text) =>
                    {
                        next = Some(Vec::new());
                    }
                    Some(Some(_)) => next = turns.next(),
                    Some(None) | None => break,
                }
            }
            host.status(AgentStatus::Stopped);
        });
        Ok(Box::new(process))
    }

    fn project_config(&self, root: PathBuf) -> BoxFuture<'_, Result<ProjectAgentConfig>> {
        Box::pin(async move {
            let config = lock(&self.configs).get(&root).cloned();
            Ok(config.unwrap_or_else(|| lock(&self.config).clone()))
        })
    }

    fn config_dirs(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async move { lock(&self.config_dirs).clone() })
    }

    fn plugins(&self, _: Option<PathBuf>) -> BoxFuture<'_, Vec<Plugin>> {
        Box::pin(async move { lock(&self.plugins).clone() })
    }

    fn own_servers(
        &self,
        config_dir: Option<PathBuf>,
        _: PathBuf,
    ) -> BoxFuture<'_, Vec<crate::services::OwnServer>> {
        lock(&self.own_servers_asked).push(config_dir);
        Box::pin(async move { lock(&self.own_servers).clone() })
    }

    fn market(
        &self,
        _: crate::protocol::agents::AgentKind,
        _: crate::services::PluginAccount,
    ) -> BoxFuture<'_, Result<crate::services::MarketListing>> {
        Box::pin(async move { Ok(lock(&self.market).clone()) })
    }

    /// Lists the plugin as installed and off in the person's settings; the
    /// call names the command it accepted, if any.
    fn install_plugin(
        &self,
        _: crate::protocol::agents::AgentKind,
        _: crate::services::PluginAccount,
        id: String,
        accept: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let accepted = accept
                .map(|c| format!(" accepting {c}"))
                .unwrap_or_default();
            lock(&self.plugin_calls).push(format!("install {id}{accepted}"));
            for found in &mut lock(&self.market).plugins {
                if found.id == id {
                    found.installed = true;
                }
            }
            lock(&self.plugins).push(Plugin {
                agent: crate::protocol::agents::AgentKind::Claude,
                name: id.split('@').next().unwrap_or(&id).to_owned(),
                id,
                ..Plugin::default()
            });
            Ok(())
        })
    }

    fn add_marketplace(
        &self,
        _: crate::protocol::agents::AgentKind,
        _: crate::services::PluginAccount,
        source: String,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            lock(&self.plugin_calls).push(format!("add {source}"));
            Ok(())
        })
    }

    fn aside(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let answer = format!("Aside: {}", spec.prompt);
        lock(&self.asides).push(spec);
        let gate = lock(&self.aside_gate).clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            Ok(answer)
        })
    }

    fn answer_once(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let message = spec
            .prompt
            .rsplit_once("<message>\n")
            .and_then(|(_, rest)| rest.split_once("\n</message>"))
            .map(|(message, _)| message.trim().to_owned())
            .unwrap_or_default();
        // An edited line is answered as its new words.
        let message = message
            .split_once("<edited>\n")
            .and_then(|(_, rest)| rest.split_once("\n</edited>"))
            .map_or(message.clone(), |(new, _)| new.to_owned());
        // The person's own words, without Ovra's note of their `!` commands.
        let own = message
            .split("\n\n<ovra-note>")
            .next()
            .unwrap_or_default()
            .to_owned();
        // The branch, when the facts name one, as a real answer would.
        let branch = spec
            .prompt
            .lines()
            .find(|l| l.starts_with("Git: on branch "))
            .map(|l| format!("\n\n{}", l.trim_start_matches("Git: ")))
            .unwrap_or_default();
        // The last task the facts list by label, for a follow-up.
        let label = spec
            .prompt
            .lines()
            .rev()
            .filter_map(|l| l.strip_prefix("- T")?.split_once(':'))
            .find_map(|(n, _)| n.parse::<usize>().ok());
        // Every stopped or failed line of the project's tasks and agents.
        let ended: Vec<String> = spec
            .prompt
            .lines()
            .filter_map(|l| {
                let (kind, rest) = l.strip_prefix("- ")?.split_at_checked(1)?;
                let (n, rest) = rest.split_once(':')?;
                let ended = rest.contains(": stopped") || rest.contains(": failed");
                (matches!(kind, "A" | "T") && ended).then(|| format!("{kind}{n}"))
            })
            .collect();
        // A question the rules settle: a rules line "Always pick X." and
        // the option X.
        let by_rule = spec
            .prompt
            .split_once("<question>\n")
            .and_then(|(rules, question)| {
                rules.lines().find_map(|line| {
                    let pick = line.strip_prefix("Always pick ")?.strip_suffix('.')?;
                    let n = question.lines().find_map(|l| {
                        let (n, rest) = l.split_once(". ")?;
                        rest.contains(&format!(">{pick}<")).then_some(n)
                    })?;
                    Some(format!("OPTION {n}\nRULE {line}"))
                })
            });
        let settles = spec.prompt.contains("<question>\n");
        // Each open question the facts list, with its recommended option.
        let recommended: Vec<String> = spec
            .prompt
            .lines()
            .filter_map(|l| {
                let (n, rest) = l.strip_prefix("- Q")?.split_once(':')?;
                let before = &rest[..rest.find(" (recommended)")?];
                let at = before.rfind(". <untrusted")?;
                let option = before[..at].rsplit(' ').next()?;
                Some(format!("Q{n}={option}"))
            })
            .collect();
        // The Coordinator's own look after a report: by the person's last line.
        let follow = !spec.prompt.contains("<message>\n") && spec.prompt.contains("<conversation>");
        // The Coordinator's check of a lead's first plan: slides asked for
        // and no deck planned is a miss.
        let plan_check = (spec.prompt.contains("<asked>\n"))
            .then(|| spec.prompt.split_once("<plan>\n"))
            .flatten()
            .map(|(asked, plan)| {
                if asked.contains("slides") && !plan.contains("deck") {
                    "They asked for slides; the plan makes notes.".to_owned()
                } else {
                    "FITS".to_owned()
                }
            });
        let person = spec
            .prompt
            .lines()
            .rev()
            .find_map(|l| l.strip_prefix("Person: "))
            .unwrap_or_default()
            .to_owned();
        let spec_alone = spec.prompt.contains("set you to decide on your own");
        // Ovra's guide, sent for a `GUIDE` answer: its first section's title.
        let guided = spec.prompt.split_once("<ovra-guide>\n").map(|(_, guide)| {
            let first = guide.lines().next().unwrap_or("");
            // Asks again on keys, as a Coordinator that ignores its role would.
            if first.contains("Keyboard") {
                "GUIDE more keys".to_owned()
            } else {
                format!("From the guide: {first}")
            }
        });
        lock(&self.answered_once).push(spec);
        if let Some(error) = lock(&self.answer_error).clone() {
            return Box::pin(async move { Err(ProtocolError::new(ErrorCode::Internal, error)) });
        }
        let answer = if let Some(guided) = guided {
            guided
        } else if let Some(checked) = plan_check {
            checked
        } else if follow {
            // The person asked, or set it to decide on its own (ADR 0028).
            if person.contains("Take it on") || spec_alone {
                format!("RESUME {}", ended.join(" ")).trim_end().to_owned()
            } else if person.contains("Keep me posted") {
                "The login fix moved on.".to_owned()
            } else if person.contains("slides") {
                "Here: [slides.md](slides.md).\nNEXT: Open the slides\n- NEXT: Make a real deck"
                    .to_owned()
            } else {
                "QUIET".to_owned()
            }
        } else if settles {
            by_rule.unwrap_or_else(|| "NONE".to_owned())
        } else if own.ends_with('?') {
            format!("Answer: {own}{branch}")
        } else if let Some(note) = message.strip_prefix("Remember ") {
            format!("Noted.\nREMEMBER preference: {note}")
        } else if let (true, Some(label)) = (message.starts_with("Also"), label) {
            format!("TASK T{label}")
        } else if message.starts_with("Take both") {
            // Each pick its own, one twice: a question that takes several keeps each once.
            "ANSWER Q1=1 Q1=2 Q1=1".to_owned()
        } else if message.starts_with("Take what you recommend") {
            format!("ANSWER {}", recommended.join(" "))
        } else if let Some((word, _)) = message.strip_prefix('[').and_then(|m| m.split_once(']')) {
            // `{lt}`: a `<` the model writes that the person's line does not hold.
            word.replace("{lt}", "<")
        } else if message.starts_with("Resume") {
            format!("RESUME {}", ended.join(" ")).trim_end().to_owned()
        } else {
            "START_TASK".to_owned()
        };
        let gate = follow.then(|| lock(&self.follow_gate).clone()).flatten();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            Ok(answer)
        })
    }

    /// [`Self::answer_once`], telling `partial` the answer a word at a time.
    fn answer_streaming(
        &self,
        spec: AgentSpec,
        partial: crate::services::Partial,
    ) -> BoxFuture<'_, Result<String>> {
        let answer = self.answer_once(spec);
        Box::pin(async move {
            let answer = answer.await?;
            let mut so_far = String::new();
            for word in answer.split_inclusive(' ') {
                so_far.push_str(word);
                partial(crate::services::Progress {
                    text: &so_far,
                    doing: None,
                });
            }
            Ok(answer)
        })
    }

    fn converse(
        &self,
        spec: AgentSpec,
        partial: crate::services::Partial,
    ) -> BoxFuture<'_, Result<crate::services::Conversed>> {
        let went_on = spec.resume.clone();
        let failed = went_on
            .as_ref()
            .and_then(|_| lock(&self.resume_error).clone());
        let made = {
            let mut conversed = lock(&self.conversed);
            conversed.push(went_on.clone());
            conversed.len()
        };
        let context_tokens = lock(&self.context_tokens).unwrap_or(1000);
        let gate = lock(&self.converse_gate).clone();
        if let Some(doing) = lock(&self.converse_doing).as_ref() {
            partial(crate::services::Progress {
                text: "",
                doing: Some(doing),
            });
        }
        let answer = self.answer_streaming(spec, partial);
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            if let Some(error) = failed {
                return Err(ProtocolError::new(ErrorCode::Internal, error));
            }
            Ok(crate::services::Conversed {
                text: answer.await?,
                conversation: Some(went_on.unwrap_or_else(|| format!("conv-{made}"))),
                context_tokens,
            })
        })
    }

    fn cloud_start(
        &self,
        start: crate::services::CloudStart,
    ) -> BoxFuture<'_, Result<crate::services::CloudSession>> {
        let error = lock(&self.cloud_error).clone();
        let mut starts = lock(&self.cloud_starts);
        starts.push(start);
        let id = format!("session_cloud{}", starts.len());
        Box::pin(async move {
            match error {
                Some(e) => Err(ProtocolError::new(ErrorCode::Unavailable, e)),
                None => Ok(crate::services::CloudSession {
                    url: format!("https://claude.ai/code/{id}"),
                    id,
                }),
            }
        })
    }

    fn cloud_send(&self, send: crate::services::CloudSend) -> BoxFuture<'_, Result<()>> {
        lock(&self.cloud_sends).push(send);
        Box::pin(async { Ok(()) })
    }

    fn ask_once(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let edited = edited(&spec.prompt);
        lock(&self.asked_once).push(spec);
        let answer = lock(&self.once).clone().or(edited);
        Box::pin(async move {
            answer.ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "no answer"))
        })
    }
}

/// The answer to an edit (`docs/specs/inline-edit.md`) when `once` is
/// not set: the selection with its lines that are not blank in capitals,
/// in a fence.
fn edited(prompt: &str) -> Option<String> {
    if !prompt.starts_with(crate::agents::edit::PROMPT_START) {
        return None;
    }
    let mut lines = prompt
        .lines()
        .skip_while(|l| !l.starts_with("The selection, lines"));
    lines.next()?;
    let fence = lines.next()?;
    let selection: Vec<String> = lines
        .take_while(|l| *l != fence)
        .map(str::to_uppercase)
        .collect();
    Some(format!("```\n{}\n```", selection.join("\n")))
}

/// Whether `text` is notes from Ovra and nothing else, as
/// [`crate::provenance`] marks them.
fn only_a_note(text: &str) -> bool {
    text.split("\n\n<ovra-note>\n")
        .enumerate()
        .all(|(i, part)| {
            let part = if i == 0 {
                part.strip_prefix("<ovra-note>\n")
            } else {
                Some(part)
            };
            part.and_then(|rest| rest.strip_suffix("\n</ovra-note>"))
                .is_some_and(|note| !note.contains("</ovra-note>"))
        })
}

/// What a scripted session's allowed tool calls reach.
struct Tools {
    role: Option<ToolRole>,
    cwd: PathBuf,
    writer: Option<Arc<Writer>>,
    hooks: bool,
    background: Background,
    signals: Signals,
}

/// Names that scripted sessions mark done ([`Step::Signal`]) and wait for
/// ([`Step::Until`]); shared by the agents given the same one.
#[derive(Debug, Clone, Default)]
pub struct Signals(Arc<(Mutex<Vec<&'static str>>, tokio::sync::Notify)>);

impl Signals {
    fn signal(&self, name: &'static str) {
        lock(&self.0.0).push(name);
        self.0.1.notify_waiters();
    }

    async fn until(&self, name: &'static str) {
        loop {
            let notified = self.0.1.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if lock(&self.0.0).contains(&name) {
                return;
            }
            notified.await;
        }
    }
}

#[cfg(test)]
mod signal_tests {
    use super::Signals;

    #[tokio::test]
    async fn a_session_waits_for_a_named_step_and_not_for_another() {
        let signals = Signals::default();
        let waiting = tokio::spawn({
            let signals = signals.clone();
            async move { signals.until("lead waits").await }
        });
        tokio::task::yield_now().await;
        signals.signal("other");
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());
        signals.signal("lead waits");
        assert!(waiting.await.is_ok());
        // A name already signalled lets the next one through at once.
        signals.until("lead waits").await;
    }
}

/// What a scripted session runs in the background, shared by its script
/// and its process.
#[derive(Debug, Clone, Default)]
struct Background(Arc<Mutex<Vec<&'static str>>>);

impl Background {
    fn set(&self, host: &AgentHost, ids: Vec<&'static str>) {
        let tasks = ids
            .iter()
            .map(|id| crate::services::BackgroundTask {
                id: (*id).to_owned(),
                description: (*id).to_owned(),
                // A `watch:` id stands for a watch (the agent's `Monitor`).
                kind: if id.starts_with("watch:") {
                    crate::protocol::agents::BackgroundKind::Watch
                } else {
                    crate::protocol::agents::BackgroundKind::Command
                },
            })
            .collect();
        *lock(&self.0) = ids;
        host.background(tasks);
    }
}

impl Tools {
    /// The result of an allowed call: output and whether it is an error.
    async fn run(&self, host: &AgentHost, tool: &str, input: serde_json::Value) -> (String, bool) {
        if let Some(name) = tool.strip_prefix(crate::orchestration::IDE_TOOL_PREFIX) {
            let Some(role) = self.role else {
                return ("this session has no Ovra tools".to_owned(), true);
            };
            let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": name, "arguments": input}});
            let result = host.call_ide(role, call).await.unwrap_or_default();
            let result = &result["result"];
            let text = result["content"][0]["text"].as_str().unwrap_or("no answer");
            return (text.to_owned(), result["isError"] == true);
        }
        if let ("Write", Some(writer)) = (tool, &self.writer) {
            let path = self
                .cwd
                .join(input["file_path"].as_str().unwrap_or_default());
            let content = input["content"].as_str().unwrap_or_default();
            return match writer(&path, content) {
                Ok(()) => ("done".to_owned(), false),
                Err(e) => (e.to_string(), true),
            };
        }
        ("done".to_owned(), false)
    }
}

/// Plays one turn; `false` if the session failed.
async fn play(
    host: &AgentHost,
    tools: &Tools,
    steps: Vec<Step>,
    interrupted: &Interrupted,
) -> bool {
    for (n, step) in steps.into_iter().enumerate() {
        if interrupted.flag.load(Ordering::SeqCst) {
            break;
        }
        match step {
            Step::Say(text) => host.message(AgentMessage::AssistantText {
                at_ms: None,
                text: text.to_owned(),
                parent: None,
            }),
            Step::Stream(text) => {
                stream(host, text);
                host.message(AgentMessage::AssistantText {
                    at_ms: None,
                    text: text.to_owned(),
                    parent: None,
                });
            }
            Step::Partial(text) => {
                stream(host, text);
                interrupted.wait().await;
            }
            Step::Use { tool, input } => {
                let id = format!("tool{n}");
                let request = self::tool(tool, input.clone());
                host.message(AgentMessage::ToolUse {
                    id: id.clone(),
                    name: tool.to_owned(),
                    input: input.clone(),
                    call: request.call.clone(),
                    parent: None,
                });
                let refused = if tools.hooks {
                    match host.before_tool(Some(&id), &request).await {
                        BeforeTool::Deny(why) => Some(why),
                        BeforeTool::Proceed | BeforeTool::Ask(_) | BeforeTool::Contain(_) => None,
                    }
                } else {
                    None
                };
                let (output, is_error) = match refused {
                    Some(why) => (why, true),
                    None => {
                        let answer = host.ask(request, None, None).await;
                        match answer.decision {
                            Decision::Allow => tools.run(host, tool, input).await,
                            Decision::Deny => (answer.message.unwrap_or_default(), true),
                        }
                    }
                };
                host.message(AgentMessage::ToolResult {
                    tool_use_id: id,
                    output,
                    is_error,
                    parent: None,
                });
                if tools.hooks {
                    host.tools_settled().await;
                }
            }
            Step::Fail(message) => {
                host.status(AgentStatus::Failed {
                    message: message.to_owned(),
                });
                return false;
            }
            Step::Wait(ms) => tokio::time::sleep(std::time::Duration::from_millis(ms)).await,
            Step::Signal(name) => tools.signals.signal(name),
            Step::Until(name) => tools.signals.until(name).await,
            Step::Background(ids) => tools.background.set(host, ids.to_vec()),
        }
    }
    true
}

/// Writes `text` as deltas of a word each.
fn stream(host: &AgentHost, text: &str) {
    for word in text.split_inclusive(' ') {
        host.text_delta(word.to_owned());
    }
}

/// `flag` is set by an interrupt until the next turn starts; `wake` ends a
/// [`Step::Partial`] at an interrupt or a stop.
#[derive(Debug, Default)]
struct Interrupted {
    flag: AtomicBool,
    stopped: AtomicBool,
    wake: tokio::sync::Notify,
}

impl Interrupted {
    fn set(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.wake.notify_one();
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.wake.notify_one();
    }

    async fn wait(&self) {
        while !self.flag.load(Ordering::SeqCst) && !self.stopped.load(Ordering::SeqCst) {
            self.wake.notified().await;
        }
    }
}

#[derive(Debug)]
struct ScriptedProcess {
    tx: tokio::sync::mpsc::UnboundedSender<Option<String>>,
    interrupted: Arc<Interrupted>,
    images: Arc<Mutex<Vec<AgentImage>>>,
    levels: Arc<Mutex<Vec<Level>>>,
    /// The host of a session in a terminal, which shows what is typed.
    screen: Option<AgentHost>,
    host: AgentHost,
    background: Background,
    plan_used: Arc<Mutex<Option<u32>>>,
}

impl RunningAgent for ScriptedProcess {
    fn background_output(
        &self,
        job: &str,
    ) -> crate::services::BoxFuture<'static, Result<crate::protocol::agents::BackgroundOutput>>
    {
        let known = lock(&self.background.0).contains(&job);
        let output = format!("output of {job}");
        Box::pin(async move {
            if !known {
                return Err(ProtocolError::new(ErrorCode::NotFound, "no such task"));
            }
            Ok(crate::protocol::agents::BackgroundOutput {
                output,
                truncated: false,
            })
        })
    }

    fn stop_background(&self, job: &str) -> Result<()> {
        let mut ids = lock(&self.background.0).clone();
        ids.retain(|id| *id != job);
        self.background.set(&self.host, ids);
        Ok(())
    }

    fn send(&self, text: String) -> Result<()> {
        self.tx
            .send(Some(text))
            .map_err(|_| ProtocolError::new(ErrorCode::Conflict, "the session has ended"))
    }

    fn send_with_images(&self, text: String, images: Vec<AgentImage>) -> Result<()> {
        lock(&self.images).extend(images);
        self.send(text)
    }

    fn interrupt(&self) -> Result<()> {
        self.interrupted.set();
        Ok(())
    }

    fn set_level(&self, level: Level) -> Result<()> {
        lock(&self.levels).push(level);
        Ok(())
    }

    fn context(&self) -> crate::services::BoxFuture<'static, Result<ContextBreakdown>> {
        use crate::protocol::agents::{ContextPart, ContextPartKind};
        let part = |name: &str, tokens, kind| ContextPart {
            name: name.to_owned(),
            tokens,
            kind,
        };
        Box::pin(async move {
            Ok(ContextBreakdown {
                used: 21_000,
                window: 200_000,
                parts: vec![
                    part("System prompt", 8_000, ContextPartKind::Used),
                    part("System tools", 4_000, ContextPartKind::Used),
                    part("Messages", 9_000, ContextPartKind::Used),
                    part("Autocompact buffer", 33_000, ContextPartKind::Buffer),
                    part("Free space", 146_000, ContextPartKind::Free),
                ],
            })
        })
    }

    fn plan_usage(&self) -> crate::services::BoxFuture<'static, Result<Vec<PlanWindow>>> {
        let window = |name: &str, used_percent| PlanWindow {
            name: name.to_owned(),
            used_percent,
            resets_at_ms: Some(1_795_000_000_000),
        };
        let used = lock(&self.plan_used).unwrap_or(42);
        Box::pin(async move { Ok(vec![window("5 hours", used), window("Week", 63)]) })
    }

    fn screen_input(&self, data: &str) -> Result<()> {
        match &self.screen {
            Some(host) => {
                host.screen(data);
                Ok(())
            }
            None => Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this session has no terminal",
            )),
        }
    }

    fn screen_resize(&self, _: crate::protocol::terminals::TermSize) -> Result<()> {
        self.screen_input("")
    }

    fn stop(&self) {
        self.interrupted.stop();
        let _ = self.tx.send(None);
    }
}

/// A [`ResourceMonitor`](crate::services::ResourceMonitor) that reports
/// what a test set: the machine's load and the usage of each root pid.
#[derive(Debug, Default)]
pub struct FakeResources {
    system: Mutex<crate::protocol::resources::SystemLoad>,
    trees: Mutex<BTreeMap<u32, crate::protocol::resources::Usage>>,
    asked: Mutex<Vec<Vec<u32>>>,
    prompting: Mutex<BTreeMap<u32, Vec<crate::services::Prompting>>>,
    stopped: Mutex<Vec<(u32, u32, String)>>,
    machine: Mutex<Option<crate::services::Machine>>,
}

impl FakeResources {
    /// A computer with `cpus` cores and `gib` GiB of memory; set it before
    /// Ovra first reads it, which it keeps.
    pub fn set_machine(&self, cpus: u32, gib: u64) {
        *lock(&self.machine) = Some(crate::services::Machine {
            cpus,
            memory_total_bytes: gib << 30,
        });
    }

    /// A machine with `total` bytes of memory, `available` of them free,
    /// and its CPU `cpu_percent` busy.
    pub fn set_system(&self, total: u64, available: u64, cpu_percent: u32) {
        let mut system = lock(&self.system);
        system.memory_total_bytes = total;
        system.memory_available_bytes = available;
        system.cpu_percent = cpu_percent;
    }

    /// Swap of `swap_total` bytes with `swap_used` in use, the system's own
    /// memory word, and `simulators` bytes taken by simulators.
    pub fn set_memory(
        &self,
        swap_total: u64,
        swap_used: u64,
        level: Option<crate::protocol::resources::MemoryLevel>,
        simulators: u64,
    ) {
        let mut system = lock(&self.system);
        system.swap_total_bytes = swap_total;
        system.swap_used_bytes = swap_used;
        system.memory_level = level;
        system.simulators_bytes = simulators;
    }

    /// The tree rooted at `pid` takes `usage`.
    pub fn set_tree(&self, pid: u32, usage: crate::protocol::resources::Usage) {
        lock(&self.trees).insert(pid, usage);
    }

    /// The tree rooted at `root` runs `name` as `pid`, using `cpu_percent`.
    pub fn set_prompting(&self, root: u32, pid: u32, name: &str, cpu_percent: u32) {
        let mut prompting = lock(&self.prompting);
        let list = prompting.entry(root).or_default();
        list.retain(|p| p.pid != pid);
        list.push(crate::services::Prompting {
            pid,
            name: name.to_owned(),
            cpu_percent,
        });
    }

    /// Each process stopped so far: its root, pid and name.
    pub fn stopped(&self) -> Vec<(u32, u32, String)> {
        lock(&self.stopped).clone()
    }

    /// The roots of every sample so far.
    pub fn asked(&self) -> Vec<Vec<u32>> {
        lock(&self.asked).clone()
    }
}

impl crate::services::ResourceMonitor for FakeResources {
    fn sample(&self, roots: &[u32]) -> crate::services::ResourceSample {
        lock(&self.asked).push(roots.to_vec());
        let trees = lock(&self.trees);
        let prompting = lock(&self.prompting);
        crate::services::ResourceSample {
            system: *lock(&self.system),
            trees: roots.iter().map(|pid| trees.get(pid).copied()).collect(),
            prompting: roots
                .iter()
                .map(|pid| prompting.get(pid).cloned().unwrap_or_default())
                .collect(),
        }
    }

    fn stop(&self, root: u32, pid: u32, name: &str) -> bool {
        let mut prompting = lock(&self.prompting);
        let Some(list) = prompting.get_mut(&root) else {
            return false;
        };
        let before = list.len();
        list.retain(|p| !(p.pid == pid && p.name == name));
        let stopped = list.len() < before;
        if stopped {
            lock(&self.stopped).push((root, pid, name.to_owned()));
        }
        stopped
    }

    fn machine(&self) -> Option<crate::services::Machine> {
        *lock(&self.machine)
    }
}

/// What a [`FakeDebuggers`] program does when it runs on.
#[derive(Debug, Clone)]
pub enum FakeDebugStep {
    /// It stops on thread 1 for `reason`, with this top frame
    /// (`stackTrace`'s first entry).
    Stop {
        reason: String,
        frame: serde_json::Value,
    },
    /// It writes `output` and ends with `code`.
    Exit { code: i64, output: String },
}

/// A debug adapter that runs nothing: it answers the requests Ovra sends as
/// an adapter would, and each start, continue or step takes the next
/// scripted [`FakeDebugStep`] (none: it keeps running).
#[derive(Default)]
pub struct FakeDebuggers {
    /// Each adapter started: its id and line.
    pub started: Mutex<Vec<(String, CommandLine)>>,
    /// Each request: the session id, command and arguments.
    pub requests: Mutex<Vec<(String, String, serde_json::Value)>>,
    /// What the program does next, in order.
    pub steps: Mutex<std::collections::VecDeque<FakeDebugStep>>,
    /// The next start fails to set up, the adapter saying this on stderr.
    pub missing: Mutex<Option<String>>,
    /// Breakpoint lines the adapter cannot place.
    pub unplaceable: Mutex<BTreeSet<u64>>,
    /// The locals `variables` gives.
    pub locals: Mutex<Vec<(String, String)>>,
    sinks: Mutex<BTreeMap<String, Arc<dyn crate::services::DebugSink>>>,
    frame: Mutex<serde_json::Value>,
}

impl std::fmt::Debug for FakeDebuggers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeDebuggers").finish_non_exhaustive()
    }
}

impl FakeDebuggers {
    fn run_on(&self, sink: &Arc<dyn crate::services::DebugSink>) {
        let step = lock(&self.steps).pop_front();
        match step {
            Some(FakeDebugStep::Stop { reason, frame }) => {
                *lock(&self.frame) = frame;
                sink.event(
                    "stopped",
                    serde_json::json!({"reason": reason, "threadId": 1}),
                );
            }
            Some(FakeDebugStep::Exit { code, output }) => {
                sink.event(
                    "output",
                    serde_json::json!({"category": "stdout", "output": output}),
                );
                sink.event("exited", serde_json::json!({"exitCode": code}));
                sink.event("terminated", serde_json::json!({}));
            }
            None => {}
        }
    }

    fn end(&self, id: &str, stderr: &str) {
        let sink = lock(&self.sinks).remove(id);
        if let Some(sink) = sink {
            sink.ended(stderr.to_owned());
        }
    }
}

impl crate::services::Debuggers for FakeDebuggers {
    fn start(
        &self,
        id: &str,
        line: CommandLine,
        sink: Arc<dyn crate::services::DebugSink>,
    ) -> Result<()> {
        lock(&self.started).push((id.to_owned(), line));
        lock(&self.sinks).insert(id.to_owned(), sink);
        Ok(())
    }

    fn request(
        &self,
        id: &str,
        command: &str,
        arguments: serde_json::Value,
    ) -> BoxFuture<'static, Result<serde_json::Value>> {
        use serde_json::json;
        lock(&self.requests).push((id.to_owned(), command.to_owned(), arguments.clone()));
        let Some(sink) = lock(&self.sinks).get(id).cloned() else {
            return Box::pin(async { Err(ProtocolError::new(ErrorCode::NotFound, "ended")) });
        };
        let answer = match command {
            "initialize" => match lock(&self.missing).take() {
                Some(stderr) => {
                    self.end(id, &stderr);
                    Err(ProtocolError::new(
                        ErrorCode::NotFound,
                        "the debugger ended",
                    ))
                }
                None => Ok(json!({"supportsConfigurationDoneRequest": true})),
            },
            "launch" => {
                sink.event("initialized", json!({}));
                Ok(json!({}))
            }
            "setBreakpoints" => {
                let unplaceable = lock(&self.unplaceable).clone();
                let placed: Vec<serde_json::Value> = arguments["breakpoints"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|b| {
                        let line = b["line"].as_u64().unwrap_or(0);
                        if unplaceable.contains(&line) {
                            json!({"verified": false, "message": "no code here"})
                        } else {
                            json!({"verified": true, "line": line})
                        }
                    })
                    .collect();
                Ok(json!({ "breakpoints": placed }))
            }
            "setExceptionBreakpoints" => Ok(json!({})),
            "configurationDone" | "continue" | "next" | "stepIn" | "stepOut" => {
                self.run_on(&sink);
                Ok(json!({}))
            }
            "stackTrace" => {
                let top = lock(&self.frame).clone();
                Ok(json!({"stackFrames": [top, {"id": 2, "name": "main", "line": 1}]}))
            }
            "scopes" => Ok(json!({"scopes": [
                {"name": "Locals", "presentationHint": "locals", "variablesReference": 7}
            ]})),
            "variables" => {
                let locals: Vec<serde_json::Value> = lock(&self.locals)
                    .iter()
                    .map(|(name, value)| json!({"name": name, "value": value}))
                    .collect();
                Ok(json!({ "variables": locals }))
            }
            "evaluate" => Ok(
                json!({"result": format!("= {}", arguments["expression"].as_str().unwrap_or(""))}),
            ),
            "disconnect" => {
                self.end(id, "");
                Ok(json!({}))
            }
            other => Err(ProtocolError::new(
                ErrorCode::BadRequest,
                format!("unknown {other}"),
            )),
        };
        Box::pin(async move { answer })
    }

    fn stop(&self, id: &str) {
        self.end(id, "");
    }
}
