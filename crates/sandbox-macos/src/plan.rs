//! What one session's sandbox may read and write on macOS, planned from
//! paths alone so it is tested on every Unix; [`crate::sbpl`] writes it as
//! a Seatbelt profile.
//!
//! Seatbelt checks every access against the profile, whether the path
//! exists or not, so unlike on Linux nothing has to be made or found
//! before a session: a protected path stays read-only at any depth, also
//! one the agent tries to create. Its rules are allow rules on top of
//! "deny everything"; what a folder does not allow is written as a
//! condition of the allow rule itself ([`Plan::hidden`], [`Plan::never`],
//! [`Plan::protected`]), so no rule depends on the order of another.

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use ovra_services::protected::AGENT_STATE_IN_HOME;
use ovra_services::protocol::projects::ProjectId;
use ovra_services::{
    AgentState, BROWSER_PROXY, CommandLine, ProfileKind, ProfileNetwork, ProviderLists, Result,
    SandboxProfile, ServerProfile,
};
use sha2::{Digest as _, Sha256};

use crate::{HELPER_FLAG, Setup, invalid};

/// The variables every sandbox keeps from Ovra's environment, besides an
/// agent's own ([`ProviderLists::env`]), as on Linux: every other one is
/// removed, so `GITHUB_TOKEN`, `GH_TOKEN`, `NPM_TOKEN`, `AWS_*` and
/// `SSH_AUTH_SOCK` stay out. Whole names only. `PATH`, `TMPDIR`, the proxy
/// and cache variables are set by the plan or the helper.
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

/// Package caches builds write: the variable that moves each one, and the
/// folder of the project's own copy. Without bind mounts the tools are
/// pointed at the copy, as on Windows; the person's own caches stay
/// unreadable to agents. `cargo` itself is still found on `PATH`.
const CACHES: [(&str, &str); 5] = [
    ("CARGO_HOME", "cargo"),
    // clang's and swiftc's compiled modules: not the person's own cache,
    // which their builds outside the sandbox trust.
    ("CLANG_MODULE_CACHE_PATH", "clang-modules"),
    ("npm_config_cache", "npm"),
    ("PIP_CACHE_DIR", "pip"),
    ("npm_config_store_dir", "pnpm"),
];

/// The person's own package caches, which a language server reads (never
/// writes) to resolve dependencies.
const USER_CACHES: [&str; 5] = [
    ".cargo/registry",
    ".cargo/git",
    ".npm",
    ".cache/pip",
    "Library/Caches/pip",
];

/// What the simulator writes in the home folder. Not Xcode's
/// `DerivedData` nor SwiftPM's folders: the person's own builds run what
/// is there, so a task writes there only when given them.
const XCODE_HOME: [&str; 1] = ["Library/Logs/CoreSimulator"];

/// Files that stay readable from the home folder. Not all of
/// `~/.config/git`: git's credential store keeps `credentials` there.
const HOME_READ: [&str; 4] = [
    ".gitconfig",
    ".config/git/config",
    ".config/git/ignore",
    ".config/git/attributes",
];

/// The start of the agent browser's fresh profile folder's name
/// (`ovra-browser`).
const BROWSER_DIR: &str = "ovra-browser-";

/// The apps the agent browser runs from on a Mac, by name, with the base
/// bundle id its processes rendezvous by
/// (`<id>.MachPortRendezvousServer.<pid>`).
const BROWSER_APPS: [(&str, &str); 3] = [
    ("Google Chrome", "com.google.Chrome"),
    ("Google Chrome for Testing", "com.google.chrome.for.testing"),
    ("Chromium", "org.chromium.Chromium"),
];

/// Login files an agent writes in its configuration folder when the
/// keychain is out of reach (`claude` on macOS): writable even before they
/// exist.
const LOGIN_FILES: [&str; 1] = [".credentials.json"];

/// The folders `claude` makes in its configuration folder as locks before
/// it saves its login there or refreshes its token, and removes after
/// (`proper-lockfile`).
const LOGIN_LOCKS: [&str; 2] = [".storage-write.lock", ".oauth_refresh.lock"];

/// Secrets inside readable folders of the home folder (a toolchain's).
const SECRETS: [&str; 3] = ["credentials", "credentials.toml", "credentials.json"];

/// Folders under the home folder whose `bin` on `PATH` brings the whole
/// folder (the toolchain's libraries live next to it). Any other `bin` is
/// readable alone: `~/.docker` or `~/.fly` keep tokens next to it.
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

/// Paths under the home folder nothing in the sandbox reads or writes,
/// whatever else gives them back.
const NEVER: [&str; 11] = [
    ".ssh",
    ".aws",
    ".gnupg",
    ".docker",
    ".kube",
    ".netrc",
    ".config/gh",
    "Library/Keychains",
    "Library/Cookies",
    "Library/Mail",
    "Library/Messages",
];

/// Routes to the person's files that are not their home folder: other
/// disks, the data volume under its own name, and shared temporary
/// folders (`/tmp` and `/var` are links into `/private`). Unreadable
/// unless the plan gives a folder in them back.
const SYSTEM_HIDDEN: [&str; 6] = [
    "/Volumes",
    // Any file by its volume and inode number.
    "/.vol",
    "/System/Volumes/Data",
    "/private/tmp",
    "/private/var/tmp",
    "/private/var/folders",
];

/// A path rule Seatbelt matches by pattern, without case: macOS volumes
/// usually ignore it, so `.GIT/hooks` is `.git/hooks` there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pattern {
    /// The path and everything in it.
    Under(PathBuf),
    /// Anything named `name` at any depth in `root`, and everything in it.
    Named { root: PathBuf, name: String },
}

/// The sandbox's network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Net {
    Blocked,
    /// Only the helper's bridge to the netproxy socket at this path.
    Bridge(PathBuf),
    Open,
}

/// The sandbox of one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    /// Folders readable even where [`Plan::hidden`] hides them.
    pub(crate) read: Vec<PathBuf>,
    /// Files readable even where hidden.
    pub(crate) read_files: Vec<PathBuf>,
    /// Folders writable (and readable), except [`Plan::protected`].
    pub(crate) write: Vec<PathBuf>,
    /// Files writable (and readable).
    pub(crate) write_files: Vec<PathBuf>,
    /// Writable files that `claude` saves as `<file>.tmp.<8 hex digits>`
    /// renamed over the file: that sibling is writable too.
    pub(crate) write_siblings: Vec<PathBuf>,
    /// Folders that may be made and removed, nothing inside them.
    pub(crate) write_dirs: Vec<PathBuf>,
    /// Folders unreadable unless given back above.
    pub(crate) hidden: Vec<PathBuf>,
    /// Never read nor written, whatever gives them back.
    pub(crate) never: Vec<Pattern>,
    /// Never written.
    pub(crate) protected: Vec<Pattern>,
    /// A worker's extension drafts folder: writable although a protected
    /// folder holds it, the protected names in it kept read-only.
    pub(crate) drafts: Option<PathBuf>,
    /// The folder Unix sockets may be made and reached in: the session's
    /// temporary folder.
    pub(crate) sockets: Option<PathBuf>,
    pub(crate) net: Net,
    /// An agent's sign-in (`docs/specs/sandbox-sign-in.md`): it may also
    /// listen on loopback for the browser's answer and open the browser.
    pub(crate) sign_in: bool,
    /// The agent browser (`docs/specs/browser-in-sandbox.md`), by the base
    /// bundle id of its app: the system services Chromium needs headless,
    /// and its processes' rendezvous by that id.
    pub(crate) browser: Option<String>,
    /// Xcode's tools and the simulator: the system services they need
    /// beyond the base rules (`crate::sbpl`).
    pub(crate) developer_tools: bool,
    /// Variables the plan sets or removes.
    pub(crate) set: Vec<(OsString, Option<OsString>)>,
    /// Variables kept from Ovra's environment.
    pub(crate) kept: Vec<&'static str>,
    /// Whether the line's own variables win over the plan's (a language
    /// server points its caches into its cache folder).
    line_env_last: bool,
    pub(crate) program: PathBuf,
    pub(crate) cwd: PathBuf,
}

impl Plan {
    /// A plan with only a work dir and `net`, for the profile's tests.
    #[cfg(test)]
    pub(crate) fn for_tests(net: Net) -> Self {
        let mut plan = Self::empty("/bin/x".into(), "/w".into());
        plan.write.push("/w".into());
        plan.hidden.push("/home".into());
        plan.net = net;
        plan
    }

    fn empty(program: PathBuf, cwd: PathBuf) -> Self {
        Self {
            read: Vec::new(),
            read_files: Vec::new(),
            write: Vec::new(),
            write_files: Vec::new(),
            write_siblings: Vec::new(),
            write_dirs: Vec::new(),
            hidden: Vec::new(),
            never: Vec::new(),
            protected: Vec::new(),
            sockets: None,
            net: Net::Blocked,
            drafts: None,
            sign_in: false,
            browser: None,
            developer_tools: false,
            set: Vec::new(),
            kept: Vec::new(),
            line_env_last: false,
            program,
            cwd,
        }
    }

    /// The sandbox of the agent browser (ADR 0009,
    /// `docs/specs/browser-in-sandbox.md`): its fresh profile folder the
    /// only one it writes and its home, the app it runs from readable,
    /// nothing of the person's, and the network only through the bridge,
    /// whose port its `--proxy-server` names by the port mark.
    pub(crate) fn browser(
        setup: &Setup,
        profile: &SandboxProfile,
        line: &CommandLine,
    ) -> Result<Self> {
        if profile.kind != ProfileKind::Browser {
            return Err(invalid("not the agent browser's profile"));
        }
        let gives_more = profile.work_dir_read_only
            || !profile.read.is_empty()
            || !profile.write.is_empty()
            || !profile.more_work_dirs.is_empty()
            || !profile.expose.is_empty()
            || !profile.forward.is_empty()
            || profile.agent_state.is_some();
        if gives_more {
            return Err(invalid(
                "the agent browser gets its own profile folder and nothing else",
            ));
        }
        let ProfileNetwork::Proxy { address, .. } = &profile.network else {
            return Err(invalid("the agent browser needs the session's netproxy"));
        };
        let home = real(&setup.home)?;
        let data = real(&setup.data_dir).unwrap_or_else(|_| setup.data_dir.clone());
        let work_dir = real(&profile.work_dir)?;
        if !work_dir.is_dir() {
            return Err(invalid(format!("{} is not a folder", work_dir.display())));
        }
        // A fresh folder of its own, as `ovra-browser` makes them: never one
        // that holds or is inside the home folder or Ovra's data.
        let fresh = work_dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(BROWSER_DIR) && name.len() > BROWSER_DIR.len());
        let overlaps = |dir: &Path| work_dir.starts_with(dir) || dir.starts_with(&work_dir);
        if !fresh || overlaps(&home) || overlaps(&data) {
            return Err(invalid(format!(
                "the agent browser's profile folder cannot be {}",
                work_dir.display()
            )));
        }
        let program = real(&line.program)?;
        // The outermost app around the program (an app in `~/Applications`
        // is in the hidden home folder), and the id its processes
        // rendezvous by.
        let app = program
            .ancestors()
            .filter(|dir| {
                dir.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("app"))
            })
            .last()
            .map(Path::to_path_buf);
        let bundle = app
            .as_deref()
            .and_then(|app| app.file_stem())
            .and_then(|name| name.to_str())
            .and_then(|name| BROWSER_APPS.iter().find(|(app, _)| *app == name))
            .map(|(_, id)| (*id).to_owned())
            .ok_or_else(|| {
                invalid(format!(
                    "the agent browser on a Mac is Google Chrome or Chromium, not {}",
                    program.display()
                ))
            })?;
        let mut plan = Self::empty(program.clone(), real(&line.cwd)?);
        plan.hide(setup, &home, &data);
        plan.write.push(work_dir.clone());
        plan.read.extend(app);
        let temp = work_dir.join("tmp");
        fs::create_dir_all(&temp)
            .map_err(|e| invalid(format!("cannot make {}: {e}", temp.display())))?;
        let temp = real(&temp)?;
        plan.temp_vars(&temp);
        // Chrome on a Mac ignores `TMPDIR` for its profile lock.
        plan.set
            .push(("MAC_CHROMIUM_TMPDIR".into(), Some(temp.clone().into())));
        plan.sockets = Some(temp);
        plan.set.push(("HOME".into(), Some(work_dir.into())));
        plan.kept = env_kept(None);
        plan.net = Net::Bridge(real(Path::new(address))?);
        plan.browser = Some(bundle);
        plan.finish();
        Ok(plan)
    }

    /// The browser's arguments with its proxy at the bridge's port, which
    /// the helper fills in.
    pub(crate) fn browser_args(args: Vec<OsString>) -> Vec<OsString> {
        let inside = format!("--proxy-server={BROWSER_PROXY}");
        args.into_iter()
            .map(|arg| {
                if arg == inside.as_str() {
                    crate::sbpl::browser_proxy_arg().into()
                } else {
                    arg
                }
            })
            .collect()
    }

    /// The sandbox of an agent's session.
    pub(crate) fn agent(
        setup: &Setup,
        profile: &SandboxProfile,
        line: &CommandLine,
    ) -> Result<Self> {
        Self::agent_with(setup, profile, line, true)
    }

    /// [`Plan::agent`], with Xcode's tools and the simulator or without.
    fn agent_with(
        setup: &Setup,
        profile: &SandboxProfile,
        line: &CommandLine,
        developer_tools: bool,
    ) -> Result<Self> {
        let home = real(&setup.home)?;
        let data = real(&setup.data_dir).unwrap_or_else(|_| setup.data_dir.clone());
        let work_dir = real(&profile.work_dir)?;
        if !work_dir.is_dir() {
            return Err(invalid(format!("{} is not a folder", work_dir.display())));
        }
        match profile.kind {
            ProfileKind::Agent => {}
            // A pod's servers would listen on the Mac's own loopback: macOS
            // has no network namespace to give it one of its own.
            ProfileKind::Pod => {
                return Err(invalid("the macOS sandbox cannot run server pods yet"));
            }
            ProfileKind::Browser => {
                return Err(invalid("not an agent's profile"));
            }
        }
        if !profile.expose.is_empty() {
            return Err(invalid("only a server pod exposes ports"));
        }
        if !profile.more_work_dirs.is_empty() {
            return Err(invalid(
                "the macOS sandbox cannot protect a task's other repositories yet",
            ));
        }
        for path in std::iter::once(&work_dir)
            .chain(&profile.read)
            .chain(&profile.write)
        {
            let path = real(path).unwrap_or_else(|_| path.clone());
            if home.starts_with(&path) || data.starts_with(&path) {
                return Err(invalid(format!(
                    "the sandbox does not let an agent into {}: it holds the home folder or Ovra's data",
                    path.display()
                )));
            }
        }
        for path in std::iter::once(&work_dir).chain(&profile.write) {
            let path = real(path).unwrap_or_else(|_| path.clone());
            if holds_agent_state(&path, &home) {
                return Err(invalid(format!(
                    "the sandbox does not let an agent write {}: it holds an agent's own settings",
                    path.display()
                )));
            }
        }
        let program = real(&line.program)?;
        let mut plan = Self::empty(program.clone(), real(&line.cwd)?);
        plan.hide(setup, &home, &data);
        if profile.work_dir_read_only {
            plan.read.push(work_dir.clone());
        } else {
            plan.write.push(work_dir.clone());
            plan.protect_work_dir(setup, &work_dir, &home);
            // No carve-out when anything protected other than `.ovra`
            // holds the drafts (a hooks path, a submodule, a protected
            // name's link to them).
            let ovra = work_dir.join(".ovra");
            let target = work_dir.join(ovra_services::protected::DRAFTS_IN_WORK_DIR);
            let held = plan.protected.iter().any(|p| {
                matches!(p, Pattern::Under(above) if *above != ovra && target.starts_with(above))
            });
            if profile.drafts && !held {
                plan.drafts = drafts_folder(&work_dir)?;
            }
        }
        for read in &profile.read {
            if let Ok(read) = real(read) {
                plan.read.push(read);
            }
        }
        for write in &profile.write {
            plan.write.push(real(write)?);
        }
        plan.grants(setup, &home, &data, profile)?;
        // An agent's sandbox: its own state, and its variables.
        let lists = profile.agent_state.as_ref().map(|state| state.lists);
        if let Some(state) = &profile.agent_state {
            let own = match &state.config_dir {
                Some(dir) => Some(account_dir(state.lists, dir, &home, &work_dir, setup)?),
                None => None,
            };
            plan.agent_state(state.lists, &home, &work_dir, own.as_deref());
            if let Some(own) = own {
                plan.set
                    .push((state.lists.config_var.into(), Some(own.into())));
            }
        }
        plan.kept = env_kept(lists);
        // No git credential helper: the keychain would hand out the
        // person's GitHub login (the profile also refuses to run
        // `git-credential-osxkeychain`).
        for (name, value) in [
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "credential.helper"),
            ("GIT_CONFIG_VALUE_0", ""),
        ] {
            plan.set.push((name.into(), Some(value.into())));
        }
        plan.home_tools(setup, &home, &program);
        if developer_tools {
            plan.developer_tools = true;
            plan.write
                .extend(XCODE_HOME.iter().map(|name| home.join(name)));
        }
        let caches = cache_key(profile.project.as_ref(), &work_dir);
        let temp = plan.private(setup, &caches, &cache_key(None, &work_dir))?;
        plan.sockets = Some(temp);
        match &profile.network {
            ProfileNetwork::Blocked => {}
            ProfileNetwork::Open => plan.net = Net::Open,
            ProfileNetwork::Proxy {
                address,
                ca_bundle,
                variables,
            } => {
                plan.net = Net::Bridge(real(Path::new(address))?);
                if let Some(bundle) = ca_bundle {
                    plan.trust(real(bundle)?);
                }
                // Keys' placeholders (`docs/specs/secrets-consent.md`).
                for (name, placeholder) in variables {
                    plan.set.push((name.into(), Some(placeholder.into())));
                }
            }
        }
        if let Some(work) = &profile.work_env {
            plan.set
                .push(("OVRA_PORT".into(), Some(work.port.to_string().into())));
            plan.set.push((
                "OVRA_WORKTREE_ROOT".into(),
                Some(work.worktree_root.clone().into()),
            ));
            plan.set
                .push(("OVRA_MAIN_ROOT".into(), Some(work.main_root.clone().into())));
        }
        plan.finish();
        Ok(plan)
    }

    /// The sandbox of an agent's own sign-in (`claude auth login`,
    /// `docs/specs/sandbox-sign-in.md`): the agent session's of `state` for
    /// the empty folder `work_dir`, without the package caches, plus a
    /// listener on loopback and opening the browser ([`Plan::sign_in`]).
    pub(crate) fn sign_in(
        setup: &Setup,
        state: AgentState,
        network: ProfileNetwork,
        line: &CommandLine,
        work_dir: PathBuf,
    ) -> Result<Self> {
        let profile = SandboxProfile {
            work_dir,
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            more_work_dirs: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network,
            kind: ProfileKind::Agent,
            agent_state: Some(state),
            project: None,
            work_env: None,
            grants: Vec::new(),
        };
        // Nor Xcode's tools.
        let mut plan = Self::agent_with(setup, &profile, line, false)?;
        plan.sign_in = true;
        // No package caches: signing in builds nothing.
        let caches = real(&setup.caches).unwrap_or_else(|_| setup.caches.clone());
        plan.write.retain(|dir| !dir.starts_with(&caches));
        plan.set
            .retain(|(name, _)| !CACHES.iter().any(|(var, _)| name == var));
        Ok(plan)
    }

    /// The sandbox of a language server (ADR 0007): the project read-only
    /// but its secrets (`ServerProfile::hide`) unreadable, its cache folder
    /// the only writable one, no agent's state, never a network or a Unix
    /// socket.
    pub(crate) fn server(
        setup: &Setup,
        profile: &ServerProfile,
        line: &CommandLine,
    ) -> Result<Self> {
        let home = real(&setup.home)?;
        let data = real(&setup.data_dir).unwrap_or_else(|_| setup.data_dir.clone());
        let project = real(&profile.project)?;
        let cache = real(&profile.cache_dir)?;
        if !cache.starts_with(data.join("lsp")) || cache == data.join("lsp") {
            return Err(invalid(format!(
                "a language server's cache folder must be in {}",
                data.join("lsp").display()
            )));
        }
        for path in std::iter::once(&project).chain(&profile.read) {
            let path = real(path).unwrap_or_else(|_| path.clone());
            if home.starts_with(&path) || data.starts_with(&path) {
                return Err(invalid(format!(
                    "the sandbox does not let a language server into {}: it holds the home folder or Ovra's data",
                    path.display()
                )));
            }
            if holds_agent_state(&path, &home) {
                return Err(invalid(format!(
                    "the sandbox does not let a language server read {}: it holds an agent's own settings",
                    path.display()
                )));
            }
        }
        let program = real(&line.program)?;
        let mut plan = Self::empty(program.clone(), project.clone());
        plan.hide(setup, &home, &data);
        plan.read.push(project);
        for read in &profile.read {
            if let Ok(read) = real(read) {
                plan.read.push(read);
            }
        }
        // The project's secrets, by name and where a link leads.
        for path in &profile.hide {
            plan.never.push(Pattern::Under(path.clone()));
            if let Ok(target) = real(path)
                && target != *path
            {
                plan.never.push(Pattern::Under(target));
            }
        }
        plan.write.push(cache.clone());
        for name in USER_CACHES {
            plan.read_tool(&home, &home.join(name));
        }
        plan.home_tools(setup, &home, &program);
        let temp = cache.join("tmp");
        fs::create_dir_all(&temp)
            .map_err(|e| invalid(format!("cannot make {}: {e}", temp.display())))?;
        plan.temp_vars(&real(&temp)?);
        plan.kept = env_kept(None);
        plan.line_env_last = true;
        if !matches!(profile.network, ProfileNetwork::Blocked) {
            return Err(invalid("a language server never gets a network"));
        }
        plan.finish();
        Ok(plan)
    }

    /// The task's grants (`SandboxProfile::grants`): refused when one holds
    /// the home folder or Ovra's data or is in it, or, written, holds or
    /// is in an agent's state; keys stay out by [`Plan::never`], and what
    /// runs as the person, every `.git`, other projects' task copies and
    /// the protected names in a written one stay read-only.
    fn grants(
        &mut self,
        setup: &Setup,
        home: &Path,
        data: &Path,
        profile: &SandboxProfile,
    ) -> Result<()> {
        if profile.grants.is_empty() {
            return Ok(());
        }
        // Hidden in the home folder otherwise; a grant may hold them, or
        // what a link there leads to (a dotfile manager's folder).
        let places = |list: &'static [&'static str]| {
            list.iter().flat_map(|name| {
                let place = home.join(name);
                let target = real(&place).ok();
                std::iter::once(place).chain(target)
            })
        };
        for place in places(&ovra_services::protected::KEYS_IN_HOME) {
            self.never.push(Pattern::Under(place));
        }
        for place in places(&ovra_services::protected::RUNS_AS_PERSON_IN_HOME) {
            self.protected.push(Pattern::Under(place));
        }
        for grant in &profile.grants {
            let path = real(Path::new(&grant.path))?;
            let refuse = |why: &str| {
                Err(invalid(format!(
                    "the sandbox does not give a task {}: {why}",
                    path.display()
                )))
            };
            let meets = |other: &Path| path.starts_with(other) || other.starts_with(&path);
            if home.starts_with(&path) || meets(data) {
                return refuse("it holds the home folder or Ovra's data");
            }
            if holds_agent_state(&path, home) {
                return refuse("it holds an agent's settings and login");
            }
            if !grant.write {
                self.read.push(path);
                continue;
            }
            if path.ancestors().any(|dir| dir.join(".git").exists()) || holds_repository(&path)? {
                return refuse(
                    "it is in or holds a git repository, whose hooks would run as the person",
                );
            }
            let names = setup
                .protected
                .iter()
                .map(|p| p.strip_prefix("**/").unwrap_or(p))
                .chain([".git", ovra_services::protected::COPIES_DIR]);
            for name in names {
                self.protected.push(Pattern::Named {
                    root: path.clone(),
                    name: name.into(),
                });
            }
            self.write.push(path);
        }
        Ok(())
    }

    /// The home folder, Ovra's data and the other routes to the person's
    /// files, and the secrets in the home folder.
    fn hide(&mut self, setup: &Setup, home: &Path, data: &Path) {
        self.hidden.push(home.to_path_buf());
        self.hidden.push(data.to_path_buf());
        for path in setup
            .hidden
            .iter()
            .map(PathBuf::as_path)
            .chain(SYSTEM_HIDDEN.iter().map(Path::new))
        {
            self.hidden
                .push(real(path).unwrap_or_else(|_| path.to_path_buf()));
        }
        for name in NEVER {
            self.never.push(Pattern::Under(home.join(name)));
        }
    }

    /// The protected paths of the session's folder: those `ovra-sandbox`
    /// lists, every `.git` at any depth (a direct session's whole git
    /// folder, a nested repository's, one the agent would make), and what
    /// git reads from the folder on its own: the `core.hooksPath` folder,
    /// config files it includes, submodule folders that are not checked
    /// out. A protected name right in the folder that is a link keeps its
    /// target read-only too, since Seatbelt checks the path a write
    /// reaches.
    fn protect_work_dir(&mut self, setup: &Setup, work_dir: &Path, home: &Path) {
        let mut top = vec![".git".to_owned()];
        self.protected.push(Pattern::Named {
            root: work_dir.to_path_buf(),
            name: ".git".into(),
        });
        for pattern in setup.protected {
            match pattern.strip_prefix("**/") {
                Some(name) => {
                    self.protected.push(Pattern::Named {
                        root: work_dir.to_path_buf(),
                        name: name.into(),
                    });
                    top.push(name.into());
                }
                None => {
                    self.protected.push(Pattern::Under(work_dir.join(pattern)));
                    top.push((*pattern).into());
                }
            }
        }
        let mut paths: Vec<PathBuf> = hooks_path(work_dir, home).into_iter().collect();
        paths.extend(config_files(work_dir, home));
        paths.extend(empty_submodules(work_dir));
        paths.retain(|path| lexically_inside(path, work_dir));
        let links: Vec<PathBuf> = top
            .iter()
            .map(|name| work_dir.join(name))
            .chain(paths.iter().cloned())
            .filter(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()))
            .filter_map(|path| real(&path).ok())
            .collect();
        self.protected
            .extend(paths.into_iter().chain(links).map(Pattern::Under));
    }

    /// What the agent (`lists`) reads and writes of its own: its
    /// configuration folder read-only (an account's own folder `own`
    /// instead of the default one), and in it what it writes during a
    /// session. Seatbelt cannot make a folder private to the session, so
    /// only `lists.in_place` is writable, as on Windows: the folders the
    /// person's own sessions run commands from later stay read-only.
    fn agent_state(
        &mut self,
        lists: &ProviderLists,
        home: &Path,
        work_dir: &Path,
        own: Option<&Path>,
    ) {
        let (config, state) = match own {
            Some(dir) => (dir.to_path_buf(), dir.join(lists.state_file)),
            None => (home.join(lists.home_dir), home.join(lists.state_file)),
        };
        if own.is_none() {
            let _ = fs::create_dir_all(&config);
        }
        let Ok(config) = real(&config) else { return };
        if !config.starts_with(home) || config == home {
            return;
        }
        self.read.push(config.clone());
        for dir in lists.in_place {
            let dir = config.join(dir);
            if fs::create_dir_all(&dir).is_ok()
                && let Ok(dir) = real(&dir)
                && dir.starts_with(&config)
            {
                self.write.push(dir);
            }
        }
        // The transcripts of this folder's sessions, which a resume reads;
        // their memory loads into every later session there, the person's
        // own too, so it stays read-only like a rules file.
        let transcripts = config.join(lists.projects).join(project_key(work_dir));
        if fs::create_dir_all(transcripts.join(lists.project_memory)).is_ok()
            && let Ok(transcripts) = real(&transcripts)
            && transcripts.starts_with(&config)
        {
            self.protected
                .push(Pattern::Under(transcripts.join(lists.project_memory)));
            self.write.push(transcripts);
        }
        for name in lists.files {
            let file = config.join(name);
            if lists.files_made.contains(name) {
                let _ = fs::OpenOptions::new().create(true).append(true).open(&file);
            }
            // `claude`'s login file also when missing: without the
            // keychain, it makes it when the person signs in. No other
            // missing file, so an agent cannot plant another provider's
            // login for the person's own runs of it.
            let login = LOGIN_FILES.contains(name);
            let writable = match fs::symlink_metadata(&file) {
                Ok(meta) => meta.is_file(),
                Err(e) => e.kind() == std::io::ErrorKind::NotFound && login,
            };
            if !writable {
                continue;
            }
            if login {
                self.write_siblings.push(file.clone());
                self.write_dirs
                    .extend(LOGIN_LOCKS.iter().map(|lock| config.join(lock)));
            }
            self.write_files.push(file);
        }
        if fs::symlink_metadata(&state).is_ok_and(|m| m.is_file()) {
            self.write_files.push(state);
        }
    }

    /// What git and the toolchains read from the home folder: git's
    /// settings, the toolchain homes, the folders of `PATH`, and the
    /// program's own folder when it is installed under the home folder.
    fn home_tools(&mut self, setup: &Setup, home: &Path, program: &Path) {
        for name in HOME_READ {
            if let Ok(file) = real(&home.join(name))
                && file.starts_with(home)
                && file.is_file()
            {
                self.read_files.push(file);
            }
        }
        for toolchain in &setup.toolchains {
            self.read_tool(home, toolchain);
        }
        let mut kept = Vec::new();
        for entry in std::env::split_paths(&setup.path) {
            if !entry.is_absolute() || home.starts_with(&entry) {
                continue;
            }
            if let Ok(real_entry) = real(&entry)
                && real_entry.starts_with(home)
            {
                let toolchain = real_entry.parent().filter(|parent| {
                    real_entry.ends_with("bin")
                        && parent
                            .strip_prefix(home)
                            .ok()
                            .and_then(|rest| rest.components().next())
                            .is_some_and(|top| TOOLCHAINS.iter().any(|t| top.as_os_str() == *t))
                });
                let shown = toolchain.map_or_else(|| real_entry.clone(), Path::to_path_buf);
                self.read_tool(home, &shown);
            }
            kept.push(entry);
        }
        let path = std::env::join_paths(kept).unwrap_or_default();
        self.set.push(("PATH".into(), Some(path)));
        // `claude`'s package or versions folder, not a `bin` of the home
        // folder that holds other tools.
        let own_folder = program.parent().filter(|parent| {
            parent
                .strip_prefix(home)
                .is_ok_and(|rest| rest.components().count() >= 3)
                && !parent.ends_with("bin")
                && !parent.starts_with(home.join(".config"))
        });
        match own_folder {
            Some(folder) => self.read_tool(home, folder),
            None if program.starts_with(home) => self.read_files.push(program.to_path_buf()),
            None => {}
        }
    }

    /// Makes a folder of the home folder's tools readable, without the
    /// secrets toolchains keep in them (`~/.cargo/credentials.toml`).
    /// Outside the home folder it is readable anyway.
    fn read_tool(&mut self, home: &Path, path: &Path) {
        let Ok(path) = real(path) else { return };
        if !path.starts_with(home) || path == home {
            return;
        }
        let never = NEVER.iter().any(|n| path.starts_with(home.join(n)));
        if never || holds_agent_state(&path, home) {
            return;
        }
        for name in SECRETS {
            self.never.push(Pattern::Named {
                root: path.clone(),
                name: name.into(),
            });
        }
        self.read.push(path);
    }

    /// The project's own package caches (`caches`) and the work dir's own
    /// temporary folder (`temp`), in Ovra's data folder; returns the
    /// temporary folder. The temporary folder is not shared with other
    /// work dirs of the project: Unix sockets there are reachable.
    fn private(&mut self, setup: &Setup, caches: &str, temp: &str) -> Result<PathBuf> {
        let made = |dir: PathBuf| -> Result<PathBuf> {
            fs::create_dir_all(&dir)
                .map_err(|e| invalid(format!("cannot make {}: {e}", dir.display())))?;
            real(&dir)
        };
        for (name, folder) in CACHES {
            let dir = made(setup.caches.join(caches).join(folder))?;
            self.set.push((name.into(), Some(dir.clone().into())));
            self.write.push(dir);
        }
        let temp = made(setup.temp.join(temp))?;
        self.temp_vars(&temp);
        self.write.push(temp.clone());
        Ok(temp)
    }

    /// `TMPDIR`, and the temporary folders of tools that do not follow it,
    /// all in `temp`: the per-user temporary folder and `/tmp` are hidden.
    /// `/usr/bin/git` and the other developer-tool shims keep xcrun's cache
    /// there (without it every call runs `xcodebuild`, about a second), and
    /// `claude` its `/tmp/claude-<uid>` (without it it does not start), and
    /// zsh writes here-documents to `/tmp/zsh*` unless `TMPPREFIX` says
    /// otherwise.
    fn temp_vars(&mut self, temp: &Path) {
        self.set.push(("TMPDIR".into(), Some(temp.into())));
        self.set
            .push(("xcrun_db".into(), Some(temp.join("xcrun_db").into())));
        self.set
            .push(("CLAUDE_CODE_TMPDIR".into(), Some(temp.into())));
        self.set
            .push(("TMPPREFIX".into(), Some(temp.join("zsh").into())));
    }

    /// Every TLS client trusts `bundle`, the netproxy's CA among the
    /// system's, and no folder of roots that would be read instead.
    fn trust(&mut self, bundle: PathBuf) {
        for name in CA_BUNDLE_VARS {
            self.set.push((name.into(), Some(bundle.clone().into())));
        }
        self.set.push(("SSL_CERT_DIR".into(), None));
        self.read_files.push(bundle);
    }

    fn finish(&mut self) {
        for list in [
            &mut self.read,
            &mut self.read_files,
            &mut self.write,
            &mut self.write_files,
            &mut self.write_siblings,
            &mut self.write_dirs,
            &mut self.hidden,
        ] {
            list.sort();
            list.dedup();
        }
    }

    /// The helper's command line: the profile and the variables to keep as
    /// arguments, then the line. `outer_env` holds the names in Ovra's
    /// environment now; every one the session does not keep is removed.
    pub(crate) fn line(
        &self,
        setup: &Setup,
        line: CommandLine,
        outer_env: &[OsString],
    ) -> Result<CommandLine> {
        let profile = crate::sbpl::profile(self)?;
        let mut args: Vec<OsString> = vec![HELPER_FLAG.into()];
        if let Net::Bridge(socket) = &self.net {
            args.extend(["--bridge".into(), socket.into()]);
        }
        let (mut env, last) = if self.line_env_last {
            (Vec::new(), line.env)
        } else {
            (line.env, Vec::new())
        };
        env.extend(self.set.iter().cloned());
        env.extend(last);
        for name in outer_env {
            let kept = self.kept.iter().any(|k| name == k);
            if !kept && !env.iter().any(|(n, _)| n == name) {
                env.push((name.clone(), None));
            }
        }
        // The helper passes on only these, whatever its own environment
        // gains later.
        let mut kept: Vec<OsString> = self.kept.iter().map(OsString::from).collect();
        for (name, value) in &env {
            if value.is_some() && !kept.contains(name) {
                kept.push(name.clone());
            }
        }
        for name in kept {
            let last = env.iter().rev().find(|(n, _)| *n == name);
            if last.is_none_or(|(_, value)| value.is_some()) {
                args.extend(["--env".into(), name]);
            }
        }
        args.extend(["--profile".into(), profile.into(), "--".into()]);
        args.push(self.program.clone().into());
        args.extend(line.args);
        Ok(CommandLine {
            program: setup.helper.clone(),
            args,
            env,
            cwd: self.cwd.clone(),
        })
    }
}

/// The variables a session of the agent `lists` describes keeps: its own
/// among everyone's; without an agent only everyone's.
fn env_kept(lists: Option<&'static ProviderLists>) -> Vec<&'static str> {
    ENV_PERSON
        .iter()
        .chain(lists.into_iter().flat_map(|l| l.env))
        .chain(&ENV_TOOLS)
        .chain(lists.map(|l| &l.fixture_var))
        .copied()
        .collect()
}

/// The most entries [`holds_repository`] looks at.
const GRANT_WALK_LIMIT: usize = 50_000;

/// Whether a `.git` is anywhere in `dir`; refused past
/// [`GRANT_WALK_LIMIT`] entries. Links are not followed.
fn holds_repository(dir: &Path) -> Result<bool> {
    let mut stack = vec![dir.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > GRANT_WALK_LIMIT {
                return Err(invalid(format!(
                    "{} holds more than {GRANT_WALK_LIMIT} files: the sandbox cannot check it for git repositories",
                    dir.display()
                )));
            }
            if entry.file_name().eq_ignore_ascii_case(".git") {
                return Ok(true);
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(entry.path());
            }
        }
    }
    Ok(false)
}

/// Whether `path` (resolved) is in or is one of the home folder's entries
/// whose name starts with one of [`AGENT_STATE_IN_HOME`], ignoring case: a
/// known agent's state or an account's folder such as `.claude-work`.
fn holds_agent_state(path: &Path, home: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(path)
        .strip_prefix(lower(home))
        .ok()
        .and_then(|rest| rest.components().next().map(|c| c.as_os_str().to_owned()))
        .is_some_and(|top| {
            let top = top.to_string_lossy();
            AGENT_STATE_IN_HOME.iter().any(|name| top.starts_with(name))
        })
}

/// The account's configuration folder, resolved, if the sandbox may give
/// it back: an existing folder right in the home folder whose name starts
/// with the agent's own folder's (`.claude`, not `.claude` itself), that
/// holds none of Ovra's data and does not overlap the work dir.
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
    let ovra = std::iter::once(&setup.data_dir)
        .chain(&setup.hidden)
        .filter_map(|h| real(h).ok())
        .any(|h| h.starts_with(&real_dir) || real_dir.starts_with(&h));
    if ovra {
        return refused("it holds Ovra's own data");
    }
    Ok(real_dir)
}

/// The name of `work_dir`'s folder among the agent's projects: every
/// character that is not a letter or digit becomes `-`, as `claude` does.
fn project_key(work_dir: &Path) -> String {
    work_dir
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The folder name of a project's caches and temporary folder: a hash of
/// its id, so every work dir of the project shares one and no two projects
/// do. A profile that names no project gets one of its work dir's own.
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

/// The extension drafts folder in a worker's own copy, made when missing
/// (the agent cannot make it under the read-only `.ovra`); none when a
/// part of it is a link or a file, whose writes Seatbelt would follow.
/// What it makes stays: empty folders in the copy, which git does not see.
fn drafts_folder(work_dir: &Path) -> Result<Option<PathBuf>> {
    let mut at = work_dir.to_path_buf();
    for part in ovra_services::protected::DRAFTS_IN_WORK_DIR.split('/') {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Ok(None),
            Err(_) => fs::create_dir(&at)
                .map_err(|e| invalid(format!("cannot make {}: {e}", at.display())))?,
        }
    }
    Ok(Some(at))
}

/// `path` with every link resolved; it must exist.
pub(crate) fn real(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path).map_err(|e| invalid(format!("{}: {e}", path.display())))
}

/// What `git <args>` prints in `work_dir`, as the person's git sees it;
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

/// Config files git reads for `work_dir`: those that set something, and
/// those an `include.path` or `includeIf.*.path` names (an empty one could
/// be filled). Only those inside `work_dir` matter; the rest is read-only.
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
}

/// The folder `core.hooksPath` names, if set.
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

/// Submodule folders (gitlinks in `work_dir`'s index) that are not checked
/// out: the agent must not turn one into a link to a repository it made,
/// which git would step into. Only the work dir's own index is asked; a
/// checked-out submodule's `.git` is protected anyway.
fn empty_submodules(work_dir: &Path) -> Vec<PathBuf> {
    let text = git(work_dir, &["ls-files", "--stage", "-z"]).unwrap_or_default();
    text.split('\0')
        .filter_map(|record| {
            record
                .strip_prefix("160000 ")
                .and_then(|r| r.split_once('\t'))
        })
        .map(|(_, path)| work_dir.join(path))
        .filter(|dir| fs::symlink_metadata(dir.join(".git")).is_err())
        .collect()
}

/// Whether `path`, with `..` resolved by name, is inside `dir`.
fn lexically_inside(path: &Path, dir: &Path) -> bool {
    let mut normal = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                normal.pop();
            }
            Component::CurDir => {}
            other => normal.push(other),
        }
    }
    normal.starts_with(dir) && normal != dir
}

// The plan's tests make symbolic links and read Unix paths.
#[cfg(all(test, unix))]
mod tests;
