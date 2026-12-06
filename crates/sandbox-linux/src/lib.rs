//! The agent sandbox on Linux (`docs/specs/security.md`, task 4.A).
//!
//! [`Bubblewrap::wrap`] turns a session's command line into a `bwrap` line:
//! a new user, PID, IPC and (unless the network is open) network
//! namespace, the system read-only, the home folder and `/run` hidden, and
//! only what [`plan`] lists bound back. Inside it, the helper (the program
//! [`Setup::helper`] names, started with [`HELPER_FLAG`]) applies Landlock
//! and a seccomp filter, bridges the netproxy socket to a local port (and
//! the profile's `forward` ports to it with `OVRA-LOCAL <port>`), and then
//! runs `claude`, or a server pod's supervisor. Contract: `ovra_core::services::Sandbox`;
//! `ovra-sandbox` picks it.
//!
//! [`Bubblewrap::wrap_server`](Sandbox::wrap_server) does the same for a
//! language server (ADR 0007) from the same parts, without the agent's
//! state: no `~/.claude`, always a new, empty network namespace, the
//! project read-only and its working folder, the server's cache folder
//! (in Ovra's data folder, bound back after hiding it) the only writable
//! folder besides private temporary ones, the user's package caches
//! read-only where they are, and a shorter environment allowlist without
//! the Claude and cloud-provider names.
//!
//! [`Bubblewrap::wrap_ext`](Sandbox::wrap_ext) holds an extension's
//! background run: its folder and its interpreter's install folders
//! read-only, its own data folder writable, no home folder and no project,
//! and the network only through its own netproxy.

#![cfg(target_os = "linux")]

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    AgentState, CommandLine, ExtProfile, ProviderLists, Result, Sandbox, SandboxProfile,
    SandboxStatus, ServerProfile,
};

mod helper;
mod made;
mod plan;
mod seccomp;

use helper::Landlock;
pub use helper::helper_if_asked;
pub use plan::Protected;

/// The first argument that makes a program the sandbox helper (see
/// [`helper_if_asked`]).
pub const HELPER_FLAG: &str = "--ovra-sandbox-helper";

/// The probe's own stand-in for an agent's state: a configuration folder
/// with one private folder, a transcripts folder with its read-only
/// memory and one rewritten file, so the probe tries the same layering
/// (a read-only bind with private and writable mounts on top) a session's
/// sandbox makes.
const PROBE_AGENT: ProviderLists = ProviderLists {
    name: "probe",
    home_dir: ".agent",
    state_file: ".agent.json",
    config_var: "OVRA_PROBE_CONFIG_DIR",
    private: &["cache"],
    in_place: &[],
    files: &["history"],
    layered: false,
    files_made: &["history"],
    projects: "projects",
    project_memory: "memory",
    env: &[],
    windows_env: &[],
    fixture_var: "OVRA_PROBE_FIXTURE",
};

/// Where bubblewrap may be. Only system folders: a `bwrap` found through
/// the user's `PATH` could be anyone's.
const BWRAP: [&str; 4] = [
    "/usr/bin/bwrap",
    "/bin/bwrap",
    "/usr/local/bin/bwrap",
    "/run/current-system/sw/bin/bwrap",
];

/// What the sandbox needs to know about the machine, apart from the
/// session's profile.
#[derive(Debug, Clone)]
pub struct Setup {
    /// A program that runs [`helper_if_asked`] first thing: the daemon or
    /// the app itself.
    pub helper: PathBuf,
    /// The user's home folder: hidden, except what [`plan`] binds back.
    pub home: PathBuf,
    /// `PATH` as Ovra sees it; the sandbox gets it without entries that
    /// would expose the home folder.
    pub path: OsString,
    /// The login shell's `PATH` (`ovra_core::child_path::login`), for an app
    /// started from a launcher, whose own `PATH` lacks what the shell's rc
    /// files add (nvm, volta, bun). Of its entries not in [`Self::path`],
    /// the sandbox keeps only those outside the home folder and the `bin`
    /// folders of known toolchains in it.
    pub login_path: Option<OsString>,
    /// Toolchain homes that stay readable (`CARGO_HOME`, `RUSTUP_HOME`,
    /// `NVM_DIR`, or their defaults).
    pub toolchains: Vec<PathBuf>,
    /// Folders hidden even outside the home folder: Ovra's data folder.
    pub hidden: Vec<PathBuf>,
    /// Ovra's data folder. A language server's cache folder must be inside
    /// its `lsp` folder.
    pub data_dir: PathBuf,
    /// Where sessions keep their package caches, one folder per project, so
    /// what an agent puts in a cache never reaches the user's own builds.
    pub caches: PathBuf,
    /// The protected paths every platform shares (`ovra-sandbox`).
    pub protected: Protected,
}

impl Setup {
    /// The setup for this process: its own executable as the helper, the
    /// home folder and toolchains from the environment, and `data_dir`
    /// hidden.
    pub fn from_env(data_dir: &Path, protected: Protected) -> Option<Self> {
        let home = std::env::home_dir().filter(|h| h.is_absolute() && h.parent().is_some())?;
        let var = |name: &str, default: &str| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(default))
        };
        let data_dir = std::path::absolute(data_dir).ok()?;
        Some(Self {
            helper: std::env::current_exe().ok()?,
            caches: data_dir.join("sandbox-caches"),
            path: std::env::var_os("PATH").unwrap_or_default(),
            login_path: ovra_core::child_path::login().map(std::ffi::OsStr::to_owned),
            toolchains: vec![
                var("CARGO_HOME", ".cargo"),
                var("RUSTUP_HOME", ".rustup"),
                var("NVM_DIR", ".nvm"),
            ],
            // The temporary folder holds the netproxy's sockets of every
            // session; `/tmp` is hidden anyway.
            hidden: vec![data_dir.clone(), std::env::temp_dir()],
            data_dir,
            home,
            protected,
        })
    }
}

/// What the sandbox does not cover: the known gaps on Linux in
/// `docs/specs/security.md`, left to the review backstop. Keep it in step
/// with that list.
const GAPS: [&str; 5] = [
    "git config values that name project files",
    "submodules added during a session",
    "other mounts of the home folder stay readable",
    "new agent instruction files in subfolders (CLAUDE.md, AGENTS.md, ...)",
    "other agents' missing top-level files (opencode.json, .aider.conf.yml)",
];

/// The Linux sandbox: bubblewrap, plus Landlock and seccomp in the helper.
#[derive(Debug)]
pub struct Bubblewrap {
    setup: Setup,
    bwrap: PathBuf,
    status: SandboxStatus,
    /// Whether the probe found Landlock enforced; then every session
    /// requires it.
    landlock: bool,
}

impl Bubblewrap {
    /// Finds bubblewrap and tries the whole sandbox once on a harmless
    /// command, so that [`Sandbox::status`] says what will really happen.
    pub fn detect(setup: Setup) -> Self {
        let Some(bwrap) = BWRAP.iter().map(PathBuf::from).find(|p| p.is_file()) else {
            return Self::unavailable(setup, "install bubblewrap (bwrap) to sandbox agents");
        };
        let mut sandbox = Self {
            setup,
            bwrap,
            status: SandboxStatus::Unavailable {
                reason: String::new(),
            },
            landlock: false,
        };
        match sandbox.probe() {
            Ok(landlock) => {
                sandbox.landlock = landlock;
                let name = if landlock {
                    "bubblewrap, Landlock, seccomp"
                } else {
                    "bubblewrap, seccomp"
                };
                sandbox.status = SandboxStatus::Available {
                    name: name.into(),
                    gaps: GAPS.map(String::from).to_vec(),
                };
            }
            Err(reason) => sandbox.status = SandboxStatus::Unavailable { reason },
        }
        sandbox
    }

    fn unavailable(setup: Setup, reason: &str) -> Self {
        Self {
            setup,
            bwrap: PathBuf::new(),
            status: SandboxStatus::Unavailable {
                reason: reason.into(),
            },
            landlock: false,
        }
    }

    /// Runs `true` in an empty sandbox with a home folder of its own, so
    /// the user's is not touched; the helper prints whether Landlock held.
    /// Returns that, or why the sandbox does not work here.
    fn probe(&self) -> std::result::Result<bool, String> {
        static PROBES: AtomicU64 = AtomicU64::new(0);
        let n = PROBES.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let empty = std::env::temp_dir().join(format!(
            "ovra-sandbox-probe-{}-{n}-{nanos}",
            std::process::id()
        ));
        // A new folder of its own: `create_dir` fails if someone made it first.
        let (home, work) = (empty.join("home"), empty.join("work"));
        std::fs::create_dir(&empty)
            .and_then(|()| std::fs::create_dir(&home))
            .and_then(|()| std::fs::create_dir(&work))
            .map_err(|e| format!("no temporary folder: {e}"))?;
        let setup = Setup {
            home,
            path: "/usr/bin:/bin".into(),
            login_path: None,
            toolchains: Vec::new(),
            hidden: Vec::new(),
            // The probe's record goes with its folder.
            data_dir: empty.join("data"),
            ..self.setup.clone()
        };
        let profile = SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ovra_core::services::ProfileKind::Agent,
            agent_state: Some(AgentState {
                lists: &PROBE_AGENT,
                config_dir: None,
            }),
            project: None,
            work_env: None,
            grants: Vec::new(),
            work_dir: work.clone(),
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network: ovra_core::services::ProfileNetwork::Blocked,
        };
        let line = CommandLine {
            program: "/bin/true".into(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: work,
        };
        let out = plan::Plan::new(&setup, &profile)
            .and_then(|plan| {
                plan.line(
                    &self.bwrap,
                    &setup.helper,
                    Landlock::Report,
                    line,
                    &outer_env(),
                )
            })
            .map_err(|e| e.message)
            .and_then(|line| {
                Command::new(&line.program)
                    .args(&line.args)
                    .current_dir(&line.cwd)
                    .stdin(Stdio::null())
                    .output()
                    .map_err(|e| format!("bubblewrap did not start: {e}"))
            });
        let _ = std::fs::remove_dir_all(&empty);
        let out = out?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let restricted =
                std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
                    .ok();
            return Err(not_working(err.trim(), restricted.as_deref()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).contains(helper::LANDLOCK_HELD))
    }
}

impl Sandbox for Bubblewrap {
    fn status(&self) -> SandboxStatus {
        self.status.clone()
    }

    fn wrap(&self, profile: &SandboxProfile, line: CommandLine) -> Result<CommandLine> {
        self.available()?;
        self.line(&plan::Plan::new(&self.setup, profile)?, line)
    }

    fn contains_shell_commands(&self) -> bool {
        true
    }

    fn wrap_server(&self, profile: &ServerProfile, line: CommandLine) -> Result<CommandLine> {
        self.available()?;
        self.line(&plan::Plan::server(&self.setup, profile)?, line)
    }

    fn wrap_ext(&self, profile: &ExtProfile, line: CommandLine) -> Result<CommandLine> {
        self.available()?;
        self.line(&plan::Plan::ext(&self.setup, profile)?, line)
    }

    fn wraps_ext(&self) -> bool {
        self.available().is_ok()
    }
}

impl Bubblewrap {
    fn available(&self) -> Result<()> {
        if matches!(self.status, SandboxStatus::Available { .. }) {
            return Ok(());
        }
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "the sandbox is not available",
        ))
    }

    fn line(&self, plan: &plan::Plan, line: CommandLine) -> Result<CommandLine> {
        let landlock = if self.landlock {
            Landlock::Require
        } else {
            Landlock::Try
        };
        plan.line(
            &self.bwrap,
            &self.setup.helper,
            landlock,
            line,
            &outer_env(),
        )
    }
}

fn invalid(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, what.to_string())
}

/// Why the probe failed, with the usual cause on Ubuntu 23.10 and later
/// named: AppArmor gives unprivileged user namespaces no rights, so
/// bubblewrap cannot set one up. `restricted` is the value of
/// `kernel.apparmor_restrict_unprivileged_userns`, if the kernel has it.
fn not_working(err: &str, restricted: Option<&str>) -> String {
    let mut reason = format!("bubblewrap does not work here: {err}");
    if restricted.is_some_and(|v| v.trim() == "1") {
        reason.push_str(
            ". AppArmor restricts user namespaces on this system \
             (kernel.apparmor_restrict_unprivileged_userns = 1); \
             an AppArmor profile that lets bubblewrap use them is needed",
        );
    }
    reason
}

/// The names in Ovra's environment now, when the session starts.
fn outer_env() -> Vec<OsString> {
    std::env::vars_os().map(|(name, _)| name).collect()
}

fn os(s: impl AsRef<OsStr>) -> OsString {
    s.as_ref().to_os_string()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use ovra_core::services::ProfileNetwork;

    use super::*;

    #[test]
    fn the_gaps_are_the_known_gaps_in_the_security_spec() {
        assert_eq!(
            GAPS,
            [
                "git config values that name project files",
                "submodules added during a session",
                "other mounts of the home folder stay readable",
                "new agent instruction files in subfolders (CLAUDE.md, AGENTS.md, ...)",
                "other agents' missing top-level files (opencode.json, .aider.conf.yml)",
            ]
        );
    }

    #[test]
    fn a_failed_probe_names_apparmor_when_it_restricts_user_namespaces() {
        let err = "bwrap: loopback: Failed RTM_NEWADDR: Operation not permitted";
        assert!(not_working(err, Some("1\n")).contains("AppArmor restricts user namespaces"));
        assert_eq!(
            not_working(err, Some("0\n")),
            format!("bubblewrap does not work here: {err}")
        );
        assert_eq!(
            not_working(err, None),
            format!("bubblewrap does not work here: {err}")
        );
    }

    #[test]
    fn an_unavailable_sandbox_wraps_no_server_either() {
        let setup = Setup {
            helper: "/nowhere/ovra".into(),
            home: "/nowhere/home".into(),
            path: "/usr/bin".into(),
            login_path: None,
            toolchains: Vec::new(),
            hidden: Vec::new(),
            data_dir: "/nowhere/data".into(),
            caches: "/nowhere/caches".into(),
            protected: Protected { work_dir: &[] },
        };
        let sandbox = Bubblewrap::unavailable(setup, "no bubblewrap");
        let line = CommandLine {
            program: "/bin/true".into(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: "/".into(),
        };
        let agent = SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ovra_core::services::ProfileKind::Agent,
            agent_state: None,
            project: None,
            work_env: None,
            grants: Vec::new(),
            work_dir: "/".into(),
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network: ProfileNetwork::Blocked,
        };
        let server = ServerProfile {
            project: "/".into(),
            cache_dir: "/".into(),
            read: Vec::new(),
            hide: Vec::new(),
            network: ProfileNetwork::Blocked,
        };
        let wrap = sandbox.wrap(&agent, line.clone()).unwrap_err();
        let wrap_server = sandbox.wrap_server(&server, line).unwrap_err();
        assert_eq!(wrap_server.code, ErrorCode::Unavailable);
        assert_eq!(wrap_server, wrap);
    }
}
