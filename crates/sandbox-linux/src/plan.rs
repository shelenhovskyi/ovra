//! What one session's sandbox shows: the mounts bubblewrap makes, in order,
//! and what Landlock lets the helper write. Later mounts cover earlier
//! ones, so the order is: hide, bind back, then the protected paths
//! read-only on top.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ovra_services::protected::AGENT_STATE_IN_HOME;
use ovra_services::protocol::projects::ProjectId;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{
    AgentState, CommandLine, ProfileKind, ProfileNetwork, ProviderLists, Result, SandboxProfile,
    WorkEnv,
};
use sha2::{Digest as _, Sha256};

use crate::helper::Landlock;
use crate::helper::OUTER_FLAG;
use crate::{HELPER_FLAG, Setup, invalid, os};

mod ext;
mod server;

/// The protected paths of `ovra-sandbox`, handed over by it (it depends on
/// this crate, not the other way round).
#[derive(Debug, Clone, Copy)]
pub struct Protected {
    /// Under `work_dir`; `**/name` is any depth.
    pub work_dir: &'static [&'static str],
}

/// The variables every sandbox keeps from Ovra's environment, besides an
/// agent's own ([`ProviderLists::env`]): every other one is removed, so
/// tokens such as `GITHUB_TOKEN`, `GH_TOKEN`, `NPM_TOKEN`, `AWS_*`
/// credentials and `SSH_AUTH_SOCK` stay out (owner approved, amending ADR
/// 0006). Whole names only: a prefix such as `CLAUDE_CODE_` would let
/// `CLAUDE_CODE_OAUTH_TOKEN` through. The proxy variables, `PATH` and
/// `TMPDIR` are set by the plan itself. First the person's own and their
/// terminal's, then ([`ENV_TOOLS`]) what their tools need.
const ENV_PERSON: [&str; 12] = [
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "TERM",
    "COLORTERM",
    "NO_COLOR",
];

/// See [`ENV_PERSON`].
const ENV_TOOLS: [&str; 7] = [
    // Certificate bundles, for networks that inspect TLS.
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    // Toolchain homes.
    "CARGO_HOME",
    "RUSTUP_HOME",
    "NVM_DIR",
    "GOPATH",
];

/// Where TLS clients look for a CA bundle: OpenSSL and rustls, Node,
/// Python requests, curl, git.
const CA_BUNDLE_VARS: [&str; 5] = [
    "SSL_CERT_FILE",
    "NODE_EXTRA_CA_CERTS",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    "GIT_SSL_CAINFO",
];

/// Protected folders made empty in the session's folder when missing, so
/// the agent cannot create them (`.claude/settings.json` hooks, other
/// agents' MCP servers and hooks, editor tasks, `.ovra/servers.json`
/// commands) for the user's own tools to run later. Those an agent's
/// session made are removed again once the last sandbox of the work dir
/// has ended ([`crate::made`]); those a pod made stay.
const FOLDERS_MADE: [&str; 10] = [
    ".claude",
    ".codex",
    ".gemini",
    ".cursor",
    ".opencode",
    ".vscode",
    ".idea",
    ".zed",
    ".devcontainer",
    ".ovra",
];

/// Protected files made empty at the top of the session's folder when
/// missing, for the same reason: agent instructions, MCP servers and
/// `direnv` scripts the user's own tools would load later, and the list of
/// ignored files Ovra copies into the project's next worktrees
/// (`.worktreeinclude`). Empty files show
/// in git status, so whoever made them (agents and pods alike) removes
/// them again once the last sandbox of the work dir has ended, if they are
/// still empty. One in a folder below stays to the review.
const FILES_MADE: [&str; 6] = [
    "CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
    ".mcp.json",
    ".envrc",
    ".worktreeinclude",
];

/// Which of [`FILES_MADE`] the protected list names at the top of the
/// work dir, as `name` or `**/name`.
fn files_made(protected: &[&str]) -> impl Iterator<Item = &'static str> {
    FILES_MADE.into_iter().filter(|name| {
        protected
            .iter()
            .any(|p| p == name || p.strip_prefix("**/") == Some(name))
    })
}

/// Package caches builds write, relative to the home folder. Each session
/// gets its project's own copy (empty at first), shared by all the
/// project's work dirs ([`cache_key`]), bound where the cache is if that
/// cache or its parent exists: one shared with the user's own builds would
/// let an agent plant a package they later run.
const CACHES: [&str; 5] = [
    ".cargo/registry",
    ".cargo/git",
    ".npm",
    ".cache/pip",
    ".cache/pnpm",
];

/// Files that stay readable from the home folder. Not all of
/// `~/.config/git`: git's credential store keeps `credentials` there.
const HOME_READ: [&str; 4] = [
    ".gitconfig",
    ".config/git/config",
    ".config/git/ignore",
    ".config/git/attributes",
];

/// Secrets inside readable folders of the home folder: covered by
/// `/dev/null`.
const SECRETS: [&str; 3] = ["credentials", "credentials.toml", "credentials.json"];

/// Secrets deeper in bound folders, covered the same way, `*` being each
/// folder there: npm's global config in a Node folder, where
/// `npm config set --global` writes registry tokens. The bound folder
/// itself (`~/.npm-global`, one nvm version), every version of nvm
/// (`~/.nvm`) and of volta (`~/.volta`).
const SECRETS_BELOW: [&str; 3] = [
    "etc/npmrc",
    "versions/node/*/etc/npmrc",
    "tools/image/node/*/etc/npmrc",
];

/// Folders under the home folder whose `bin` on `PATH` brings the whole
/// folder (the toolchain's libraries live next to it). Any other `bin` is
/// bound alone: `~/.docker`, `~/.pulumi` or `~/.fly` keep tokens next to it.
const TOOLCHAINS: [&str; 12] = [
    ".cargo",
    ".rustup",
    ".nvm",
    ".volta",
    ".bun",
    ".deno",
    "go",
    ".pyenv",
    ".rbenv",
    ".sdkman",
    ".npm-global",
    ".yarn",
];

/// Folders under the home folder a program's own folder is never bound
/// from, whatever their depth.
const NEVER_BOUND: [&str; 7] = [
    ".config",
    ".ssh",
    ".aws",
    ".gnupg",
    ".docker",
    ".kube",
    ".local/share/keyrings",
];

/// Folders that may show the home folder or other disks by another path.
const OTHER_ROUTES: [&str; 4] = ["/mnt", "/media", "/sysroot", "/.snapshots"];

/// The port inside the sandbox where the helper bridges the netproxy.
pub(crate) const PROXY_PORT: u16 = 3128;

/// A walk for `**/` names stops after this many entries.
const WALK_LIMIT: usize = 500_000;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mount {
    /// Bound read-only at the same path.
    Ro(PathBuf),
    /// Bound writable at the same path.
    Rw(PathBuf),
    /// An empty private folder.
    Tmpfs(PathBuf),
    /// `/dev/null` over a file.
    Null(PathBuf),
    /// A folder of Ovra's, bound writable at `at`.
    Private { from: PathBuf, at: PathBuf },
}

/// The sandbox of one session.
#[derive(Debug)]
pub(crate) struct Plan {
    home: PathBuf,
    mounts: Vec<Mount>,
    /// The folders and files Landlock lets the agent write.
    writable: Vec<PathBuf>,
    network: ProfileNetwork,
    /// Ports the helper listens on inside the sandbox and forwards to the
    /// netproxy with `OVRA-LOCAL <port>`.
    forward: Vec<u16>,
    path: OsString,
    /// Folders of [`FOLDERS_MADE`] an agent's plan made, and files of
    /// [`FILES_MADE`] any plan made: removed again once every sandbox of
    /// the work dir and everything they started are gone.
    temporary: Vec<PathBuf>,
    /// The protected folders (`true`) and empty files of [`FOLDERS_MADE`],
    /// [`FILES_MADE`] and the drafts folder that the sandbox binds, made
    /// by this plan or an earlier one: the helper makes them again if
    /// another sandbox's cleaner removed them before this one's holds the
    /// record.
    bound_made: Vec<(PathBuf, bool)>,
    /// The work dir's record of those folders, held shared while the
    /// sandbox runs (agents and pods; [`crate::made`]).
    record: Option<PathBuf>,
    kind: Kind,
    /// An agent session's own state, with the account's configuration
    /// folder resolved: the agent is pointed at that path, which the
    /// sandbox shows even when the one it was given goes through a link in
    /// the hidden home folder.
    agent_state: Option<AgentState>,
    /// The work dir's variables, set on the sandbox's own line.
    work_env: Option<WorkEnv>,
}

/// Who the sandbox is for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// An agent session: its agent's state and variables, and the working
    /// folder its line names.
    Agent,
    /// A server pod (a profile that exposes ports): an agent's sandbox
    /// without any agent's state (all of [`AGENT_STATE_IN_HOME`] stays
    /// hidden), with [`ENV_PERSON`] and [`ENV_TOOLS`] alone. Servers run
    /// the project's code, not an agent: they get no login, no transcripts
    /// and no agent or cloud-provider variables.
    Pod,
    /// The agent browser: a pod's sandbox without the home folder's tools,
    /// git settings and caches; Chromium needs only its profile folder.
    /// It runs web pages with Chromium's own sandbox off, so it gets
    /// nothing of the person's that it does not need.
    Browser,
    /// A language server: the variables a pod keeps, the line's own
    /// variables over the plan's, and the project as its working folder.
    Server { project: PathBuf },
    /// An extension's background run: `LANG` alone of Ovra's variables,
    /// the line's own over the plan's, and its data folder as its working
    /// folder.
    Ext { data: PathBuf },
}

impl Plan {
    pub(crate) fn new(setup: &Setup, profile: &SandboxProfile) -> Result<Self> {
        let home = real(&setup.home)?;
        let work_dir = real(&profile.work_dir)?;
        if !work_dir.is_dir() {
            return Err(invalid(format!("{} is not a folder", work_dir.display())));
        }
        let more = more_work_dirs(&work_dir, profile)?;
        let grants = granted(setup, &home, profile)?;
        let exposes_home = |p: &Path| home.starts_with(real(p).unwrap_or_else(|_| p.to_path_buf()));
        for path in std::iter::once(&work_dir)
            .chain(&profile.read)
            .chain(&profile.write)
            .chain(&more)
        {
            if exposes_home(path) {
                return Err(invalid(format!(
                    "the sandbox does not let an agent into {}: it holds the home folder",
                    path.display()
                )));
            }
        }
        let own = match (&profile.agent_state, profile.kind) {
            (Some(state), ProfileKind::Agent) => Some(AgentState {
                lists: state.lists,
                config_dir: match &state.config_dir {
                    Some(dir) => Some(account_dir(state.lists, dir, &home, &work_dir, setup)?),
                    None => None,
                },
            }),
            _ => None,
        };
        // Every agent's own configuration stays read-only, whatever the
        // project, the provider and the account: the default account's and
        // every other one's.
        for path in std::iter::once(&work_dir)
            .chain(&profile.write)
            .chain(&more)
        {
            let path = real(path).unwrap_or_else(|_| path.clone());
            if holds_agent_state(&path, &home) {
                return Err(invalid(format!(
                    "the sandbox does not let an agent write {}: it holds an agent's own settings",
                    path.display()
                )));
            }
        }
        let mut plan = Self {
            home: home.clone(),
            mounts: Vec::new(),
            writable: vec!["/tmp".into(), "/dev".into(), home.clone()],
            network: profile.network.clone(),
            forward: ports(profile)?,
            path: OsString::new(),
            temporary: Vec::new(),
            bound_made: Vec::new(),
            record: None,
            agent_state: own.clone(),
            work_env: profile.work_env.clone(),
            kind: match profile.kind {
                ProfileKind::Agent => Kind::Agent,
                ProfileKind::Pod => Kind::Pod,
                ProfileKind::Browser => Kind::Browser,
            },
        };
        plan.hide(setup, &home);
        let shown: Vec<PathBuf> = std::iter::once(work_dir.clone())
            .chain(
                profile
                    .read
                    .iter()
                    .chain(&profile.write)
                    .filter_map(|p| real(p).ok())
                    .chain(more.iter().cloned())
                    .chain(grants.iter().map(|(p, _)| p.clone())),
            )
            .collect();
        let caches = cache_key(profile.project.as_ref(), &work_dir);
        plan.home_back(setup, (&home, &work_dir), &caches, &shown, own.as_ref());
        for read in &profile.read {
            if let Ok(read) = real(read) {
                plan.mounts.push(Mount::Ro(read));
            }
        }
        for write in &profile.write {
            plan.rw(real(write)?);
        }
        for (path, write) in &grants {
            if *write {
                plan.rw(path.clone());
            } else {
                plan.mounts.push(Mount::Ro(path.clone()));
            }
        }
        let read_only = profile.work_dir_read_only;
        if read_only {
            plan.mounts.push(Mount::Ro(work_dir.clone()));
        } else {
            plan.rw(work_dir.clone());
        }
        for dir in &more {
            plan.rw(dir.clone());
        }
        let mut hidden: Vec<PathBuf> = setup.hidden.iter().filter_map(|h| real(h).ok()).collect();
        hidden.sort_by_key(|h| h.components().count());
        // Held while folders are made and recorded, so no cleaner of an
        // ended sandbox removes them meanwhile.
        let record = crate::made::record_of(&setup.data_dir, &project_key(&work_dir));
        let held = crate::made::hold(&record).map_err(|e| {
            invalid(format!(
                "cannot keep track of the folders made for the sandbox in {}: {e}",
                record.display()
            ))
        })?;
        // A read-only work dir needs no protected paths: nothing in it is
        // writable, so nothing is made there either. Every more work dir is
        // writable and protected the same way.
        let writable_dirs: Vec<&PathBuf> = std::iter::once(&work_dir)
            .filter(|_| !read_only)
            .chain(&more)
            .collect();
        let absent = |dir: &Path, name: &str| fs::symlink_metadata(dir.join(name)).is_err();
        let missing: Vec<PathBuf> = writable_dirs
            .iter()
            .flat_map(|dir| {
                FOLDERS_MADE
                    .into_iter()
                    .filter(|name| absent(dir, name))
                    .map(|name| dir.join(name))
            })
            .collect();
        let missing_files: Vec<PathBuf> = writable_dirs
            .iter()
            .flat_map(|dir| {
                files_made(setup.protected.work_dir)
                    .filter(|name| absent(dir, name))
                    .map(|name| dir.join(name))
            })
            .collect();
        // Skipped with its refusal of protected names that are links: a
        // link in a read-only bind leads nowhere writable that the plan
        // does not already allow.
        let mut protected = Vec::new();
        // The work dir's protected paths before any is dropped as inside
        // another: the drafts carve-out must keep those inside it.
        let mut in_work_dir = Vec::new();
        for dir in &writable_dirs {
            let found = protected_found(setup, dir, &home, &hidden)?;
            if *dir == &work_dir {
                in_work_dir.clone_from(&found);
            }
            protected.extend(kept_protected(found)?);
        }
        for (dir, _) in grants.iter().filter(|(_, write)| *write) {
            protected.extend(granted_protected(setup, dir, &hidden)?);
        }
        // A pod's folders stay: removing them could drop the bind under an
        // agent's session that started meanwhile.
        if plan.kind == Kind::Agent {
            plan.temporary = missing
                .into_iter()
                .filter(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()))
                .collect();
        }
        plan.temporary.extend(
            missing_files.into_iter().filter(|path| {
                fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0)
            }),
        );
        // A worker's extension drafts: writable under the protected
        // `.ovra`, the protected names inside them read-only again. What
        // is made for them goes first, so `.ovra` empties after it.
        // No carve-out when anything protected other than `.ovra` holds
        // the drafts folder (a hooks path, a submodule there).
        let drafts = match profile.drafts && !read_only && !holds_drafts(&work_dir, &in_work_dir) {
            true => drafts_folder(&work_dir)?,
            false => None,
        };
        let drafts = drafts.map(|(drafts, made)| {
            if plan.kind == Kind::Agent {
                plan.temporary.splice(0..0, made.into_iter().rev());
            }
            drafts
        });
        let is = |path: &Path, folder: bool| {
            fs::symlink_metadata(path).is_ok_and(|m| if folder { m.is_dir() } else { m.is_file() })
        };
        for dir in &writable_dirs {
            let folders = FOLDERS_MADE
                .into_iter()
                .filter(|name| setup.protected.work_dir.contains(name))
                .map(|name| (dir.join(name), true));
            let files = files_made(setup.protected.work_dir).map(|name| (dir.join(name), false));
            plan.bound_made.extend(
                folders
                    .chain(files)
                    .filter(|(path, folder)| is(path, *folder)),
            );
        }
        if let Some(drafts) = &drafts {
            for folder in drafts.ancestors().take_while(|a| *a != work_dir) {
                if !plan.bound_made.iter().any(|(p, _)| p == folder) {
                    plan.bound_made.push((folder.to_path_buf(), true));
                }
            }
        }
        crate::made::add(&held, &plan.temporary)
            .map_err(|e| invalid(format!("cannot record {}: {e}", record.display())))?;
        drop(held);
        plan.record = Some(record);
        let in_drafts = match &drafts {
            Some(d) => protected_inside(setup, d, &hidden, &in_work_dir)?,
            None => Vec::new(),
        };
        plan.protect(protected);
        if let Some(drafts) = drafts {
            plan.mounts.push(Mount::Rw(drafts));
            plan.protect(in_drafts);
        }
        let before = plan.mounts.len();
        // Ovra's data folder inside a folder bound above (a project that
        // holds `.ovra-data`) is hidden again.
        for hidden in hidden {
            let covered = plan.mounts[before..]
                .iter()
                .any(|m| matches!(m, Mount::Tmpfs(t) if hidden.starts_with(t)));
            let shown = plan.under_writable(&hidden).is_some()
                || (read_only && hidden.starts_with(&work_dir))
                || plan
                    .mounts
                    .iter()
                    .any(|m| matches!(m, Mount::Ro(r) if hidden.starts_with(r)));
            if !work_dir.starts_with(&hidden) && shown && !covered {
                plan.mounts.push(Mount::Tmpfs(hidden));
            }
        }
        if let ProfileNetwork::Proxy {
            address, ca_bundle, ..
        } = &profile.network
        {
            plan.mounts.push(Mount::Ro(real(Path::new(address))?));
            if let Some(bundle) = ca_bundle {
                plan.mounts.push(Mount::Ro(real(bundle)?));
            }
        }
        Ok(plan)
    }

    /// Binds `path` read-only unless a folder bound before already shows
    /// it: binding it again would cover what was bound inside it since.
    fn ro(&mut self, path: PathBuf) {
        let shown = self.mounts.iter().any(|m| match m {
            Mount::Ro(p) | Mount::Rw(p) | Mount::Private { at: p, .. } => path.starts_with(p),
            Mount::Tmpfs(_) | Mount::Null(_) => false,
        });
        if !shown {
            self.mounts.push(Mount::Ro(path));
        }
    }

    fn rw(&mut self, path: PathBuf) {
        self.writable.push(path.clone());
        self.mounts.push(Mount::Rw(path));
    }

    /// `/tmp`, `/run` (keeping the resolver's file), the home folder and
    /// the hidden folders become empty.
    fn hide(&mut self, setup: &Setup, home: &Path) {
        self.mounts.push(Mount::Tmpfs("/tmp".into()));
        self.mounts.push(Mount::Tmpfs("/var/tmp".into()));
        self.mounts.push(Mount::Tmpfs("/run".into()));
        // Other ways to the same files: other disks, snapshots, the
        // system's own root on ostree.
        for other in OTHER_ROUTES {
            if Path::new(other).is_dir() && !home.starts_with(other) {
                self.mounts.push(Mount::Tmpfs(other.into()));
            }
        }
        if let Ok(resolv) = fs::canonicalize("/etc/resolv.conf")
            && resolv.starts_with("/run")
        {
            self.mounts.push(Mount::Ro(resolv));
        }
        self.mounts.push(Mount::Tmpfs(home.to_path_buf()));
        // Outer folders first; one inside a folder hidden already is hidden
        // with it (hiding it again would be covered by the outer one).
        let mut hidden: Vec<PathBuf> = setup.hidden.iter().filter_map(|h| real(h).ok()).collect();
        hidden.sort_by_key(|h| h.components().count());
        for hidden in hidden {
            let covered = self
                .mounts
                .iter()
                .any(|m| matches!(m, Mount::Tmpfs(t) if hidden.starts_with(t)));
            if hidden.is_dir() && !covered {
                self.mounts.push(Mount::Tmpfs(hidden));
            }
        }
    }

    /// What the agent, git and the toolchains need from the home folder.
    /// `caches`: the folder of the project's package caches ([`cache_key`]).
    /// `own`: the agent's own state, if it gets any.
    fn home_back(
        &mut self,
        setup: &Setup,
        (home, work_dir): (&Path, &Path),
        caches: &str,
        shown: &[PathBuf],
        own: Option<&AgentState>,
    ) {
        if self.kind == Kind::Agent
            && let Some(own) = own
        {
            self.agent_back(own.lists, home, work_dir, own.config_dir.as_deref());
        }
        if self.kind == Kind::Browser {
            // The system's programs only; an empty `PATH` would search
            // the working folder, which the browser writes.
            self.path = "/usr/bin:/bin".into();
            return;
        }
        self.home_read(setup, home, shown);
        self.cover_secrets(home);
        self.private_caches(setup, home, caches);
    }

    /// The agent's own state (`lists`): its settings read-only, what it
    /// writes during a session private or writable. With an account's own
    /// folder `own`, that folder and the state file in it instead of the
    /// default ones in the home folder, which stay hidden with every other
    /// account's.
    fn agent_back(
        &mut self,
        lists: &ProviderLists,
        home: &Path,
        work_dir: &Path,
        own: Option<&Path>,
    ) {
        let (config, state) = agent_state(lists, home, own);
        if own.is_none() {
            let _ = fs::create_dir_all(&config);
        }
        if let Ok(config) = real(&config)
            && config.starts_with(home)
        {
            if lists.layered {
                self.layer(lists, &config);
            } else {
                self.mounts.push(Mount::Ro(config.clone()));
            }
            // Empty and private, made if missing because the folder itself
            // stays read-only: the user's own sessions read them too (shell
            // snapshots are sourced before each command), so an agent must
            // not change theirs. A layer leaves them out instead.
            for dir in lists.private.iter().filter(|_| !lists.layered) {
                let dir = config.join(dir);
                if fs::create_dir_all(&dir).is_ok()
                    && let Ok(dir) = real(&dir)
                    && dir.starts_with(&config)
                {
                    self.writable.push(dir.clone());
                    self.mounts.push(Mount::Tmpfs(dir));
                }
            }
            // The transcripts of this folder's sessions, which a resume
            // reads; not those of the user's other projects.
            let transcripts = config.join(lists.projects).join(project_key(work_dir));
            if fs::create_dir_all(&transcripts).is_ok()
                && let Ok(transcripts) = real(&transcripts)
                && transcripts.starts_with(&config)
            {
                // Its memory loads into every later session there, the
                // user's own too: read-only, like a rules file.
                let memory = transcripts.join(lists.project_memory);
                self.rw(transcripts.clone());
                if fs::create_dir_all(&memory).is_ok()
                    && let Ok(memory) = real(&memory)
                    && memory.starts_with(&transcripts)
                {
                    self.mounts.push(Mount::Ro(memory));
                }
            }
            for name in lists.files {
                let file = config.join(name);
                if lists.files_made.contains(name) {
                    let _ = fs::OpenOptions::new().create(true).append(true).open(&file);
                }
                if let Ok(meta) = fs::symlink_metadata(&file)
                    && meta.is_file()
                {
                    self.rw(file);
                }
            }
        }
        if fs::symlink_metadata(&state).is_ok_and(|m| m.is_file()) {
            self.rw(state);
        }
    }

    /// `config` as a private, writable layer: its entries bound back
    /// read-only, but for `private` and [`SECRETS`] (left out) and `files`
    /// (bound writable after). Lock and temporary files an agent writes next to them stay
    /// in the layer. Links (which may lead out of the folder), sockets and
    /// pipes are left out.
    fn layer(&mut self, lists: &ProviderLists, config: &Path) {
        self.writable.push(config.to_path_buf());
        self.mounts.push(Mount::Tmpfs(config.to_path_buf()));
        let Ok(entries) = fs::read_dir(config) else {
            return;
        };
        let mut shown: Vec<PathBuf> = entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file() || t.is_dir()))
            .filter(|e| {
                let name = e.file_name();
                !lists
                    .private
                    .iter()
                    .chain(lists.files)
                    .chain(&SECRETS)
                    .any(|n| name == std::ffi::OsStr::new(n))
            })
            .map(|e| e.path())
            .collect();
        shown.sort();
        self.mounts.extend(shown.into_iter().map(Mount::Ro));
    }

    /// What git and the toolchains read from the home folder, and the
    /// toolchains on `PATH`.
    fn home_read(&mut self, setup: &Setup, home: &Path, shown: &[PathBuf]) {
        for read in HOME_READ {
            if let Ok(read) = real(&home.join(read))
                && read.starts_with(home)
            {
                self.ro(read);
            }
        }
        for toolchain in &setup.toolchains {
            if let Ok(toolchain) = real(toolchain)
                && toolchain.is_dir()
                && !home.starts_with(&toolchain)
            {
                self.ro(toolchain);
            }
        }
        self.path = self.path_entries(setup, home, shown);
    }

    /// `/dev/null` over [`SECRETS`] in the home folder's bound folders. Comes
    /// after them, so nothing covers it again.
    fn cover_secrets(&mut self, home: &Path) {
        let bound: Vec<PathBuf> = self
            .mounts
            .iter()
            .filter_map(|m| match m {
                Mount::Ro(p) if p.starts_with(home) && p.is_dir() => Some(p.clone()),
                _ => None,
            })
            .collect();
        for folder in bound {
            let below = SECRETS_BELOW.iter().flat_map(|p| expand(&folder, p));
            let named = SECRETS.iter().map(|s| folder.join(s));
            for secret in named.chain(below) {
                if fs::symlink_metadata(&secret).is_ok_and(|m| m.is_file())
                    && let Ok(secret) = real(&secret)
                {
                    self.mounts.push(Mount::Null(secret));
                }
            }
        }
    }

    /// The project's own copy of each package cache in [`CACHES`], bound
    /// where the user's is.
    fn private_caches(&mut self, setup: &Setup, home: &Path, key: &str) {
        let caches = setup.caches.join(key);
        for name in CACHES {
            let cache = home.join(name);
            // `~/.npm` only if it exists; `~/.cargo/registry` if `~/.cargo` does.
            let parent = cache.parent().filter(|p| *p != home && p.is_dir());
            let from = caches.join(project_key(Path::new(name)));
            if (cache.is_dir() || parent.is_some())
                && fs::create_dir_all(&cache).is_ok()
                && let Ok(cache) = real(&cache)
                && cache.starts_with(home)
                && fs::create_dir_all(&from).is_ok()
                && let Ok(from) = real(&from)
            {
                self.writable.push(cache.clone());
                self.mounts.push(Mount::Private { from, at: cache });
            }
        }
    }

    /// The sandbox's `PATH`: the login shell's entries first, then Ovra's
    /// own, without relative entries and without the home folder or its
    /// ancestors. Entries of Ovra's own under the home folder are bound
    /// read-only: a toolchain's `bin` with its toolchain, any other alone.
    /// Of the login shell's other entries under the home folder only a
    /// toolchain's `bin` is kept: its rc files may add any folder, and
    /// [`TOOLCHAINS`] are the ones known to hold no secrets. Entries inside
    /// the session's folders are shown anyway.
    fn path_entries(&mut self, setup: &Setup, home: &Path, shown: &[PathBuf]) -> OsString {
        let own: Vec<PathBuf> = std::env::split_paths(&setup.path).collect();
        let shell: Vec<PathBuf> = setup
            .login_path
            .as_ref()
            .map(|p| std::env::split_paths(p).collect())
            .unwrap_or_default();
        let mut kept: Vec<PathBuf> = Vec::new();
        for entry in shell.iter().chain(&own) {
            if !entry.is_absolute() || home.starts_with(entry) || kept.contains(entry) {
                continue;
            }
            let from_shell = !own.contains(entry);
            if entry.starts_with(home) {
                let real_entry = real(entry).ok();
                let toolchain = real_entry.as_deref().and_then(|e| toolchain_of(e, home));
                if from_shell && toolchain.is_none() {
                    continue;
                }
                if let Some(real_entry) = real_entry
                    && !shown.iter().any(|s| real_entry.starts_with(s))
                {
                    let bound = toolchain.unwrap_or(real_entry);
                    if bound.starts_with(home) && !home.starts_with(&bound) {
                        self.ro(bound);
                    }
                }
            }
            kept.push(entry.clone());
        }
        std::env::join_paths(kept).unwrap_or_default()
    }

    /// The writable mount `path` is under, if any.
    fn under_writable(&self, path: &Path) -> Option<PathBuf> {
        self.mounts
            .iter()
            .filter_map(|m| match m {
                Mount::Rw(root) | Mount::Private { at: root, .. } if path.starts_with(root) => {
                    Some(root.clone())
                }
                _ => None,
            })
            .max_by_key(|root| root.components().count())
    }

    /// Binds each protected path read-only. Its folders below the writable
    /// mount it is in are bound onto themselves first: a mount point cannot
    /// be renamed, so the agent cannot move a protected path away and put
    /// its own in its place.
    fn protect(&mut self, paths: Vec<PathBuf>) {
        let mut pinned: Vec<PathBuf> = Vec::new();
        let mut covered: Vec<PathBuf> = Vec::new();
        for path in paths {
            let Some(root) = self.under_writable(&path) else {
                continue;
            };
            if path == root || covered.contains(&path) {
                continue;
            }
            let mut folder = path.parent();
            while let Some(dir) = folder.filter(|d| *d != root && d.starts_with(&root)) {
                if !pinned.iter().any(|p| p == dir) {
                    pinned.push(dir.to_path_buf());
                }
                folder = dir.parent();
            }
            covered.push(path);
        }
        pinned.sort_by_key(|p| p.components().count());
        self.mounts.extend(pinned.into_iter().map(Mount::Rw));
        self.mounts.extend(covered.into_iter().map(Mount::Ro));
    }

    /// The `bwrap` line that runs `line` through the helper.
    pub(crate) fn line(
        &self,
        bwrap: &Path,
        helper: &Path,
        landlock: Landlock,
        line: CommandLine,
        outer_env: &[OsString],
    ) -> Result<CommandLine> {
        let program = real(&line.program)?;
        let helper = real(helper)?;
        let cwd = match &self.kind {
            Kind::Agent | Kind::Pod | Kind::Browser => real(&line.cwd)?,
            Kind::Server { project } => project.clone(),
            Kind::Ext { data } => data.clone(),
        };
        let mut args: Vec<OsString> = [
            "--unshare-user",
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-uts",
            "--unshare-cgroup-try",
            "--die-with-parent",
            "--new-session",
            "--cap-drop",
            "ALL",
        ]
        .iter()
        .map(os)
        .collect();
        if !matches!(self.network, ProfileNetwork::Open) {
            args.push(os("--unshare-net"));
        }
        for flag in ["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"] {
            args.push(os(flag));
        }
        let mut mounts = self.mounts.clone();
        // The helper and the program, wherever they are installed. A
        // program's own folder may hold the helper already (a build next
        // to it): binding the helper first would be lost under it.
        let program_root = self.program_root(&program);
        if helper == program_root || !helper.starts_with(&program_root) {
            mounts.push(Mount::Ro(helper.clone()));
        }
        mounts.push(Mount::Ro(program_root));
        nothing_lost(&mounts)?;
        for mount in &mounts {
            let (flag, from, to) = match mount {
                Mount::Ro(p) => ("--ro-bind", p.as_os_str(), p),
                Mount::Rw(p) => ("--bind", p.as_os_str(), p),
                Mount::Null(p) => ("--ro-bind", "/dev/null".as_ref(), p),
                Mount::Private { from, at } => ("--bind", from.as_os_str(), at),
                Mount::Tmpfs(p) => {
                    args.extend([os("--tmpfs"), os(p)]);
                    continue;
                }
            };
            args.extend([os(flag), os(from), os(to)]);
        }
        args.extend([
            os("--chdir"),
            os(&cwd),
            os("--"),
            os(&helper),
            os(HELPER_FLAG),
        ]);
        args.extend([os("--landlock"), os(landlock.as_arg())]);
        for path in &self.writable {
            args.extend([os("--rw"), os(path)]);
        }
        let blocked = matches!(self.network, ProfileNetwork::Blocked);
        if matches!(self.kind, Kind::Server { .. })
            || (matches!(self.kind, Kind::Ext { .. }) && blocked)
        {
            args.push(os("--no-unix-sockets"));
        }
        // A server's line points its caches and temporary files into its
        // cache folder: its variables come last, so they win.
        let (mut env, last) = match self.kind {
            Kind::Agent | Kind::Pod | Kind::Browser => (line.env, Vec::new()),
            Kind::Server { .. } | Kind::Ext { .. } => (Vec::new(), line.env),
        };
        if let ProfileNetwork::Proxy {
            address,
            ca_bundle,
            variables,
        } = &self.network
        {
            args.extend([os("--bridge"), os(real(Path::new(address))?)]);
            args.push(os(PROXY_PORT.to_string()));
            for port in &self.forward {
                args.extend([os("--forward"), os(port.to_string())]);
            }
            let proxy = os(format!("http://127.0.0.1:{PROXY_PORT}"));
            for name in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
                env.push((os(name), Some(proxy.clone())));
            }
            for name in ["NO_PROXY", "no_proxy", "ALL_PROXY", "all_proxy"] {
                env.push((os(name), None));
            }
            env.push((os("NODE_USE_ENV_PROXY"), Some(os("1"))));
            // The proxy adds secrets under its own CA: every TLS client
            // trusts the bundle that holds it, and no folder of roots that
            // would be read instead.
            if let Some(bundle) = ca_bundle {
                let bundle = os(real(bundle)?);
                for name in CA_BUNDLE_VARS {
                    env.push((os(name), Some(bundle.clone())));
                }
                env.push((os("SSL_CERT_DIR"), None));
            }
            // Keys' placeholders, so tools that need a token start; the
            // proxy adds the real one (`docs/specs/secrets-consent.md`).
            for (name, placeholder) in variables {
                env.push((os(name), Some(os(placeholder))));
            }
        }
        env.push((os("PATH"), Some(self.path.clone())));
        env.push((os("TMPDIR"), Some(os("/tmp"))));
        if let Some(AgentState {
            lists,
            config_dir: Some(dir),
        }) = &self.agent_state
        {
            env.push((os(lists.config_var), Some(os(dir))));
        }
        if let Some(work) = &self.work_env {
            env.push((os("OVRA_PORT"), Some(os(work.port.to_string()))));
            env.push((os("OVRA_WORKTREE_ROOT"), Some(os(&work.worktree_root))));
            env.push((os("OVRA_MAIN_ROOT"), Some(os(&work.main_root))));
        }
        env.extend(last);
        let names = self.env_kept();
        allowlist(outer_env, &names, &mut env);
        // The helper keeps only these: the plan removes the rest, and
        // whatever Ovra's environment gains later.
        let mut kept: Vec<OsString> = names.iter().map(os).collect();
        for (name, value) in &env {
            if value.is_some() && !kept.contains(name) {
                kept.push(name.clone());
            }
        }
        for name in kept.into_iter().filter(|name| !removed(&env, name)) {
            args.extend([os("--env"), name]);
        }
        args.push(os("--"));
        args.push(os(&program));
        args.extend(line.args);
        let Some(record) = &self.record else {
            return Ok(CommandLine {
                program: bwrap.to_path_buf(),
                args,
                env,
                cwd,
            });
        };
        // The helper outside the sandbox holds the work dir's record while
        // the session runs, and cleans up once it has ended, however it ends.
        // What the sandbox binds of what plans make goes with it: another
        // sandbox's cleaner can remove it before this one's holds the
        // record, so the helper makes it again once it does. A pod's
        // folders stay, as the plan's own do.
        let mut outer = vec![os(OUTER_FLAG), os(record)];
        for (path, folder) in &self.bound_made {
            let kind = match (folder, self.kind == Kind::Agent) {
                (false, _) => "--file",
                (true, true) => "--dir",
                (true, false) => "--kept-dir",
            };
            outer.extend([os(kind), os(path)]);
        }
        outer.extend([os("--"), os(bwrap)]);
        outer.extend(args);
        Ok(CommandLine {
            program: helper,
            args: outer,
            env,
            cwd,
        })
    }

    /// The variables this sandbox keeps from Ovra's environment: an
    /// agent's own among everyone's, the rest only everyone's.
    fn env_kept(&self) -> Vec<&'static str> {
        if matches!(self.kind, Kind::Ext { .. }) {
            return vec!["LANG"];
        }
        let own = self.agent_state.as_ref().map(|state| state.lists);
        ENV_PERSON
            .iter()
            .chain(own.into_iter().flat_map(|lists| lists.env))
            .chain(&ENV_TOOLS)
            .chain(own.map(|lists| &lists.fixture_var))
            .copied()
            .collect()
    }

    /// What to bind so that `program` runs: its folder when it is installed
    /// under the home folder in a folder of its own (`claude`'s package or
    /// versions folder), else the file alone.
    fn program_root(&self, program: &Path) -> PathBuf {
        let own_folder = program.parent().filter(|parent| {
            parent
                .strip_prefix(&self.home)
                .is_ok_and(|rest| rest.components().count() >= 3)
                && !parent.ends_with("bin")
                && !NEVER_BOUND
                    .iter()
                    .any(|n| parent.starts_with(self.home.join(n)))
        });
        own_folder.map_or_else(|| program.to_path_buf(), Path::to_path_buf)
    }
}

/// Checks the ports of a profile and returns those to forward, sorted.
/// A server pod (`expose`) needs a network namespace of its own, or its
/// servers would listen on the host; forwarding needs the netproxy, which
/// applies the loopback rule. No port may be the proxy's own inside the
/// sandbox, and none both exposed and forwarded: each is one listener
/// there. Apart from `claude`'s state and the environment ([`Kind::Pod`]),
/// a pod is an agent's sandbox: its own PID namespace and
/// `--die-with-parent` are on for every session, and
/// Landlock and seccomp already let it listen on TCP inside its network
/// namespace and make Unix sockets in its writable folders.
fn ports(profile: &SandboxProfile) -> Result<Vec<u16>> {
    let proxy = matches!(profile.network, ProfileNetwork::Proxy { .. });
    if !profile.expose.is_empty() && profile.kind != ProfileKind::Pod {
        return Err(invalid("only a server pod exposes ports"));
    }
    if !profile.expose.is_empty() && matches!(profile.network, ProfileNetwork::Open) {
        return Err(invalid(
            "a server pod needs a network of its own: the sandbox cannot run one with an open network",
        ));
    }
    if !profile.forward.is_empty() && !proxy {
        return Err(invalid(
            "forwarding ports to servers needs the session's netproxy",
        ));
    }
    for &port in profile.expose.iter().chain(&profile.forward) {
        if port == 0 || (proxy && port == PROXY_PORT) {
            return Err(invalid(format!(
                "port {port} cannot be used by a server: the sandbox needs it"
            )));
        }
    }
    if let Some(port) = profile.forward.iter().find(|p| profile.expose.contains(p)) {
        return Err(invalid(format!(
            "port {port} cannot be both exposed and forwarded"
        )));
    }
    let mut forward = profile.forward.clone();
    forward.sort_unstable();
    forward.dedup();
    Ok(forward)
}

/// Fails if a mount covers one made before it (binds its folder or one
/// above) and that one is not made again after: what it hid or protected
/// would be lost. Plans are built so this never happens; the check keeps
/// it that way.
fn nothing_lost(mounts: &[Mount]) -> Result<()> {
    let path = |m: &Mount| match m {
        Mount::Ro(p)
        | Mount::Rw(p)
        | Mount::Tmpfs(p)
        | Mount::Null(p)
        | Mount::Private { at: p, .. } => p.clone(),
    };
    for (i, earlier) in mounts.iter().enumerate() {
        let covered = mounts[i + 1..]
            .iter()
            .rposition(|later| path(earlier).starts_with(path(later)) && later != earlier);
        if let Some(j) = covered
            && !mounts[i + 1 + j + 1..].contains(earlier)
        {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                format!("the sandbox would lose {}", path(earlier).display()),
            ));
        }
    }
    Ok(())
}

/// The folder name `claude` keeps a project's transcripts under: its path
/// with every character but letters and digits replaced by `-`.
/// `profile`'s more work dirs as real paths. Each must be a folder apart
/// from `work_dir` and from the others, neither inside nor holding one:
/// otherwise one's protected paths could be bound writable by another.
fn more_work_dirs(work_dir: &Path, profile: &SandboxProfile) -> Result<Vec<PathBuf>> {
    if profile.more_work_dirs.is_empty() {
        return Ok(Vec::new());
    }
    if profile.kind != ProfileKind::Agent || profile.work_dir_read_only {
        return Err(invalid(
            "only an agent's writable sandbox takes more work dirs".to_owned(),
        ));
    }
    let mut dirs: Vec<PathBuf> = vec![work_dir.to_path_buf()];
    for dir in &profile.more_work_dirs {
        let dir = real(dir)?;
        if !dir.is_dir() {
            return Err(invalid(format!("{} is not a folder", dir.display())));
        }
        if let Some(other) = dirs
            .iter()
            .find(|d| d.starts_with(&dir) || dir.starts_with(d))
        {
            return Err(invalid(format!(
                "{} and {} overlap: each work dir must be a folder of its own",
                dir.display(),
                other.display()
            )));
        }
        dirs.push(dir);
    }
    dirs.remove(0);
    Ok(dirs)
}

fn project_key(work_dir: &Path) -> String {
    work_dir
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The folder name of a project's package caches in `Setup::caches`: a
/// hash of its id, so every work dir of the project (its main checkout and
/// its worktrees) shares one and no two projects do. A profile that names
/// no project gets one of its work dir's own.
fn cache_key(project: Option<&ProjectId>, work_dir: &Path) -> String {
    let (kind, name) = match project {
        Some(id) => ("project", id.0.as_bytes()),
        None => ("folder", work_dir.as_os_str().as_encoded_bytes()),
    };
    let digest = Sha256::new()
        .chain_update(kind)
        .chain_update([0])
        .chain_update(name)
        .finalize();
    let hex: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{hex}", &kind[..1])
}

/// The agent's configuration folder and state file: an account's own
/// folder keeps its state file inside (`CLAUDE_CONFIG_DIR`), the default
/// account uses both right in the home folder (`~/.claude` and
/// `~/.claude.json`).
fn agent_state(lists: &ProviderLists, home: &Path, own: Option<&Path>) -> (PathBuf, PathBuf) {
    match own {
        Some(dir) => (dir.to_path_buf(), dir.join(lists.state_file)),
        None => (home.join(lists.home_dir), home.join(lists.state_file)),
    }
}

/// The task's grants (`SandboxProfile::grants`) that exist, as real paths,
/// each with whether it is written: refused when one holds the home folder or Ovra's
/// data or is in it, holds or is in an agent's state or a key's place in
/// the home folder (as named or where a link there leads), or, written,
/// holds or is in what runs as the person or is in a git repository.
fn granted(setup: &Setup, home: &Path, profile: &SandboxProfile) -> Result<Vec<(PathBuf, bool)>> {
    use ovra_services::protected::{KEYS_IN_HOME, RUNS_AS_PERSON_IN_HOME};
    let data = real(&setup.data_dir).unwrap_or_else(|_| setup.data_dir.clone());
    let meets = |path: &Path, other: &Path| path.starts_with(other) || other.starts_with(path);
    // A dotfile manager links `~/.zshrc` into a folder of its own.
    let places = |list: &[&str]| -> Vec<PathBuf> {
        list.iter()
            .flat_map(|name| {
                let place = home.join(name);
                let target = real(&place).ok();
                std::iter::once(place).chain(target)
            })
            .collect()
    };
    let keys = places(&KEYS_IN_HOME);
    let runs = places(&RUNS_AS_PERSON_IN_HOME);
    // Where agents or the repository make links: a link there would
    // turn a grant the person read as "this folder" into another one.
    // Ovra's data holds other copies and the private cache layers.
    let made_here: Vec<PathBuf> = [&profile.work_dir, &setup.data_dir]
        .into_iter()
        .chain(&profile.more_work_dirs)
        .chain(&profile.write)
        .chain(
            profile
                .work_env
                .iter()
                .flat_map(|e| [&e.worktree_root, &e.main_root]),
        )
        .cloned()
        .chain(
            profile
                .grants
                .iter()
                .filter(|g| g.write)
                .map(|g| PathBuf::from(&g.path)),
        )
        .filter_map(|p| real(&p).ok())
        .collect();
    let mut out = Vec::new();
    for grant in &profile.grants {
        // A folder not made yet gives nothing: no command of the task
        // fails for it (an agreement may name one before it is there).
        let given = Path::new(&grant.path);
        if !given.exists() {
            continue;
        }
        let path = real(given)?;
        let refuse = |why: &str| {
            Err(invalid(format!(
                "the sandbox does not give a task {}: {why}",
                path.display()
            )))
        };
        // An agent writes its own transcripts in its state folder too.
        let made = |parent: &Path| {
            made_here.iter().any(|place| parent.starts_with(place))
                || holds_agent_state(parent, home)
        };
        if let Some(link) = link_made_in(given, made) {
            return Err(invalid(format!(
                "the sandbox does not give a task {}: {} is a link the task or its repository made; name the folder it leads to ({})",
                given.display(),
                link.display(),
                path.display()
            )));
        }
        if home.starts_with(&path) || meets(&path, &data) {
            return refuse("it holds the home folder or Ovra's data");
        }
        if holds_agent_state(&path, home) || keys.iter().any(|k| meets(&path, k)) {
            return refuse("it holds keys, passwords or an agent's login");
        }
        if grant.write {
            if runs.iter().any(|r| meets(&path, r)) {
                return refuse("what is there runs as the person");
            }
            if path.ancestors().any(|dir| dir.join(".git").exists()) {
                return refuse("it is in a git repository, whose hooks would run as the person");
            }
        }
        out.push((path, grant.write));
    }
    Ok(out)
}

/// The first link on the way to `given` (it or a folder above it) whose
/// folder (a real path) is one where `made` says agents make links.
fn link_made_in(given: &Path, made: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    given.ancestors().find_map(|step| {
        let link = fs::symlink_metadata(step).is_ok_and(|m| m.file_type().is_symlink());
        let parent = step.parent().and_then(|p| real(p).ok())?;
        (link && made(&parent)).then(|| step.to_path_buf())
    })
}

/// What stays read-only in a written grant `dir`: other projects' task
/// copies and protected names at any depth, and the protected names right
/// in it; refused when it holds a git repository, whose hooks would run as
/// the person.
fn granted_protected(setup: &Setup, dir: &Path, hidden: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut deep = vec![".git", ovra_services::protected::COPIES_DIR];
    for pattern in setup.protected.work_dir {
        match pattern.strip_prefix("**/") {
            Some(name) => deep.push(name),
            None => found.push(dir.join(pattern)),
        }
    }
    walk(dir, &deep, hidden, &mut found)?;
    if let Some(git) = found.iter().find(|p| p.ends_with(".git")) {
        return Err(invalid(format!(
            "the sandbox does not let a task write {}: it holds a git repository ({})",
            dir.display(),
            git.display()
        )));
    }
    kept_protected(found)
}

/// Whether `path` (resolved) is in or is one of the home folder's entries
/// whose name starts with one of [`AGENT_STATE_IN_HOME`]: a known agent's
/// state or an account's folder such as `.claude-work`, which every
/// account's sessions load from.
fn holds_agent_state(path: &Path, home: &Path) -> bool {
    path.strip_prefix(home)
        .ok()
        .and_then(|rest| rest.components().next())
        .is_some_and(|top| {
            let top = top.as_os_str().to_string_lossy();
            AGENT_STATE_IN_HOME.iter().any(|name| top.starts_with(name))
        })
}

/// The account's configuration folder, resolved, if the sandbox may give
/// it back: an existing folder right in the home folder whose name starts
/// with the agent's own folder's (`.claude`, not `.claude` itself), like
/// the ones Ovra suggests, and that holds none of Ovra's hidden folders.
/// Any other folder could hold the person's secrets or a project an agent
/// writes.
fn account_dir(
    lists: &ProviderLists,
    dir: &Path,
    home: &Path,
    work_dir: &Path,
    setup: &Setup,
) -> Result<PathBuf> {
    let refused = |why: &str| {
        Err(invalid(format!(
            "the sandbox does not use {} as a {} account's folder: {why}",
            dir.display(),
            lists.name,
        )))
    };
    let Ok(real_dir) = real(dir) else {
        return refused("it does not exist; sign in to that account once to create it");
    };
    if !real_dir.is_dir() {
        return refused("it is not a folder");
    }
    let named = real_dir
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(lists.home_dir) && n != lists.home_dir);
    if real_dir.parent() != Some(home) || !named {
        return refused(&format!(
            "it must be a folder right in the home folder whose name starts with {0}, such as ~/{0}-work",
            lists.home_dir
        ));
    }
    if real_dir.starts_with(work_dir) || work_dir.starts_with(&real_dir) {
        return refused("it overlaps the session's folder");
    }
    let hides = setup
        .hidden
        .iter()
        .filter_map(|h| real(h).ok())
        .any(|h| h.starts_with(&real_dir) || real_dir.starts_with(&h));
    if hides {
        return refused("it holds Ovra's own data");
    }
    Ok(real_dir)
}

/// The paths `pattern` names under `folder`, `*` standing for each folder
/// (not link) at that place.
fn expand(folder: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut found = vec![folder.to_path_buf()];
    for part in pattern.split('/') {
        found = if part == "*" {
            found
                .iter()
                .filter_map(|dir| fs::read_dir(dir).ok())
                .flat_map(|entries| entries.flatten())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .collect()
        } else {
            found.into_iter().map(|p| p.join(part)).collect()
        };
    }
    found
}

/// The toolchain folder whose `bin` the resolved `entry` is: its parent,
/// if `entry` is a `bin` folder below one of [`TOOLCHAINS`] in `home`
/// (`~/.nvm/versions/node/v22.1.0/bin`, `~/.volta/bin`, `~/.bun/bin`) or
/// the `shims` of pyenv or rbenv.
fn toolchain_of(entry: &Path, home: &Path) -> Option<PathBuf> {
    let parent = entry.parent()?;
    let top = parent.strip_prefix(home).ok()?.components().next()?;
    let bin = entry.ends_with("bin")
        // pyenv and rbenv put their shims on `PATH`, not a `bin`.
        || (entry.ends_with("shims") && [".pyenv", ".rbenv"].iter().any(|t| top.as_os_str() == *t));
    (bin && TOOLCHAINS.iter().any(|t| top.as_os_str() == *t)).then(|| parent.to_path_buf())
}

/// `path` with every link resolved; it must exist.
fn real(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path).map_err(|e| invalid(format!("{}: {e}", path.display())))
}

/// Every protected path that exists. In a git folder under `work_dir` (a
/// direct session's `.git`, a nested repository's) all of it: git reads
/// `config`, `commondir` and hooks from many places in it, and the agent
/// has nothing to commit. A worker's own git folder stays read-only with
/// the rest of the main repository's (`read`): with its index the agent
/// could add a submodule whose filters Ovra's git would run. Submodule
/// folders that are not checked out stay read-only, so the agent cannot
/// make a repository there that git steps into; so do config files inside
/// `work_dir` that git includes. A protected path that is a link is
/// refused: the link's name is what claude and git look up, and it could
/// be replaced; binding its target would not stop that.
fn protected_found(
    setup: &Setup,
    work_dir: &Path,
    home: &Path,
    hidden: &[PathBuf],
) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut deep = vec![".git"];
    for pattern in setup.protected.work_dir {
        match pattern.strip_prefix("**/") {
            Some(name) => deep.push(name),
            None => found.push(work_dir.join(pattern)),
        }
    }
    found.push(work_dir.join(".git"));
    walk(work_dir, &deep, hidden, &mut found)?;
    let mut made: Vec<(PathBuf, bool)> = FOLDERS_MADE
        .iter()
        .filter(|name| setup.protected.work_dir.contains(name))
        .map(|name| (work_dir.join(name), true))
        .collect();
    made.extend(files_made(setup.protected.work_dir).map(|name| (work_dir.join(name), false)));
    if let Some(hooks) = hooks_path(work_dir, home) {
        made.push((hooks, true));
    }
    made.extend(config_files(work_dir, home).into_iter().map(|f| (f, false)));
    made.extend(empty_submodules(work_dir).into_iter().map(|d| (d, true)));
    for (path, folder) in made {
        found.extend(made_inside(work_dir, &path, folder)?);
    }
    Ok(found)
}

/// Whether a protected path of the work dir (`found`, none dropped yet)
/// other than `.ovra` itself is the drafts folder or holds it.
fn holds_drafts(work_dir: &Path, found: &[PathBuf]) -> bool {
    let drafts = work_dir.join(ovra_services::protected::DRAFTS_IN_WORK_DIR);
    let ovra = work_dir.join(".ovra");
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    found
        .iter()
        .any(|p| *p != ovra && (drafts.starts_with(p) || real(&drafts).starts_with(real(p))))
}

/// The protected paths in `dir`, a writable folder inside a protected
/// one: the protected names at any depth (`**/` patterns and `.git`) and
/// those of the work dir's (`found`) in it.
fn protected_inside(
    setup: &Setup,
    dir: &Path,
    hidden: &[PathBuf],
    found: &[PathBuf],
) -> Result<Vec<PathBuf>> {
    let mut deep = vec![".git"];
    deep.extend(
        setup
            .protected
            .work_dir
            .iter()
            .filter_map(|p| p.strip_prefix("**/")),
    );
    let mut inside: Vec<PathBuf> = found
        .iter()
        .filter(|p| p.starts_with(dir) && *p != dir)
        .cloned()
        .collect();
    walk(dir, &deep, hidden, &mut inside)?;
    kept_protected(inside)
}

/// The drafts folder ([`ovra_services::protected::DRAFTS_IN_WORK_DIR`]) of
/// `work_dir`, made when missing; `None` when a folder on the way is a
/// link or not a folder, so nothing outside the copy becomes writable.
/// With the folders it made, outermost first.
fn drafts_folder(work_dir: &Path) -> Result<Option<(PathBuf, Vec<PathBuf>)>> {
    let mut at = work_dir.to_path_buf();
    let mut made = Vec::new();
    for part in ovra_services::protected::DRAFTS_IN_WORK_DIR.split('/') {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Ok(None),
            Err(_) => {
                fs::create_dir(&at)
                    .map_err(|e| invalid(format!("cannot make {}: {e}", at.display())))?;
                made.push(at.clone());
            }
        }
    }
    Ok(Some((at, made)))
}

/// Of `found`, those that exist, with no link among them, each folder
/// only once.
fn kept_protected(found: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    let mut protected = Vec::new();
    for path in found {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() {
            return Err(invalid(format!(
                "{} is a link: the sandbox cannot keep it read-only. Replace it with the file itself to run agents here",
                path.display()
            )));
        }
        protected.push(real(&path)?);
    }
    // Sorted, a folder comes before what is in it, which it covers anyway.
    protected.sort();
    let mut kept: Vec<PathBuf> = Vec::new();
    for path in protected {
        if !kept.iter().any(|k| path.starts_with(k)) {
            kept.push(path);
        }
    }
    Ok(kept)
}

/// What `git <args>` prints in `work_dir`, as the user's git sees it;
/// `None` outside a repository or without git.
fn git(work_dir: &Path, args: &[&str]) -> Option<String> {
    // Never anything from the repository's config that runs a program.
    let out = Command::new("git")
        .args(["-c", "core.fsmonitor=false", "--no-optional-locks"])
        .args(args)
        .current_dir(work_dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_CONFIG")
        .env_remove("GIT_CONFIG_GLOBAL")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8(out.stdout).ok()
}

/// Config files git reads for `work_dir` that lie inside it: those that
/// set something, and those an `include.path` or `includeIf.*.path` names
/// (an empty one could be filled).
fn config_files(work_dir: &Path, home: &Path) -> Vec<PathBuf> {
    let listed = git(
        work_dir,
        &[
            "config",
            "--list",
            "--show-origin",
            "--includes",
            "--name-only",
            "-z",
        ],
    )
    .unwrap_or_default();
    let mut files: Vec<PathBuf> = listed
        .split('\0')
        .filter_map(|field| field.strip_prefix("file:"))
        .map(|file| work_dir.join(file))
        .collect();
    let includes = git(
        work_dir,
        &[
            "config",
            "--show-origin",
            "--includes",
            "-z",
            "--get-regexp",
            r"^include(if\..*)?\.path$",
        ],
    )
    .unwrap_or_default();
    let fields: Vec<&str> = includes.split('\0').collect();
    for pair in fields.chunks(2) {
        let [origin, entry] = pair else { continue };
        let (Some(origin), Some((_, target))) =
            (origin.strip_prefix("file:"), entry.split_once('\n'))
        else {
            continue;
        };
        let target = match target.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => work_dir
                .join(origin)
                .parent()
                .map_or_else(PathBuf::new, |dir| dir.join(target)),
        };
        files.push(target);
    }
    files
        .into_iter()
        .filter(|file| lexically_inside(file, work_dir))
        .collect()
}

/// Removes every variable of Ovra's environment (`outer_env`, its names)
/// that is neither in `names` nor set by `env`, so bubblewrap's own processes,
/// whose environment the agent may read, hold none of them.
fn allowlist(outer_env: &[OsString], names: &[&str], env: &mut Vec<(OsString, Option<OsString>)>) {
    for name in outer_env {
        let kept = names.iter().any(|k| name == k);
        if !kept && !env.iter().any(|(n, _)| n == name) {
            env.push((name.clone(), None));
        }
    }
}

/// Whether the last word on `name` in `env` removes it.
fn removed(env: &[(OsString, Option<OsString>)], name: &OsString) -> bool {
    env.iter()
        .rev()
        .find(|(n, _)| n == name)
        .is_some_and(|(_, value)| value.is_none())
}

/// Whether `path`, with `..` resolved by name, is inside `dir`.
fn lexically_inside(path: &Path, dir: &Path) -> bool {
    let mut normal = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                normal.pop();
            }
            std::path::Component::CurDir => {}
            other => normal.push(other),
        }
    }
    normal.starts_with(dir) && normal != dir
}

/// Submodule folders (gitlinks in the index) that are not checked out,
/// looking inside every submodule that is: `git status` steps into those
/// whether or not they are active, which `ls-files --recurse-submodules`
/// does not follow. Only gitlinks are followed, from `work_dir` down, and
/// only through real folders inside it: a repository the agent made is
/// never asked, as its config could run code.
fn empty_submodules(work_dir: &Path) -> Vec<PathBuf> {
    let mut empty = Vec::new();
    let mut seen = std::collections::HashSet::from([work_dir.to_path_buf()]);
    let mut repos = vec![work_dir.to_path_buf()];
    while let Some(repo) = repos.pop() {
        let text = git(&repo, &["ls-files", "--stage", "-z"]).unwrap_or_default();
        for record in text.split('\0') {
            let Some((_, path)) = record
                .strip_prefix("160000 ")
                .and_then(|r| r.split_once('\t'))
            else {
                continue;
            };
            // Outside `work_dir` it is read-only already.
            let Some(parts) = parts_inside(work_dir, &repo.join(path)) else {
                continue;
            };
            let dir = parts.iter().fold(work_dir.to_path_buf(), |d, p| d.join(p));
            let real = parts.iter().scan(work_dir.to_path_buf(), |at, part| {
                at.push(part);
                Some(fs::symlink_metadata(&*at).is_ok_and(|m| m.is_dir()))
            });
            let checked_out = real.into_iter().all(|is_dir| is_dir)
                && fs::symlink_metadata(dir.join(".git")).is_ok();
            if !checked_out {
                empty.push(dir);
            } else if seen.insert(dir.clone()) {
                repos.push(dir);
            }
        }
    }
    empty
}

/// The parts of `path` below `work_dir`, with `.` and `..` resolved by
/// name; `None` when it is not below it. An absolute path that reaches
/// `work_dir` through a link (`/home` for `/var/home`) counts too.
fn parts_inside(work_dir: &Path, path: &Path) -> Option<Vec<std::ffi::OsString>> {
    use std::path::Component;
    let rest = match path.strip_prefix(work_dir) {
        Ok(rest) => rest.to_path_buf(),
        Err(_) => {
            let (ancestor, real) = path
                .ancestors()
                .find_map(|a| fs::canonicalize(a).ok().map(|r| (a, r)))?;
            real.join(path.strip_prefix(ancestor).ok()?)
                .strip_prefix(work_dir)
                .ok()?
                .to_path_buf()
        }
    };
    let mut parts = Vec::new();
    for part in rest.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_os_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            _ => return None,
        }
    }
    (!parts.is_empty()).then_some(parts)
}

/// The folder `core.hooksPath` names, if set and inside `work_dir`.
/// Elsewhere it is read-only already.
fn hooks_path(work_dir: &Path, home: &Path) -> Option<PathBuf> {
    let text = git(work_dir, &["config", "--get", "core.hooksPath"])?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(match text.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => work_dir.join(text),
    })
}

/// What git would read inside `work_dir` must exist before the session
/// starts, or the agent could make it. This makes `path` (a folder, or an
/// empty file) if it is missing, only through real folders inside
/// `work_dir`, and returns what to bind: `path`, or the first part of it
/// that is not a folder. `None` when `path` is not inside `work_dir`.
fn made_inside(work_dir: &Path, path: &Path, folder: bool) -> Result<Option<PathBuf>> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let Some(parts) = parts_inside(work_dir, path) else {
        return Ok(None);
    };
    let refuse = |at: &Path, error: std::io::Error| {
        invalid(format!(
            "cannot make {} for the sandbox to keep read-only: {error}",
            at.display()
        ))
    };
    let mut at = work_dir.to_path_buf();
    for (n, part) in parts.iter().enumerate() {
        at.push(part);
        let is_last = n + 1 == parts.len();
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() && !is_last => {}
            Ok(_) => return Ok(Some(at)),
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(refuse(&at, error));
            }
            Err(_) if is_last && !folder => {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(&at)
                    .map_err(|e| refuse(&at, e))?;
            }
            Err(_) => fs::create_dir(&at).map_err(|e| refuse(&at, e))?,
        }
    }
    Ok(Some(at))
}

/// Adds every entry under `dir` named one of `names`, without following
/// links or entering `.git` or the hidden folders. A folder too large to
/// look through refuses the session: what the walk did not see would stay
/// writable.
fn walk(dir: &Path, names: &[&str], hidden: &[PathBuf], found: &mut Vec<PathBuf>) -> Result<()> {
    // The task copies are read-only as a whole: nothing in them needs
    // finding, and their builds would pass the limit.
    let copies = dir.join(ovra_services::protected::COPIES_DIR);
    let mut stack = vec![dir.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > WALK_LIMIT {
                return Err(invalid(format!(
                    "{} holds more than {WALK_LIMIT} files: the sandbox cannot check them for protected paths",
                    dir.display()
                )));
            }
            let name = entry.file_name();
            if names.iter().any(|n| name == **n) {
                found.push(entry.path());
            }
            let path = entry.path();
            if name != ".git"
                && path != copies
                && entry.file_type().is_ok_and(|t| t.is_dir())
                && !hidden.contains(&path)
            {
                stack.push(path);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
