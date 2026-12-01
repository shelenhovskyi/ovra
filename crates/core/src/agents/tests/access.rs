//! `SessionInfo::access` is kept and echoed, and decides nothing: a call
//! gets the same answer whatever level its session was started with.

use super::*;
use crate::protocol::agents::{SandboxNetwork, SandboxReport};
use crate::protocol::permissions::Decision;

const LEVELS: [Option<&str>; 4] = [
    None,
    Some("ask_first"),
    Some("edit_files"),
    Some("work_alone"),
];

/// A session started with `level` in a project whose policy is `policy`,
/// and what becomes of each call it asks about: the level its status and
/// the list echo, then one line per call.
async fn decided(level: Option<&str>, policy: serde_json::Value) -> Vec<String> {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": policy}});
    ok(&core, set).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    if let Some(level) = level {
        begin["params"]["access"] = json!(level);
    }
    ok(&core, begin).await;
    let told = loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Status {
                status: AgentStatus::Idle,
                access,
                ..
            })) => break access,
            Some(_) => {}
            None => panic!("core closed"),
        }
    };
    let listed = sessions(&core).await[0].access;
    assert_eq!(told, listed);
    assert_eq!(json!(listed), json!(level));

    let host = host(&core);
    host.sandboxed(Some(SandboxReport {
        name: "bubblewrap".into(),
        network: SandboxNetwork::Proxy,
        gaps: Vec::new(),
    }));
    host.status(AgentStatus::Working);
    let calls = [
        ("Read", json!({"file_path": "src/a.rs"})),
        ("Read", json!({"file_path": "/etc/passwd"})),
        ("Edit", json!({"file_path": "src/a.rs"})),
        ("Bash", json!({"command": "git status"})),
        ("Bash", json!({"command": "npm test"})),
        ("Bash", json!({"command": "git push"})),
        ("WebFetch", json!({"url": "https://docs.rs/serde"})),
    ];
    let mut lines = Vec::new();
    for (tool, input) in calls {
        let asking = host.clone();
        let request = crate::fakes::tool(tool, input.clone());
        let mut answer = tokio::spawn(async move { asking.ask(request, None, None).await });
        let outcome = loop {
            tokio::select! {
                answer = &mut answer => {
                    let answer = answer.unwrap_or_else(|e| panic!("{e}"));
                    break match answer.decision {
                        Decision::Allow => "runs",
                        Decision::Deny => "refused",
                    };
                }
                event = Core::next_event(&mut rx) => {
                    if let Some(Event::Permissions(PermissionsEvent::Requested(r))) = event {
                        let deny = json!({"method": "permissions.answer",
                            "params": {"id": r.id.0, "decision": "deny"}});
                        ok(&core, deny).await;
                        let _ = (&mut answer).await;
                        break "asks";
                    }
                }
            }
        };
        lines.push(format!("{tool} {input}: {outcome}"));
    }
    lines
}

#[tokio::test]
async fn a_sessions_level_is_echoed_and_changes_no_decision() {
    let rules = json!([
        {"tool": "Bash", "match": "git status", "action": "auto"},
        {"tool": "Bash", "match": "git push", "action": "deny"},
    ]);
    // The strictest project, and the loosest one today's switches allow.
    let strict = json!({"rules": rules});
    let quiet = json!({"rules": rules, "quiet": true});
    let mut tables = Vec::new();
    for policy in [strict, quiet] {
        let plain = decided(None, policy.clone()).await;
        for level in LEVELS {
            assert_eq!(decided(level, policy.clone()).await, plain, "{level:?}");
        }
        tables.push(plain.join("\n"));
    }
    // What the project decides, at every level: it is not all one answer.
    insta::assert_snapshot!(tables.join("\n--\n"), @r#"
    Read {"file_path":"src/a.rs"}: asks
    Read {"file_path":"/etc/passwd"}: asks
    Edit {"file_path":"src/a.rs"}: asks
    Bash {"command":"git status"}: runs
    Bash {"command":"npm test"}: asks
    Bash {"command":"git push"}: refused
    WebFetch {"url":"https://docs.rs/serde"}: asks
    --
    Read {"file_path":"src/a.rs"}: runs
    Read {"file_path":"/etc/passwd"}: asks
    Edit {"file_path":"src/a.rs"}: asks
    Bash {"command":"git status"}: runs
    Bash {"command":"npm test"}: asks
    Bash {"command":"git push"}: refused
    WebFetch {"url":"https://docs.rs/serde"}: runs
    "#);
}

#[tokio::test]
async fn an_unknown_level_is_refused_before_anything_starts() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let mut begin = start("x");
    begin["params"]["access"] = json!("everything");
    let request: Result<Request, _> = serde_json::from_value(begin);
    assert!(request.is_err());
    assert!(sessions(&core).await.is_empty());
}

#[tokio::test]
async fn full_access_is_refused_before_anything_starts() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let mut begin = start("x");
    begin["params"]["access"] = json!("full_access");
    assert_eq!(code(&core, begin).await, ErrorCode::BadRequest);
    assert!(sessions(&core).await.is_empty());
}
