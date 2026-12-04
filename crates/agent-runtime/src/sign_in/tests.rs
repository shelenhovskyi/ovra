//! The sign-in through a stand-in sandbox and a stand-in `claude` (a shell
//! script), from the core's request to the account checked again.

use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};

use ovra_core::Core;
use ovra_core::fakes::MemoryProjects;
use ovra_core::protocol::agents::{AccountsOverview, AgentsResponse};
use ovra_core::protocol::{Request, Response};
use ovra_core::services::{CommandLine, SandboxProfile, SandboxStatus};
use serde_json::json;

use super::*;
use crate::ClaudeCli;

/// A sandbox that keeps logins in a file (`login_in_file`), records each
/// sign-in it wraps and runs the line as it is.
#[derive(Debug)]
struct LoginSandbox {
    login_in_file: bool,
    /// The folder a sign-in runs in.
    dir: tempfile::TempDir,
    sign_ins: Mutex<Vec<(AgentState, ProfileNetwork, CommandLine)>>,
}

impl Sandbox for LoginSandbox {
    fn status(&self) -> SandboxStatus {
        SandboxStatus::Available {
            name: "fake".into(),
            gaps: Vec::new(),
        }
    }

    fn wrap(&self, _profile: &SandboxProfile, line: CommandLine) -> Result<CommandLine> {
        Ok(line)
    }

    fn login_in_file(&self) -> bool {
        self.login_in_file
    }

    fn wrap_sign_in(
        &self,
        state: AgentState,
        network: ProfileNetwork,
        mut line: CommandLine,
    ) -> Result<CommandLine> {
        line.cwd = self.dir.path().to_owned();
        let mut sign_ins = self.sign_ins.lock().unwrap_or_else(|e| e.into_inner());
        sign_ins.push((state, network, line.clone()));
        Ok(line)
    }
}

/// A `claude` whose `auth login` runs `login`, in a fresh folder that also
/// holds the Work account's folder.
struct Fixture {
    dir: tempfile::TempDir,
    sandbox: Arc<LoginSandbox>,
    /// The pages the sign-in opened.
    opened: Arc<Mutex<Vec<String>>>,
    core: Core,
}

impl Fixture {
    async fn new(login_in_file: bool, auth: &str, login: &str) -> Self {
        let dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
        let claude = dir.path().join("claude");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '2.1.400'; exit 0; fi\n\
             if [ \"$1 $2\" = 'auth status' ]; then echo '{auth}'; exit 0; fi\n\
             if [ \"$1 $2\" = 'auth login' ]; then {login}; fi\nexit 9\n"
        );
        std::fs::write(&claude, script).unwrap_or_else(|e| panic!("{e}"));
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(dir.path().join(".claude-work")).unwrap_or_else(|e| panic!("{e}"));
        let sandbox = Arc::new(LoginSandbox {
            login_in_file,
            dir: tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}")),
            sign_ins: Mutex::default(),
        });
        let opened = Arc::new(Mutex::new(Vec::new()));
        let record = opened.clone();
        let open_page = OpenPage(Arc::new(move |url: &str| {
            record
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(url.to_owned());
        }));
        let claude = ClaudeCli::new(Some(claude), sandbox.clone()).with_open_page(open_page);
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .agents(Arc::new(claude))
            .build();
        let fixture = Self {
            dir,
            sandbox,
            opened,
            core,
        };
        let work = fixture.work();
        fixture
            .call(
                json!({"method": "agents.save_account", "params": {"account": {
                "id": "", "name": "Work", "config_dir": work}}}),
            )
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        fixture
    }

    fn work(&self) -> PathBuf {
        self.dir.path().join(".claude-work")
    }

    async fn call(&self, request: serde_json::Value) -> Result<Response> {
        let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
        self.core.handle(request).await
    }

    /// The Work account's state.
    async fn work_state(&self) -> SetupState {
        let answer = self
            .call(json!({"method": "agents.accounts", "params": {}}))
            .await;
        work_state(answer)
    }

    async fn sign_in(&self) -> Result<Response> {
        self.call(json!({"method": "agents.sign_in", "params": {"account": "account-1"}}))
            .await
    }
}

fn work_state(answer: Result<Response>) -> SetupState {
    match answer {
        Ok(Response::Agents(AgentsResponse::Accounts(AccountsOverview { accounts, .. }))) => {
            accounts[1].setup.state.clone()
        }
        other => panic!("unexpected {other:?}"),
    }
}

const SIGNED_IN: &str = r#"{"loggedIn": true, "authMethod": "claude.ai"}"#;

#[tokio::test]
async fn a_subscription_without_a_login_file_is_signed_out_in_the_sandbox() {
    let fixture = Fixture::new(true, SIGNED_IN, "exit 0").await;
    assert_eq!(fixture.work_state().await, SetupState::SignedOutInSandbox);
    std::fs::write(fixture.work().join(LOGIN_FILE), "").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(fixture.work_state().await, SetupState::Ready);
    // Without a sandbox that keeps logins in a file, the keychain's counts.
    let keychain = Fixture::new(false, SIGNED_IN, "exit 0").await;
    assert_eq!(keychain.work_state().await, SetupState::Ready);
    // Signed out of the keychain outside the sandbox: the file still counts.
    let keychain_out = Fixture::new(true, r#"{"loggedIn": false}"#, "exit 0").await;
    assert_eq!(
        keychain_out.work_state().await,
        SetupState::SignedOutInSandbox
    );
    std::fs::write(keychain_out.work().join(LOGIN_FILE), "").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(keychain_out.work_state().await, SetupState::Ready);
    // An API key needs no login file.
    let key = Fixture::new(
        true,
        r#"{"loggedIn": true, "authMethod": "api_key"}"#,
        "exit 0",
    )
    .await;
    assert_eq!(key.work_state().await, SetupState::Ready);
}

#[tokio::test]
async fn sign_in_runs_auth_login_in_the_sign_in_profile_and_checks_again() {
    // What `claude auth login` 2.1 does: the page for the browser, the one
    // for a code by hand printed, then the browser's answer.
    // `claude` runs its browser in `/`.
    let login = "(cd / && \"$OLDPWD/$BROWSER\" 'https://claude.com/cai/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A1%2Fcallback'); \
         echo 'If the browser didn'\\''t open, visit:'; \
         echo 'https://claude.ai/oauth/authorize?code=true'; \
         : > \"$CLAUDE_CONFIG_DIR/.credentials.json\"; exit 0";
    let fixture = Fixture::new(true, SIGNED_IN, login).await;
    assert_eq!(work_state(fixture.sign_in().await), SetupState::Ready);
    let sign_ins = fixture
        .sandbox
        .sign_ins
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let [(state, network, line)] = &sign_ins[..] else {
        panic!("{sign_ins:?}");
    };
    assert_eq!(state.config_dir.as_deref(), Some(fixture.work().as_path()));
    assert_eq!(state.lists.name, "Claude");
    // No netproxy is wired into this core.
    assert_eq!(*network, ProfileNetwork::Open);
    assert_eq!(line.args, ["auth", "login"]);
    assert!(
        line.env
            .contains(&("CLAUDE_CONFIG_DIR".into(), Some(fixture.work().into())))
    );
    assert!(
        line.env
            .contains(&("BROWSER".into(), Some("./ovra-open-page".into())))
    );
    // The browser's page, once; not the printed one.
    assert_eq!(
        *fixture.opened.lock().unwrap_or_else(|e| e.into_inner()),
        [
            "https://claude.com/cai/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A1%2Fcallback"
        ]
    );
}

#[tokio::test]
async fn a_page_off_the_sign_in_hosts_is_never_opened() {
    let login = "\"$BROWSER\" 'https://example.com/claude.ai'; echo 'https://claude.ai/x'; exit 1";
    let fixture = Fixture::new(true, SIGNED_IN, login).await;
    assert!(fixture.sign_in().await.is_err());
    assert!(fixture.opened.lock().is_ok_and(|o| o.is_empty()));
}

#[test]
fn only_an_https_address_on_a_sign_in_host_is_a_sign_in_page() {
    for page in [
        "https://claude.ai/oauth/authorize?a=1&b=2",
        "  https://claude.com/x  ",
        "https://platform.claude.com/oauth/authorize",
        "https://console.anthropic.com/oauth/authorize#x",
        "https://claude.ai",
    ] {
        assert_eq!(sign_in_page(page), Some(page.trim()), "{page}");
    }
    for other in [
        "http://claude.ai/oauth",
        "https://claude.ai.example.com/x",
        "https://example.com/claude.ai",
        "https://me@claude.ai/x",
        "https://claude.ai:8080/x",
        "https://claude.ai/x y",
        "visit: https://claude.ai/x",
        "file:///Applications/Calculator.app",
        "-a Calculator",
    ] {
        assert_eq!(sign_in_page(other), None, "{other}");
    }
}

#[tokio::test]
async fn a_failed_sign_in_says_claudes_words_and_changes_nothing() {
    let login = "echo 'Login cancelled.' >&2; exit 1";
    let fixture = Fixture::new(true, SIGNED_IN, login).await;
    let Err(error) = fixture.sign_in().await else {
        panic!("signed in");
    };
    assert_eq!(error.message, "Login cancelled.");
    assert_eq!(fixture.work_state().await, SetupState::SignedOutInSandbox);
    // An account that does not exist is refused before anything runs.
    let missing = fixture
        .call(json!({"method": "agents.sign_in", "params": {"account": "nobody"}}))
        .await;
    assert!(missing.is_err());
    assert_eq!(
        fixture.sandbox.sign_ins.lock().map(|s| s.len()).ok(),
        Some(1)
    );
}

#[tokio::test]
async fn without_a_login_file_sandbox_nothing_runs() {
    let fixture = Fixture::new(false, SIGNED_IN, "exit 0").await;
    let Err(error) = fixture.sign_in().await else {
        panic!("signed in");
    };
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert!(fixture.sandbox.sign_ins.lock().is_ok_and(|s| s.is_empty()));
}

/// The pages [`open_left_page`] opens from a folder `make` fills, and
/// whether it found the file.
fn pages_left(make: impl FnOnce(&Path)) -> (bool, Vec<String>) {
    let dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
    make(dir.path());
    let opened = Arc::new(Mutex::new(Vec::new()));
    let record = opened.clone();
    let open_page = OpenPage(Arc::new(move |url: &str| {
        record
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(url.to_owned());
    }));
    let found = open_left_page(dir.path(), &open_page);
    let pages = std::mem::take(&mut *opened.lock().unwrap_or_else(|e| e.into_inner()));
    (found, pages)
}

fn write(path: &Path, text: &[u8]) {
    std::fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn the_left_page_is_the_first_sign_in_page_in_a_plain_file() {
    assert_eq!(pages_left(|_| {}), (false, Vec::new()));
    let page = pages_left(|dir| {
        write(
            &dir.join(PAGE_FILE),
            b"\xff\xfe\nhttps://example.com\nhttps://claude.com/a\r\nhttps://claude.ai/b\n",
        );
    });
    assert_eq!(page, (true, vec!["https://claude.com/a".to_owned()]));
    // Past the limit: found, nothing opened.
    let mut late = vec![b'x'; PAGE_LIMIT as usize];
    late.extend_from_slice(b"\nhttps://claude.ai/late\n");
    assert_eq!(
        pages_left(|dir| write(&dir.join(PAGE_FILE), &late)),
        (false, Vec::new())
    );
    // Made but not written yet: looked at again.
    assert_eq!(
        pages_left(|dir| write(&dir.join(PAGE_FILE), b"")),
        (false, Vec::new())
    );
}

#[test]
fn a_link_or_a_pipe_left_as_the_page_is_not_read() {
    let link = pages_left(|dir| {
        write(&dir.join("elsewhere"), b"https://claude.ai/x\n");
        std::os::unix::fs::symlink(dir.join("elsewhere"), dir.join(PAGE_FILE))
            .unwrap_or_else(|e| panic!("{e}"));
    });
    assert!(link.1.is_empty());
    // A pipe with no writer would hold a plain open up for good.
    let pipe = pages_left(|dir| {
        let made = std::process::Command::new("mkfifo")
            .arg(dir.join(PAGE_FILE))
            .status();
        assert!(made.is_ok_and(|s| s.success()));
    });
    assert_eq!(pipe, (true, Vec::new()));
}

#[test]
fn the_browser_leaves_the_page_from_any_folder_whatever_the_folders_name() {
    let root = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
    let dir = root.path().join("it's $HOME");
    std::fs::create_dir(&dir).unwrap_or_else(|e| panic!("{e}"));
    write_browser(&dir).unwrap_or_else(|e| panic!("{e}"));
    let ran = std::process::Command::new(dir.join(BROWSER))
        .arg("https://claude.com/a b")
        .current_dir("/")
        .status();
    assert!(ran.is_ok_and(|s| s.success()));
    let left = std::fs::read_to_string(dir.join(PAGE_FILE)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(left, "https://claude.com/a b\n");
}

#[test]
fn the_browser_is_never_written_through_a_link_left_in_the_folder() {
    let dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
    let target = dir.path().join("zshrc");
    write(&target, b"mine\n");
    std::os::unix::fs::symlink(&target, dir.path().join(BROWSER)).unwrap_or_else(|e| panic!("{e}"));
    assert!(write_browser(dir.path()).is_err());
    let kept = std::fs::read(&target).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(kept, b"mine\n");
}
