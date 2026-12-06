//! The agent sandbox on macOS (`docs/specs/sandbox-macos.md`, task 4.B):
//! Seatbelt, applied by `/usr/bin/sandbox-exec` with a profile written for
//! each session. Contract: `ovra_core::services::Sandbox`; `ovra-sandbox`
//! picks it.
//!
//! [`plan`] decides what a session may read and write from paths alone,
//! and [`sbpl`] writes that as a Seatbelt profile, so both are built and
//! tested on every Unix. The helper (the program [`Setup::helper`] names,
//! started with [`HELPER_FLAG`]) runs outside the sandbox: it starts the
//! netproxy bridge on a local port, puts that port in the profile, and
//! then becomes `sandbox-exec` with `exec`.
//!
//! It is off until the person turns it on in Settings
//! (`docs/specs/sandbox-switch.md`): [`SWITCH_FILE`] in Ovra's data folder
//! keeps their choice; `OVRA_MACOS_SANDBOX=try` turns it on for that run.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    AgentState, CommandLine, ProfileKind, ProfileNetwork, Result, Sandbox, SandboxProfile,
    SandboxStatus, ServerProfile,
};

#[cfg(unix)]
mod helper;
mod plan;
mod sbpl;

#[cfg(unix)]
pub use helper::helper_if_asked;

/// The first argument that makes a program the sandbox helper.
pub const HELPER_FLAG: &str = "--ovra-sandbox-helper";

/// Where Seatbelt's command-line front end is. Only this one: a
/// `sandbox-exec` found on the person's `PATH` could be anyone's.
#[cfg(unix)]
pub(crate) const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Set to `try` to use the sandbox whatever the switch says: for the
/// checklist and the attack tests on a Mac.
const TRY_VAR: &str = "OVRA_MACOS_SANDBOX";

/// The file in Ovra's data folder that says the person turned the sandbox
/// on. Agents never see the data folder. Each service has its own
/// [`Seatbelt`], and all of them read this one file.
const SWITCH_FILE: &str = "macos-sandbox";

/// Why sessions run unsandboxed while the switch is off: the default
/// (sessions run as they did before 4.B: Claude unsandboxed, ACP agents
/// refused).
const OFF: &str = "the macOS sandbox is turned off in Settings > Access";

/// What the sandbox needs to know about the machine, apart from the
/// session's profile.
#[derive(Debug, Clone)]
pub struct Setup {
    /// A program that runs [`helper_if_asked`] first thing: the daemon or
    /// the app itself.
    pub helper: PathBuf,
    /// The person's home folder: unreadable, except what the plan gives
    /// back.
    pub home: PathBuf,
    /// `PATH` as Ovra sees it.
    pub path: OsString,
    /// Toolchain homes that stay readable (`CARGO_HOME`, `RUSTUP_HOME`,
    /// `NVM_DIR`, or their defaults).
    pub toolchains: Vec<PathBuf>,
    /// Ovra's data folder: unreadable, except the session's own work dir
    /// and the folders below.
    pub data_dir: PathBuf,
    /// Where sessions keep their package caches, one folder per project.
    pub caches: PathBuf,
    /// Where sessions keep their temporary files, one folder per project.
    pub temp: PathBuf,
    /// More folders nobody in the sandbox reads: the temporary folder,
    /// which holds every session's netproxy socket.
    pub hidden: Vec<PathBuf>,
    /// The protected paths under `work_dir` every platform shares
    /// (`ovra-sandbox`); `**/name` is any depth.
    pub protected: &'static [&'static str],
}

impl Setup {
    /// The setup for this process: its own executable as the helper, the
    /// home folder and toolchains from the environment, and folders in
    /// `data_dir`.
    pub fn from_env(data_dir: &Path, protected: &'static [&'static str]) -> Option<Self> {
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
            path: std::env::var_os("PATH").unwrap_or_default(),
            toolchains: vec![
                var("CARGO_HOME", ".cargo"),
                var("RUSTUP_HOME", ".rustup"),
                var("NVM_DIR", ".nvm"),
            ],
            caches: data_dir.join("sandbox-caches"),
            temp: data_dir.join("sandbox-temp"),
            hidden: vec![std::env::temp_dir()],
            data_dir,
            home,
            protected,
        })
    }
}

/// What the macOS sandbox does not cover, as sessions report it
/// (`docs/specs/sandbox-macos.md`, "Known gaps"). Keep it in step with
/// that list.
const GAPS: [&str; 9] = [
    "apps an agent runs in a simulator (outside the sandbox, with your files and network)",
    "names of files that change anywhere (file events)",
    "other apps' preferences (read)",
    "whether a file exists, and its size, anywhere on the Mac",
    "the session's proxy and its token, for the person's other programs that read the agent's environment",
    "processes an agent leaves running after its session (they stay sandboxed)",
    "a dev build of Ovra inside a writable work dir",
    "git config values that name project files",
    "the session's own folders in the agent's settings (todos, logs, ...)",
];

/// The macOS sandbox: Seatbelt through `sandbox-exec`.
#[derive(Debug)]
pub struct Seatbelt {
    setup: Setup,
    /// [`TRY_VAR`] keeps it on, whatever the switch says.
    forced: bool,
    /// Whether this Mac can sandbox agents: `sandbox-exec` is there and a
    /// probe through it holds. Made the first time it is on, with the
    /// switch file's time then: a failure is tried again once the file is
    /// written anew (the person turned it off and on).
    probed: Mutex<Option<(Option<SystemTime>, SandboxStatus)>>,
}

impl Seatbelt {
    /// The sandbox for this Mac, on where the person turned it on or
    /// [`TRY_VAR`] asks for it. Nothing runs until it is on.
    pub fn detect(setup: Setup) -> Self {
        let tried = std::env::var_os(TRY_VAR).is_some_and(|v| v == "try");
        Self::detect_as(setup, tried)
    }

    /// [`Seatbelt::detect`], `tried` saying whether [`TRY_VAR`] asks for it.
    fn detect_as(setup: Setup, tried: bool) -> Self {
        Self {
            setup,
            forced: tried,
            probed: Mutex::default(),
        }
    }

    fn switch_file(&self) -> PathBuf {
        self.setup.data_dir.join(SWITCH_FILE)
    }

    /// Whether it is on: forced, or turned on by the person. Read each
    /// time, so a switch made through another instance counts at once.
    fn on(&self) -> bool {
        self.forced || self.switch_file().is_file()
    }

    /// Whether sessions run in it: off is unavailable, and so is a Mac
    /// whose probe fails.
    fn current(&self) -> SandboxStatus {
        self.current_as(false)
    }

    /// [`Seatbelt::current`], or with `browser` whether it holds the agent
    /// browser, which runs only in it and so whatever the switch says
    /// (`docs/specs/browser-in-sandbox.md`).
    fn current_as(&self, browser: bool) -> SandboxStatus {
        let file = std::fs::metadata(self.switch_file())
            .ok()
            .filter(|m| m.is_file());
        if !self.forced && !browser && file.is_none() {
            return SandboxStatus::Unavailable { reason: OFF.into() };
        }
        let written = file.and_then(|m| m.modified().ok());
        let mut probed = self.probed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, status)) = &*probed
            && (*at == written || matches!(status, SandboxStatus::Available { .. }))
        {
            return status.clone();
        }
        let status = match probe(&self.setup) {
            Ok(()) => SandboxStatus::Available {
                name: "Seatbelt".into(),
                gaps: GAPS.map(String::from).to_vec(),
            },
            Err(reason) => SandboxStatus::Unavailable { reason },
        };
        *probed = Some((written, status.clone()));
        status
    }

    /// The line may run only in the sandbox: off, it refuses, so that a
    /// caller that read "on" a moment before runs nothing unsandboxed.
    fn refuse_unless_on(&self, browser: bool) -> Result<()> {
        match self.current_as(browser) {
            SandboxStatus::Available { .. } => Ok(()),
            SandboxStatus::Unavailable { reason } => {
                Err(ProtocolError::new(ErrorCode::Unavailable, reason))
            }
        }
    }

    fn available(&self) -> bool {
        matches!(self.current(), SandboxStatus::Available { .. })
    }
}

impl Sandbox for Seatbelt {
    fn status(&self) -> SandboxStatus {
        self.current()
    }

    fn browser_status(&self) -> SandboxStatus {
        self.current_as(true)
    }

    fn wrap(&self, profile: &SandboxProfile, mut line: CommandLine) -> Result<CommandLine> {
        let browser = profile.kind == ProfileKind::Browser;
        self.refuse_unless_on(browser)?;
        let plan = if browser {
            line.args = plan::Plan::browser_args(line.args);
            plan::Plan::browser(&self.setup, profile, &line)?
        } else {
            plan::Plan::agent(&self.setup, profile, &line)?
        };
        let outer: Vec<OsString> = std::env::vars_os().map(|(name, _)| name).collect();
        plan.line(&self.setup, line, &outer)
    }

    fn wrap_server(&self, profile: &ServerProfile, line: CommandLine) -> Result<CommandLine> {
        self.refuse_unless_on(false)?;
        let plan = plan::Plan::server(&self.setup, profile, &line)?;
        let outer: Vec<OsString> = std::env::vars_os().map(|(name, _)| name).collect();
        plan.line(&self.setup, line, &outer)
    }

    /// The keychain is out of the sandbox's reach, so `claude` keeps its
    /// login in its configuration folder (`docs/specs/sandbox-macos.md`).
    fn login_in_file(&self) -> bool {
        self.available()
    }

    fn contains_shell_commands(&self) -> bool {
        true
    }

    /// Runs in [`SIGN_IN_DIR`], emptied first, in Ovra's data folder.
    fn wrap_sign_in(
        &self,
        state: AgentState,
        network: ProfileNetwork,
        mut line: CommandLine,
    ) -> Result<CommandLine> {
        if let SandboxStatus::Unavailable { reason } = &self.current() {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                format!("the macOS sandbox is off ({reason}), so claude signs in by itself"),
            ));
        }
        let work_dir = self.setup.data_dir.join(SIGN_IN_DIR);
        let _ = std::fs::remove_dir_all(&work_dir);
        std::fs::create_dir_all(&work_dir)
            .map_err(|e| invalid(format!("cannot make {}: {e}", work_dir.display())))?;
        line.cwd = work_dir.clone();
        let plan = plan::Plan::sign_in(&self.setup, state, network, &line, work_dir)?;
        let outer: Vec<OsString> = std::env::vars_os().map(|(name, _)| name).collect();
        plan.line(&self.setup, line, &outer)
    }

    fn switch(&self) -> Option<bool> {
        Some(self.on())
    }

    /// Keeps the person's choice in [`SWITCH_FILE`]: its being there is
    /// "on".
    fn set_on(&self, on: bool) -> Result<()> {
        let file = self.switch_file();
        let done = if on {
            std::fs::create_dir_all(&self.setup.data_dir)
                .and_then(|()| std::fs::write(&file, "on\n"))
        } else if self.forced {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                format!("{TRY_VAR}=try keeps the sandbox on for this run"),
            ));
        } else {
            std::fs::remove_file(&file).or_else(|e| match e.kind() {
                std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(e),
            })
        };
        done.map_err(|e| {
            ProtocolError::new(
                ErrorCode::Internal,
                format!("cannot change {}: {e}", file.display()),
            )
        })?;
        tracing::info!(on, "the person switched the macOS sandbox");
        Ok(())
    }
}

/// The empty folder an agent's sign-in runs in, in Ovra's data folder.
const SIGN_IN_DIR: &str = "sign-in";

/// Runs `sandbox-exec` once with the profile every session starts from:
/// `/usr/bin/true` must run, and writing a file outside what it allows
/// must fail.
#[cfg(target_os = "macos")]
fn probe(setup: &Setup) -> std::result::Result<(), String> {
    use std::process::{Command, Stdio};
    if !Path::new(SANDBOX_EXEC).is_file() {
        return Err(format!("{SANDBOX_EXEC} is missing"));
    }
    let profile = sbpl::probe();
    let run = |program: &str, args: &[&OsString]| {
        Command::new(SANDBOX_EXEC)
            .arg("-p")
            .arg(&profile)
            .arg(program)
            .args(args)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("{SANDBOX_EXEC} did not start: {e}"))
    };
    let ran = run("/usr/bin/true", &[])?;
    if !ran.status.success() {
        let said = String::from_utf8_lossy(&ran.stderr);
        return Err(format!(
            "{SANDBOX_EXEC} refused Ovra's profile: {}",
            said.trim()
        ));
    }
    let _ = std::fs::create_dir_all(&setup.data_dir);
    let target = setup
        .data_dir
        .join(format!("sandbox-probe-{}", std::process::id()));
    let target = OsString::from(&target);
    let wrote = run("/usr/bin/touch", &[&target])?;
    let made = Path::new(&target).exists();
    let _ = std::fs::remove_file(&target);
    if wrote.status.success() || made {
        return Err("Seatbelt did not stop a write outside the sandbox".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn probe(_setup: &Setup) -> std::result::Result<(), String> {
    Err("Seatbelt exists only on macOS".into())
}

fn invalid(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, what.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(data_dir: &Path) -> Setup {
        Setup {
            helper: "ovra".into(),
            home: "/home/p".into(),
            path: OsString::new(),
            toolchains: Vec::new(),
            data_dir: data_dir.into(),
            caches: "/data/caches".into(),
            temp: "/data/temp".into(),
            hidden: Vec::new(),
            protected: &[],
        }
    }

    #[test]
    fn off_until_the_person_turns_it_on_and_then_off_changes_nothing() {
        let data = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
        let sandbox = Seatbelt::detect_as(setup(data.path()), false);
        assert_eq!(sandbox.switch(), Some(false));
        assert_eq!(
            sandbox.status(),
            SandboxStatus::Unavailable { reason: OFF.into() }
        );
        assert!(!sandbox.login_in_file());
        let line = CommandLine {
            program: "claude".into(),
            args: vec!["-p".into()],
            env: Vec::new(),
            cwd: "/w".into(),
        };
        let profile = SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ProfileKind::Agent,
            agent_state: None,
            project: None,
            work_env: None,
            grants: Vec::new(),
            work_dir: "/w".into(),
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network: ProfileNetwork::Blocked,
        };
        // Off, nothing runs through it: not even unsandboxed.
        assert!(sandbox.wrap(&profile, line.clone()).is_err());
        // Never probed while off.
        assert!(sandbox.probed.lock().is_ok_and(|p| p.is_none()));
        // The agent browser runs only in it, so the switch does not hold
        // it back: only the probe can (outside macOS it fails, which is
        // all a test may run).
        #[cfg(not(target_os = "macos"))]
        {
            let browser = SandboxProfile {
                kind: ProfileKind::Browser,
                ..profile
            };
            let probed = sandbox.browser_status();
            assert_ne!(probed, SandboxStatus::Unavailable { reason: OFF.into() });
            let refused = sandbox.wrap(&browser, line).err().map(|e| e.message);
            assert!(refused.is_some_and(|m| m != OFF), "the probe refuses it");
        }
        #[cfg(target_os = "macos")]
        let _ = (profile, line);
        // Agents still do not run in it.
        assert_eq!(
            sandbox.status(),
            SandboxStatus::Unavailable { reason: OFF.into() }
        );
    }

    #[test]
    fn the_switch_is_one_file_every_instance_reads() {
        let data = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
        let one = Seatbelt::detect_as(setup(data.path()), false);
        let other = Seatbelt::detect_as(setup(data.path()), false);
        assert!(one.set_on(true).is_ok());
        assert_eq!(other.switch(), Some(true));
        // On, it is what the probe says: outside macOS, never available,
        // and the failure is kept until the switch is written again.
        #[cfg(not(target_os = "macos"))]
        {
            let failed = other.status();
            assert_ne!(failed, SandboxStatus::Unavailable { reason: OFF.into() });
            let kept = other.probed.lock().ok().and_then(|p| p.clone());
            assert!(kept.is_some_and(|(_, status)| status == failed));
        }
        assert!(other.set_on(false).is_ok());
        assert_eq!(one.switch(), Some(false));
        assert!(one.set_on(false).is_ok());
    }

    #[test]
    fn a_switch_it_cannot_keep_is_refused() {
        let data = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
        let taken = data.path().join("taken");
        std::fs::write(&taken, "").unwrap_or_else(|e| panic!("{e}"));
        // Ovra's data folder is a file: nothing can be written in it.
        let sandbox = Seatbelt::detect_as(setup(&taken), false);
        let refused = sandbox.set_on(true).err();
        assert_eq!(refused.map(|e| e.code), Some(ErrorCode::Internal));
        assert_eq!(sandbox.switch(), Some(false));
    }

    #[test]
    fn the_variable_keeps_it_on() {
        let data = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
        let tried = Seatbelt::detect_as(setup(data.path()), true);
        assert_eq!(tried.switch(), Some(true));
        assert!(tried.set_on(false).is_err());
        assert!(!data.path().join(SWITCH_FILE).exists());
    }
}
