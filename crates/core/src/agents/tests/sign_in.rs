//! `agents.sign_in` (`docs/specs/sandbox-sign-in.md`): the account's own
//! sign-in runs with a proxy to Claude's hosts alone, gone after.

use crate::fakes::wait;
use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::fakes::FakeNetProxy;
use crate::protocol::agents::AgentKind;
use crate::services::{
    AgentHost, AgentRuntime, AgentSpec, BoxFuture, ProfileNetwork, RunningAgent,
};

/// Records each sign-in; fails with `fails` when set.
#[derive(Debug, Default)]
struct SignIns {
    calls: Mutex<Vec<(Option<PathBuf>, ProfileNetwork)>>,
    fails: Option<&'static str>,
    /// Each sign-in waits for this, as for the person in the browser.
    gate: Option<Arc<tokio::sync::Notify>>,
}

impl AgentRuntime for SignIns {
    fn start(&self, _: AgentSpec, _: AgentHost) -> crate::services::Result<Box<dyn RunningAgent>> {
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "no sessions here",
        ))
    }

    fn sign_in(
        &self,
        _: AgentKind,
        _: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        network: ProfileNetwork,
    ) -> BoxFuture<'_, crate::services::Result<()>> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push((config_dir, network));
        }
        let fails = self.fails;
        let gate = self.gate.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            match fails {
                Some(message) => Err(ProtocolError::new(ErrorCode::Unavailable, message)),
                None => Ok(()),
            }
        })
    }
}

fn core(runtime: &Arc<SignIns>, net: &Arc<FakeNetProxy>) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(runtime.clone())
        .netproxy(net.clone())
        .build()
}

/// A full path on this OS: the core refuses any other.
const WORK_DIR: &str = if cfg!(windows) {
    r"C:\Users\p\.claude-work"
} else {
    "/home/p/.claude-work"
};

fn sign_in(account: &str) -> serde_json::Value {
    json!({"method": "agents.sign_in", "params": {"account": account}})
}

#[tokio::test]
async fn a_sign_in_reaches_only_claudes_hosts_and_answers_the_accounts() {
    let runtime = Arc::new(SignIns::default());
    let net = Arc::new(FakeNetProxy::default());
    let core = core(&runtime, &net);
    ok(
        &core,
        json!({"method": "agents.save_account", "params": {"account": {
            "id": "", "name": "Work", "config_dir": WORK_DIR}}}),
    )
    .await;
    let answer = ok(&core, sign_in("account-1")).await;
    assert!(matches!(
        answer,
        Response::Agents(AgentsResponse::Accounts(ref overview)) if overview.accounts.len() == 2
    ));
    let calls = runtime.calls.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, Some(PathBuf::from(WORK_DIR)));
    assert!(matches!(
        &calls[0].1,
        ProfileNetwork::Proxy { variables, .. } if variables.is_empty()
    ));
    // Claude's own hosts, no project list and no keys; stopped after.
    let starts = net.starts.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(starts.len(), 1);
    assert_eq!(
        (starts[0].1, starts[0].2, starts[0].3),
        (Some(AgentKind::Claude), 0, 0)
    );
    assert!(net.running.lock().is_ok_and(|r| r.is_empty()));
    // The default account has no folder of its own.
    ok(&core, sign_in("default")).await;
    let calls = runtime.calls.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(calls[1].0, None);
}

#[tokio::test]
async fn a_failed_sign_in_says_why_and_leaves_no_proxy() {
    let runtime = Arc::new(SignIns {
        fails: Some("Login cancelled."),
        ..SignIns::default()
    });
    let net = Arc::new(FakeNetProxy::default());
    let core = core(&runtime, &net);
    let failed = call(&core, sign_in("default")).await;
    assert!(
        matches!(failed, Err(ref e) if e.message == "Login cancelled."),
        "{failed:?}"
    );
    assert!(net.running.lock().is_ok_and(|r| r.is_empty()));
    // An account that does not exist starts nothing.
    assert_eq!(code(&core, sign_in("nobody")).await, ErrorCode::NotFound);
    assert_eq!(net.starts.lock().map(|s| s.len()).ok(), Some(1));
}

#[tokio::test]
async fn one_sign_in_at_a_time() {
    let gate = Arc::new(tokio::sync::Notify::new());
    let runtime = Arc::new(SignIns {
        gate: Some(gate.clone()),
        ..SignIns::default()
    });
    let net = Arc::new(FakeNetProxy::default());
    let core = core(&runtime, &net);
    let first = tokio::spawn({
        let core = core.clone();
        async move { call(&core, sign_in("default")).await }
    });
    wait::until("the sign-in call", || {
        !runtime.calls.lock().map(|c| c.is_empty()).unwrap_or(false)
    })
    .await;
    assert_eq!(code(&core, sign_in("default")).await, ErrorCode::Conflict);
    assert_eq!(net.starts.lock().map(|s| s.len()).ok(), Some(1));
    gate.notify_one();
    assert!(matches!(first.await, Ok(Ok(_))));
    // Done: the next one runs.
    let next = tokio::spawn({
        let core = core.clone();
        async move { call(&core, sign_in("default")).await }
    });
    wait::until("the second sign-in call", || {
        !runtime.calls.lock().map(|c| c.len() < 2).unwrap_or(false)
    })
    .await;
    gate.notify_one();
    assert!(matches!(next.await, Ok(Ok(_))));
}
