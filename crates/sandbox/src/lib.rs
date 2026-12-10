//! What every platform's sandbox shares (`docs/specs/security.md`): the
//! paths an agent never writes, and [`for_this_os`], the sandbox the daemon
//! and the app hand to the agent runtime. The platform crates
//! (`sandbox-linux`, `sandbox-windows`, `sandbox-macos`) implement the wrapping itself.
//! Contract: `ovra_services::Sandbox`; fake:
//! `ovra_services::fakes::FakeSandbox`.

use std::path::Path;
use std::sync::Arc;

use ovra_services::{
    AgentState, CommandLine, ExtProfile, ProfileKind, ProfileNetwork, Result, Sandbox,
    SandboxProfile, SandboxStatus, ServerProfile,
};

#[cfg(unix)]
mod login_path;

#[cfg(unix)]
pub use login_path::use_login_path;

/// On Windows an app gets the user's `PATH` however it starts.
#[cfg(not(unix))]
pub fn use_login_path() {}

/// Paths under a session's `work_dir` that stay read-only. The list lives in
/// the core, which the review marks changes to them with.
pub use ovra_services::protected::PROTECTED_IN_WORK_DIR;

/// Paths under the repository's git folder that stay read-only. The folder
/// `core.hooksPath` names is protected too; the platform reads it.
/// `config.worktree` is read when `extensions.worktreeConfig` is on.
pub const PROTECTED_IN_GIT_DIR: [&str; 7] = [
    "hooks",
    "config",
    "config.worktree",
    "modules/*/hooks",
    "modules/*/config",
    "refs/ovra",
    "logs/refs/ovra",
];

/// For a worker: files in its `<git dir>/worktrees/<name>` that stay
/// read-only, because Ovra later runs git there unsandboxed. Its
/// worktree's `.git` file is protected as well.
pub const PROTECTED_IN_WORKTREE_GIT_DIR: [&str; 3] = ["commondir", "gitdir", "config.worktree"];

/// The sandbox for this OS, hiding Ovra's `data_dir` from agents. Where no
/// platform crate exists, sessions run unsandboxed, as they did before
/// phase 4, and say so; so they do on macOS until its sandbox has been
/// tested on a Mac (`docs/specs/sandbox-macos.md`). On Linux and macOS the
/// sandbox tries itself once here and reports why if it cannot work.
pub fn for_this_os(data_dir: &Path) -> Arc<dyn Sandbox> {
    #[cfg(target_os = "linux")]
    {
        let protected = ovra_sandbox_linux::Protected {
            work_dir: &PROTECTED_IN_WORK_DIR,
        };
        match ovra_sandbox_linux::Setup::from_env(data_dir, protected) {
            Some(setup) => Arc::new(ovra_sandbox_linux::Bubblewrap::detect(setup)),
            None => Arc::new(Unsandboxed),
        }
    }
    #[cfg(windows)]
    {
        match ovra_sandbox_windows::Setup::from_env(data_dir, &PROTECTED_IN_WORK_DIR) {
            Some(setup) => Arc::new(ovra_sandbox_windows::Restricted::detect(setup)),
            None => Arc::new(Unsandboxed),
        }
    }
    #[cfg(target_os = "macos")]
    {
        match ovra_sandbox_macos::Setup::from_env(data_dir, &PROTECTED_IN_WORK_DIR) {
            Some(setup) => Arc::new(ovra_sandbox_macos::Seatbelt::detect(setup)),
            None => Arc::new(Unsandboxed),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = data_dir;
        Arc::new(Unsandboxed)
    }
}

/// Call first in `main`: if this process was started as the sandbox's
/// helper inside a sandbox, does that job and never returns.
pub fn helper_if_asked() {
    #[cfg(target_os = "linux")]
    ovra_sandbox_linux::helper_if_asked();
    #[cfg(target_os = "macos")]
    ovra_sandbox_macos::helper_if_asked();
    #[cfg(windows)]
    ovra_sandbox_windows::helper_if_asked();
}

/// A sandbox that never lets anything run without one: where `inner` is
/// unavailable, it says it is there so that agents, language servers, dev
/// servers and the browser try to wrap, and every wrap fails with
/// `inner`'s reason. They never fall back to running unsandboxed. Used by
/// `ovra-daemon --stdio` on a remote machine (ADR 0016), where nobody
/// watches the machine's own screen.
#[derive(Debug)]
pub struct Required(Arc<dyn Sandbox>);

impl Required {
    pub fn new(inner: Arc<dyn Sandbox>) -> Self {
        Self(inner)
    }

    fn refused(reason: &str) -> ovra_services::protocol::ProtocolError {
        ovra_services::protocol::ProtocolError::new(
            ovra_services::protocol::ErrorCode::Unavailable,
            format!(
                "this machine has no working sandbox ({reason}), so nothing runs for agents here"
            ),
        )
    }
}

impl Sandbox for Required {
    fn status(&self) -> SandboxStatus {
        match self.0.status() {
            // Still "available", so that callers wrap and fail, but the
            // status says why nothing will run.
            SandboxStatus::Unavailable { reason } => SandboxStatus::Available {
                name: format!("none: {reason}"),
                gaps: vec![format!("nothing runs for agents here: {reason}")],
            },
            available => available,
        }
    }

    fn wrap(&self, profile: &SandboxProfile, line: CommandLine) -> Result<CommandLine> {
        match self.0.status() {
            SandboxStatus::Unavailable { reason } => Err(Self::refused(&reason)),
            SandboxStatus::Available { .. } => self.0.wrap(profile, line),
        }
    }

    fn wrap_server(&self, profile: &ServerProfile, line: CommandLine) -> Result<CommandLine> {
        match self.0.status() {
            SandboxStatus::Unavailable { reason } => Err(Self::refused(&reason)),
            SandboxStatus::Available { .. } => self.0.wrap_server(profile, line),
        }
    }

    fn wrap_ext(&self, profile: &ExtProfile, line: CommandLine) -> Result<CommandLine> {
        match self.0.status() {
            SandboxStatus::Unavailable { reason } => Err(Self::refused(&reason)),
            SandboxStatus::Available { .. } => self.0.wrap_ext(profile, line),
        }
    }

    fn wraps_ext(&self) -> bool {
        self.0.wraps_ext()
    }

    fn login_in_file(&self) -> bool {
        self.0.login_in_file()
    }

    fn contains_shell_commands(&self) -> bool {
        self.0.contains_shell_commands()
    }

    /// Never: the sign-in opens a browser on this machine's own screen,
    /// which nobody watches.
    fn wrap_sign_in(
        &self,
        _state: AgentState,
        _network: ProfileNetwork,
        _line: CommandLine,
    ) -> Result<CommandLine> {
        Err(ovra_services::protocol::ProtocolError::new(
            ovra_services::protocol::ErrorCode::Unavailable,
            "signing in for the sandbox opens a browser, so it works only on the computer in front of you",
        ))
    }
}

/// No sandbox: [`SandboxStatus::Unavailable`], and the line runs as it is.
#[derive(Debug)]
pub struct Unsandboxed;

impl Sandbox for Unsandboxed {
    fn status(&self) -> SandboxStatus {
        SandboxStatus::Unavailable {
            reason: "Ovra has no sandbox for this system yet".into(),
        }
    }

    /// Runs the line as it is, except the agent browser's: it never runs
    /// outside a sandbox (ADR 0009).
    fn wrap(&self, profile: &SandboxProfile, line: CommandLine) -> Result<CommandLine> {
        if profile.kind == ProfileKind::Browser {
            return Err(ovra_services::protocol::ProtocolError::new(
                ovra_services::protocol::ErrorCode::Unavailable,
                "the agent browser runs only in a sandbox, and this system has none",
            ));
        }
        Ok(line)
    }

    /// Runs the line as it is, except one that must not read the
    /// project's secrets: only a sandbox can hide them.
    fn wrap_server(&self, profile: &ServerProfile, line: CommandLine) -> Result<CommandLine> {
        if !profile.hide.is_empty() {
            return Err(ovra_services::protocol::ProtocolError::new(
                ovra_services::protocol::ErrorCode::Unavailable,
                "only a sandbox can hide the project's secret files, and this system has none",
            ));
        }
        Ok(line)
    }
}

#[cfg(test)]
mod tests {
    use ovra_services::ProfileNetwork;

    use super::*;

    #[test]
    fn unsandboxed_says_so_and_runs_the_line_as_it_is() {
        let sandbox = Unsandboxed;
        assert!(matches!(
            sandbox.status(),
            SandboxStatus::Unavailable { .. }
        ));
        let line = CommandLine {
            program: "claude".into(),
            args: vec!["-p".into()],
            env: vec![("CLAUDECODE".into(), None)],
            cwd: "/w".into(),
        };
        let profile = SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ovra_services::ProfileKind::Agent,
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
            network: ProfileNetwork::Open,
        };
        let wrapped = sandbox.wrap(&profile, line.clone());
        assert_eq!(wrapped.ok(), Some(line.clone()));
        let server = ServerProfile {
            project: "/w".into(),
            cache_dir: "/c".into(),
            read: Vec::new(),
            hide: Vec::new(),
            network: ProfileNetwork::Blocked,
        };
        assert_eq!(
            sandbox.wrap_server(&server, line.clone()).ok(),
            Some(line.clone())
        );
        // Never one that must not read the project's secrets.
        let hiding = ServerProfile {
            hide: vec!["/w/.env".into()],
            ..server
        };
        assert!(sandbox.wrap_server(&hiding, line.clone()).is_err());
        // Never the agent browser.
        let browser = SandboxProfile {
            kind: ovra_services::ProfileKind::Browser,
            ..profile
        };
        assert!(sandbox.wrap(&browser, line).is_err());
    }

    #[test]
    fn required_never_runs_a_line_without_a_sandbox() {
        let required = Required::new(Arc::new(Unsandboxed));
        let SandboxStatus::Available { name, gaps } = required.status() else {
            panic!("callers must still try to wrap");
        };
        assert!(name.contains("no sandbox for this system"));
        assert!(gaps[0].starts_with("nothing runs for agents here"));
        let line = CommandLine {
            program: "claude".into(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: "/w".into(),
        };
        let profile = SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ovra_services::ProfileKind::Agent,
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
            network: ProfileNetwork::Open,
        };
        let refused = required.wrap(&profile, line.clone()).err();
        assert!(refused.is_some_and(|e| e.message.contains("no sandbox for this system")));
        let server = ServerProfile {
            project: "/w".into(),
            cache_dir: "/c".into(),
            read: Vec::new(),
            hide: Vec::new(),
            network: ProfileNetwork::Blocked,
        };
        assert!(required.wrap_server(&server, line.clone()).is_err());

        let fake = Arc::new(ovra_services::fakes::FakeSandbox::available());
        let real = Required::new(fake.clone());
        assert_eq!(real.status(), fake.status());
        assert_eq!(
            real.wrap(&profile, line.clone()).ok(),
            fake.wrap(&profile, line.clone()).ok()
        );
        assert_eq!(
            real.wrap_server(&server, line.clone()).ok(),
            fake.wrap_server(&server, line).ok()
        );
    }

    #[test]
    fn protected_paths_are_relative_and_stay_inside() {
        let all = PROTECTED_IN_WORK_DIR
            .iter()
            .chain(&PROTECTED_IN_GIT_DIR)
            .chain(&PROTECTED_IN_WORKTREE_GIT_DIR);
        for path in all {
            assert!(!path.starts_with('/') && !path.contains('\\'), "{path}");
            assert!(
                path.split('/').all(|s| !s.is_empty() && s != ".."),
                "{path}"
            );
        }
    }

    /// Keeps logins in a file and would wrap a sign-in, if asked.
    #[derive(Debug)]
    struct LoginInFile;

    impl Sandbox for LoginInFile {
        fn status(&self) -> SandboxStatus {
            SandboxStatus::Available {
                name: "login".into(),
                gaps: Vec::new(),
            }
        }

        fn wrap(&self, _profile: &SandboxProfile, line: CommandLine) -> Result<CommandLine> {
            Ok(line)
        }

        fn login_in_file(&self) -> bool {
            true
        }

        fn wrap_sign_in(
            &self,
            _state: AgentState,
            _network: ProfileNetwork,
            line: CommandLine,
        ) -> Result<CommandLine> {
            Ok(line)
        }
    }

    #[test]
    fn required_says_where_logins_are_kept_but_never_signs_in() {
        static LISTS: ovra_services::ProviderLists = ovra_services::ProviderLists {
            name: "Claude",
            home_dir: ".claude",
            state_file: ".claude.json",
            config_var: "CLAUDE_CONFIG_DIR",
            private: &[],
            in_place: &[],
            files: &[],
            files_made: &[],
            projects: "projects",
            project_memory: "memory",
            env: &[],
            windows_env: &[],
            fixture_var: "X",
            layered: false,
        };
        let required = Required::new(Arc::new(LoginInFile));
        assert!(required.login_in_file());
        assert!(!Unsandboxed.login_in_file());
        let line = CommandLine {
            program: "claude".into(),
            args: vec!["auth".into(), "login".into()],
            env: Vec::new(),
            cwd: "/w".into(),
        };
        let state = AgentState {
            lists: &LISTS,
            config_dir: None,
        };
        let refused = required.wrap_sign_in(state, ProfileNetwork::Open, line);
        assert!(matches!(
            refused,
            Err(e) if e.code == ovra_services::protocol::ErrorCode::Unavailable
        ));
    }
}
