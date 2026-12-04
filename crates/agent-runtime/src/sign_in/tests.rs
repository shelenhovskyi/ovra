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
#[derive(Debug, Default)]
struct LoginSandbox {
    login_in_file: bool,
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
        line: CommandLine,
    ) -> Result<CommandLine> {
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
            ..LoginSandbox::default()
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
    // What `claude auth login` 2.1 prints, then the browser's answer.
    let login = "echo 'Opening browser to sign in…'; \
         echo \"If the browser didn't open, visit:\"; \
         echo 'https://claude.ai/oauth/authorize?code=true&state=s'; \
         echo 'https://claude.ai/second'; \
         printf 'Paste code here if prompted > '; \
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
    // The first sign-in page, once.
    assert_eq!(
        *fixture.opened.lock().unwrap_or_else(|e| e.into_inner()),
        ["https://claude.ai/oauth/authorize?code=true&state=s"]
    );
}

#[tokio::test]
async fn a_page_off_the_sign_in_hosts_is_never_opened() {
    let login = "echo 'https://example.com/claude.ai'; echo 'open -a Calculator'; exit 1";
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

/// Reads `output` as `claude`'s and answers the pages it opened.
async fn pages_in(output: Vec<u8>) -> Vec<String> {
    let opened = Arc::new(Mutex::new(Vec::new()));
    let record = opened.clone();
    let open_page = OpenPage(Arc::new(move |url: &str| {
        record
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(url.to_owned());
    }));
    let (mut claude, ovra) = tokio::io::duplex(4096);
    let reader = tokio::spawn(open_sign_in_page(ovra, open_page));
    // Written through a small pipe: this ends only if all of it is read.
    tokio::io::AsyncWriteExt::write_all(&mut claude, &output)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    drop(claude);
    reader.await.unwrap_or_else(|e| panic!("{e}"));
    std::mem::take(&mut *opened.lock().unwrap_or_else(|e| e.into_inner()))
}

#[tokio::test]
async fn output_is_read_to_its_end_but_searched_only_so_far() {
    let mut late = vec![b'x'; OUTPUT_LIMIT as usize];
    late.extend_from_slice(b"\nhttps://claude.ai/late\n");
    assert!(pages_in(late).await.is_empty());
    let mut after_bytes = b"\xff\xfe not text\n".to_vec();
    after_bytes.extend_from_slice(b"https://claude.ai/page\r\n");
    assert_eq!(pages_in(after_bytes).await, ["https://claude.ai/page"]);
}
