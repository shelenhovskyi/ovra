//! A task's access level decides its calls in place of the project's
//! switches (ADR 0019); only the person changes it, and a change answers
//! no waiting request by itself.

use super::*;
use crate::agents::BeforeTool;
use crate::protocol::agents::{SandboxNetwork, SandboxReport};
use crate::protocol::audit::AuditEvent;
use crate::protocol::permissions::Decision;
use crate::protocol::policy::{AccessLevel, PolicyResponse};
use crate::protocol::projects::ProjectId;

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
    decided_after(level, policy, None).await
}

/// A sandbox Ovra trusts to contain a mistake.
fn trusted() -> Option<SandboxReport> {
    Some(SandboxReport {
        name: "bubblewrap".into(),
        network: SandboxNetwork::Proxy,
        gaps: Vec::new(),
    })
}

/// [`decided`], with the project's policy replaced by `then` once the
/// session runs.
async fn decided_after(
    level: Option<&str>,
    policy: serde_json::Value,
    then: Option<serde_json::Value>,
) -> Vec<String> {
    decided_in(level, policy, then, trusted()).await
}

/// [`decided_after`], run as `sandbox` says (`None`: without one).
async fn decided_in(
    level: Option<&str>,
    policy: serde_json::Value,
    then: Option<serde_json::Value>,
    sandbox: Option<SandboxReport>,
) -> Vec<String> {
    // A folder without links out, for the disk check of calls run without
    // a sandbox.
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .fs(Arc::new(crate::fakes::MemoryFs::default()))
        .build();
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
    // Without one the task takes the project's level as it starts.
    if level.is_some() {
        // Full access, as older clients name it, is Auto.
        let named: Option<AccessLevel> = serde_json::from_value(json!(level)).ok();
        assert_eq!(listed, named);
    } else {
        assert!(listed.is_some());
    }
    if let Some(then) = then {
        let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": then}});
        ok(&core, set).await;
    }

    let host = host(&core);
    host.sandboxed(sandbox);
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
async fn a_tasks_level_decides_in_place_of_the_projects_switches() {
    let rules = json!([
        {"tool": "Bash", "match": "git status", "action": "auto"},
        {"tool": "Bash", "match": "git push", "action": "deny"},
    ]);
    // The strictest project, and the loosest one today's switches allow.
    let strict = json!({"rules": rules});
    let quiet = json!({"rules": rules, "quiet": true});
    let mut tables = Vec::new();
    for level in LEVELS {
        let in_strict = decided(level, strict.clone()).await;
        let in_quiet = decided(level, quiet.clone()).await;
        // A level decides alone; without one the project's switches do.
        if level.is_some() {
            assert_eq!(in_strict, in_quiet, "{level:?}");
            tables.push(format!(
                "{}:\n{}",
                level.unwrap_or("none"),
                in_strict.join("\n")
            ));
        } else {
            assert_ne!(in_strict, in_quiet);
        }
    }
    // Rules hold at every level: the deny refuses, the auto rule runs. A
    // direct session edits and runs commands only with a question.
    insta::assert_snapshot!(tables.join("\n--\n"), @r#"
    ask_first:
    Read {"file_path":"src/a.rs"}: runs
    Read {"file_path":"/etc/passwd"}: asks
    Edit {"file_path":"src/a.rs"}: asks
    Bash {"command":"git status"}: runs
    Bash {"command":"npm test"}: asks
    Bash {"command":"git push"}: refused
    WebFetch {"url":"https://docs.rs/serde"}: asks
    --
    edit_files:
    Read {"file_path":"src/a.rs"}: runs
    Read {"file_path":"/etc/passwd"}: asks
    Edit {"file_path":"src/a.rs"}: asks
    Bash {"command":"git status"}: runs
    Bash {"command":"npm test"}: asks
    Bash {"command":"git push"}: refused
    WebFetch {"url":"https://docs.rs/serde"}: asks
    --
    work_alone:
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
async fn a_running_task_never_follows_a_looser_project_but_a_stricter_one_lowers_it() {
    let quiet = json!({"rules": [], "quiet": true});
    let strict = json!({"rules": []});
    // Looser: the level it started with, named or the project's, holds.
    for level in [Some("ask_first"), None] {
        let kept = decided_after(level, strict.clone(), Some(quiet.clone())).await;
        assert_eq!(
            kept,
            decided(Some("ask_first"), strict.clone()).await,
            "{level:?}"
        );
    }
    // Stricter: it is lowered to the project's level at its next call.
    for level in [Some("work_alone"), None] {
        let lowered = decided_after(level, quiet.clone(), Some(strict.clone())).await;
        assert_eq!(
            lowered,
            decided(Some("ask_first"), strict.clone()).await,
            "{level:?}"
        );
    }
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

/// A remote machine's core (ADR 0016) with `sandbox`, its switches set.
async fn remote_machine(
    sandbox: crate::fakes::FakeSandbox,
    bypass: bool,
    unsandboxed: bool,
) -> (Core, Arc<ScriptedAgent>) {
    let agent = Arc::new(ScriptedAgent::default());
    let core = Core::builder("remote")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .sandbox(Arc::new(sandbox))
        .build();
    project(&core).await;
    switches(&core, bypass, unsandboxed).await;
    (core, agent)
}

async fn switches(core: &Core, bypass: bool, unsandboxed: bool) {
    let set = json!({"method": "agents.set_access_switches", "params": {
        "phone_access": false, "machine_bypass": bypass, "machine_unsandboxed": unsandboxed}});
    ok(core, set).await;
}

async fn levels_given(core: &Core) -> Vec<AccessLevel> {
    let get = json!({"method": "policy.get", "params": {"project": "p1"}});
    let Response::Policy(PolicyResponse::Policy(policy)) = ok(core, get).await else {
        panic!("no policy");
    };
    policy.levels
}

#[tokio::test]
async fn a_remote_machine_runs_auto_and_above_it_only_with_its_switch() {
    use crate::fakes::FakeSandbox;
    let (core, agent) = remote_machine(FakeSandbox::available(), false, false).await;
    // Auto runs as on the person's computer: outside the sandbox, in
    // Claude's auto mode (ADR 0016, amendment 2026-12-07).
    let mut begin = start("x");
    begin["params"]["access"] = json!("auto");
    ok(&core, begin).await;
    let spec = super::lock_started(&agent, 0);
    assert_eq!((spec.outside_sandbox, spec.auto_mode), (true, true));
    assert_eq!(levels_given(&core).await.last(), Some(&AccessLevel::Auto));
    for level in ["bypass"] {
        let mut begin = start("x");
        begin["params"]["access"] = json!(level);
        assert_eq!(code(&core, begin).await, ErrorCode::BadRequest, "{level}");
        let set = json!({"method": "policy.set", "params": {"project": "p1",
            "policy": {"rules": [], "new_tasks": level}}});
        assert_eq!(code(&core, set).await, ErrorCode::BadRequest, "{level}");
    }
    assert_eq!(sessions(&core).await.len(), 1);

    let (core, agent) = remote_machine(FakeSandbox::available(), true, false).await;
    assert_eq!(levels_given(&core).await.last(), Some(&AccessLevel::Bypass));
    let mut begin = start("x");
    begin["params"]["access"] = json!("bypass");
    ok(&core, begin).await;
    assert!(super::lock_started(&agent, 0).outside_sandbox);
    // Turned off, the switch brings the task down to Auto at once.
    switches(&core, false, false).await;
    assert_eq!(sessions(&core).await[0].access, Some(AccessLevel::Auto));
    assert_eq!(levels_given(&core).await.last(), Some(&AccessLevel::Auto));
}

#[tokio::test]
async fn a_remote_machine_without_a_sandbox_runs_agents_only_with_its_switch_and_as_auto() {
    use crate::fakes::FakeSandbox;
    use crate::services::SandboxStatus;
    let none = || FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "no bubblewrap".into(),
        },
        ..FakeSandbox::available()
    };
    for level in ["work_alone", "auto"] {
        // Off: no agent runs there, at any level (ssh-remotes.md, T8).
        // The session says why and holds nothing.
        let (core, agent) = remote_machine(none(), false, false).await;
        let mut begin = start("x");
        begin["params"]["access"] = json!(level);
        assert_eq!(code(&core, begin).await, ErrorCode::Unavailable, "{level}");
        assert!(agent.started.lock().is_ok_and(|s| s.is_empty()));
        let failed = sessions(&core).await;
        assert!(
            matches!(&failed[0].status, AgentStatus::Failed { message } if message.contains("Run without a sandbox")),
            "{level}: {failed:?}"
        );
        // On: below Auto it runs as Auto.
        let (core, agent) = remote_machine(none(), false, true).await;
        let mut begin = start("x");
        begin["params"]["access"] = json!(level);
        ok(&core, begin).await;
        let spec = super::lock_started(&agent, 0);
        assert_eq!(
            (spec.outside_sandbox, spec.auto_mode),
            (true, true),
            "{level}"
        );
        // Turned off again, what runs there stops.
        switches(&core, false, false).await;
        let mut rx = core.subscribe();
        if !sessions(&core).await[0].status.is_ended() {
            until(&mut rx, AgentStatus::Stopped).await;
        }
    }
}

#[tokio::test]
async fn a_switch_change_keeps_the_switches_it_does_not_name() {
    let core = core_with(ScriptedAgent::default());
    let set = |change: serde_json::Value| json!({"method": "agents.set_access_switches", "params": change});
    ok(&core, set(json!({"phone_access": true}))).await;
    ok(&core, set(json!({"machine_bypass": true}))).await;
    let Response::Agents(AgentsResponse::AccessSwitches(now)) =
        ok(&core, set(json!({"machine_bypass": false}))).await
    else {
        panic!("no switches");
    };
    assert!(now.phone_access && !now.machine_bypass && !now.machine_unsandboxed);
}

#[tokio::test]
async fn a_bypass_task_left_above_the_machines_cap_takes_no_bypass_shortcut() {
    use crate::fakes::FakeSandbox;
    let (core, _agent) = remote_machine(FakeSandbox::available(), true, false).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("bypass");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).status(AgentStatus::Working);
    let push = || crate::fakes::tool("Bash", json!({"command": "git push --force"}));
    assert_eq!(
        host(&core).ask(push(), None, None).await.decision,
        Decision::Allow
    );
    // The switch off in the store without the clamp: each use reads it.
    crate::agents::change_settings(core.project_store(), |s| {
        s.access_switches.machine_bypass = false;
        Ok(())
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(sessions(&core).await[0].access, Some(AccessLevel::Bypass));
    let asking = host(&core);
    let answer = tokio::spawn(async move { asking.ask(push(), None, None).await });
    loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            let deny = json!({"method": "permissions.answer",
                "params": {"id": r.id.0, "decision": "deny"}});
            ok(&core, deny).await;
            break;
        }
    }
    let answer = answer.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(answer.decision, Decision::Deny);
}

/// A session `s1` in a trusted sandbox, at `level`, in a core that keeps
/// an audit log.
async fn running(level: &str) -> (Core, Arc<crate::fakes::MemoryAudit>) {
    let audit = Arc::new(crate::fakes::MemoryAudit::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .audit(audit.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!(level);
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).sandboxed(trusted());
    host(&core).status(AgentStatus::Working);
    (core, audit)
}

fn set_access(level: &str, run_waiting: &[&str]) -> serde_json::Value {
    json!({"method": "agents.set_access", "params": {
        "session": "s1", "level": level, "run_waiting": run_waiting}})
}

/// The `access_changed` entries: session, level before, level after.
fn levels_changed(
    audit: &crate::fakes::MemoryAudit,
) -> Vec<(String, Option<AccessLevel>, AccessLevel)> {
    use crate::services::AuditLog;
    let entries = audit.list(&ProjectId("p1".into()), Default::default(), 100);
    entries
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e.event {
            AuditEvent::AccessChanged { from, level, .. } => {
                Some((e.session.map(|s| s.0).unwrap_or_default(), from, level))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_level_change_decides_the_next_call_and_answers_no_waiting_one() {
    let (core, audit) = running("edit_files").await;
    let mut rx = core.subscribe();
    let asking = host(&core);
    let fetch = crate::fakes::tool("WebFetch", json!({"url": "https://docs.rs/serde"}));
    let waiting = tokio::spawn(async move { asking.ask(fetch, None, None).await });
    let id = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r.id;
        }
    };
    ok(&core, set_access("work_alone", &[])).await;
    // Clients are told, with the status as it was.
    loop {
        if let Some(Event::Agents(AgentsEvent::Status { access, status, .. })) =
            Core::next_event(&mut rx).await
            && access == Some(AccessLevel::WorkAlone)
        {
            assert_eq!(status, AgentStatus::WaitingForApproval);
            break;
        }
    }
    assert_eq!(
        sessions(&core).await[0].access,
        Some(AccessLevel::WorkAlone)
    );
    // The request that waited still waits; the same fetch now runs unasked.
    match ok(&core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) => assert_eq!(p.len(), 1),
        other => panic!("unexpected {other:?}"),
    }
    let again = crate::fakes::tool("WebFetch", json!({"url": "https://docs.rs/serde"}));
    assert_eq!(
        host(&core).ask(again, None, None).await.decision,
        Decision::Allow
    );
    // Setting the same level again changes and records nothing.
    ok(&core, set_access("work_alone", &[])).await;
    let first = (
        "s1".to_owned(),
        Some(AccessLevel::EditFiles),
        AccessLevel::WorkAlone,
    );
    assert_eq!(levels_changed(&audit), [first]);
    // Named, it is allowed once, as the person.
    ok(&core, set_access("work_alone", &[&id.0])).await;
    let answer = waiting.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(answer.decision, Decision::Allow);
}

#[tokio::test]
async fn a_level_change_that_cannot_be_kept_changes_nothing() {
    let (core, audit) = running("ask_first").await;
    let refused = [
        set_access("full_access", &["r9"]),
        set_access("work_alone", &["r9"]),
        json!({"method": "agents.set_access", "params": {"session": "s9", "level": "work_alone"}}),
    ];
    for request in refused {
        let code = code(&core, request.clone()).await;
        assert!(
            matches!(code, ErrorCode::BadRequest | ErrorCode::NotFound),
            "{request}: {code:?}"
        );
    }
    assert_eq!(sessions(&core).await[0].access, Some(AccessLevel::AskFirst));
    assert!(levels_changed(&audit).is_empty());
}

#[tokio::test]
async fn a_request_of_another_session_cannot_be_run_by_a_level_change() {
    let (core, audit) = running("ask_first").await;
    // A second task, `s2`, that waits for an answer.
    let mut rx = core.subscribe();
    // Research only: the main checkout has its one direct agent.
    let mut other = start("y");
    other["params"]["mode"] = json!("research");
    other["params"]["access"] = json!("ask_first");
    ok(&core, other).await;
    until(&mut rx, AgentStatus::Idle).await;
    let theirs = crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s2".into()),
        ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    );
    theirs.status(AgentStatus::Working);
    let read = crate::fakes::tool("Read", json!({"file_path": "/etc/passwd"}));
    let waiting = tokio::spawn(async move { theirs.ask(read, None, None).await });
    let id = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r.id;
        }
    };
    let refused = code(&core, set_access("work_alone", &[&id.0])).await;
    assert_eq!(refused, ErrorCode::BadRequest);
    assert!(levels_changed(&audit).is_empty());
    assert!(
        sessions(&core)
            .await
            .iter()
            .all(|s| s.access == Some(AccessLevel::AskFirst))
    );
    match ok(&core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) => assert_eq!(p.len(), 1),
        other => panic!("unexpected {other:?}"),
    }
    waiting.abort();
}

#[tokio::test]
async fn without_a_sandbox_a_level_counts_only_with_the_persons_opt_in() {
    let mut tables = Vec::new();
    for opt_in in [false, true] {
        let policy = json!({"rules": [], "unsandboxed": opt_in});
        let lines = decided_in(Some("work_alone"), policy, None, None).await;
        tables.push(format!("unsandboxed {opt_in}:\n{}", lines.join("\n")));
    }
    // Without the opt-in everything asks. With it the level's reads inside
    // the folder run; edits ask in a direct session, commands and the
    // network still ask (AC6 changes commands for Work alone).
    insta::assert_snapshot!(tables.join("\n--\n"), @r#"
    unsandboxed false:
    Read {"file_path":"src/a.rs"}: asks
    Read {"file_path":"/etc/passwd"}: asks
    Edit {"file_path":"src/a.rs"}: asks
    Bash {"command":"git status"}: asks
    Bash {"command":"npm test"}: asks
    Bash {"command":"git push"}: asks
    WebFetch {"url":"https://docs.rs/serde"}: asks
    --
    unsandboxed true:
    Read {"file_path":"src/a.rs"}: runs
    Read {"file_path":"/etc/passwd"}: asks
    Edit {"file_path":"src/a.rs"}: asks
    Bash {"command":"git status"}: runs
    Bash {"command":"npm test"}: asks
    Bash {"command":"git push"}: asks
    WebFetch {"url":"https://docs.rs/serde"}: asks
    "#);
}

#[tokio::test]
async fn only_a_stricter_project_lowers_a_level_the_person_raised() {
    let (core, audit) = running("edit_files").await;
    ok(&core, set_access("work_alone", &[])).await;
    let set = |policy: serde_json::Value| json!({"method": "policy.set", "params": {"project": "p1", "policy": policy}});
    // A rule added at the project's same level leaves the task as it is.
    let rule = |command: &str| {
        json!({"rules": [{"tool": "Bash", "match": command, "action": "auto"}],
        "quiet": true, "ask_commands": true})
    };
    ok(&core, set(rule("npm test"))).await;
    ok(&core, set(rule("npm run lint"))).await;
    assert_eq!(
        sessions(&core).await[0].access,
        Some(AccessLevel::WorkAlone)
    );
    ok(&core, set(json!({"rules": []}))).await;
    assert_eq!(sessions(&core).await[0].access, Some(AccessLevel::AskFirst));
    let lowered = (
        "s1".to_owned(),
        Some(AccessLevel::WorkAlone),
        AccessLevel::AskFirst,
    );
    assert_eq!(levels_changed(&audit).last(), Some(&lowered));
}

#[tokio::test]
async fn full_access_runs_what_no_rule_decides_but_never_the_always_asks_list() {
    let rules = json!({"rules": [
        {"tool": "Bash", "match": "git push", "action": "deny"},
        {"tool": "Edit", "match": "src/a.rs", "action": "ask"},
    ]});
    let lines = decided(Some("full_access"), rules).await;
    // In the person's checkout too; the person's rules hold.
    insta::assert_snapshot!(lines.join("\n"), @r#"
    Read {"file_path":"src/a.rs"}: runs
    Read {"file_path":"/etc/passwd"}: runs
    Edit {"file_path":"src/a.rs"}: asks
    Bash {"command":"git status"}: runs
    Bash {"command":"npm test"}: runs
    Bash {"command":"git push"}: refused
    WebFetch {"url":"https://docs.rs/serde"}: runs
    "#);
}

#[tokio::test]
async fn bypass_runs_everything_but_what_the_persons_deny_rules_refuse() {
    let rules = json!({"rules": [
        {"tool": "Bash", "match": "git push", "action": "deny"},
        {"tool": "Edit", "match": "src/a.rs", "action": "ask"},
    ]});
    let lines = decided(Some("bypass"), rules).await;
    insta::assert_snapshot!(lines.join("\n"), @r#"
    Read {"file_path":"src/a.rs"}: runs
    Read {"file_path":"/etc/passwd"}: runs
    Edit {"file_path":"src/a.rs"}: runs
    Bash {"command":"git status"}: runs
    Bash {"command":"npm test"}: runs
    Bash {"command":"git push"}: refused
    WebFetch {"url":"https://docs.rs/serde"}: runs
    "#);
}

#[tokio::test]
async fn bypass_runs_the_always_asks_list_too_and_logs_each_call() {
    let (core, audit) = running("bypass").await;
    for command in [
        "git push origin main",
        "gh pr list",
        "cat ~/.ssh/id_rsa",
        "cd .. && ls",
    ] {
        let request = crate::fakes::tool("Bash", json!({ "command": command }));
        let answer = host(&core).ask(request, None, None).await;
        assert_eq!(answer.decision, Decision::Allow, "{command}");
    }
    use crate::services::AuditLog;
    let entries = audit.list(&ProjectId("p1".into()), Default::default(), 100);
    let logged = entries
        .unwrap_or_default()
        .into_iter()
        .filter(|e| {
            matches!(&e.event, AuditEvent::ToolDecided { allowed: true,
                by: crate::protocol::audit::DecidedBy::Policy { rule }, .. } if rule == "bypass")
        })
        .count();
    assert_eq!(logged, 4);
}

#[tokio::test]
async fn after_its_browser_read_the_web_bypass_asks_what_full_access_asks() {
    let (core, _audit) = running("bypass").await;
    let session = crate::protocol::agents::SessionId("s1".into());
    crate::browser::navigation::mark_read_the_web(&core, &session);
    let mut rx = core.subscribe();
    let mut outcome = Vec::new();
    for command in ["npm test", "git push origin main"] {
        let asking = host(&core);
        let request = crate::fakes::tool("Bash", json!({ "command": command }));
        let mut answer = tokio::spawn(async move { asking.ask(request, None, None).await });
        let said = loop {
            tokio::select! {
                answer = &mut answer => {
                    let answer = answer.unwrap_or_else(|e| panic!("{e}"));
                    break if answer.decision == Decision::Allow { "runs" } else { "refused" };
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
        outcome.push(format!("{command}: {said}"));
    }
    assert_eq!(outcome, ["npm test: runs", "git push origin main: asks"]);
}

/// The wall between groups (ADR 0038, amendments 2026-12-10 and
/// 2026-12-11): a session of a group's project reads a project outside it
/// unasked, but a change there asks the person even at Bypass; "Always
/// allow" lets changes there run unasked from then on. Its runtime is told
/// the folder as well.
#[tokio::test]
async fn at_bypass_a_change_past_the_wall_between_groups_asks_until_the_person_allows_it() {
    let agent = Arc::new(ScriptedAgent::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let other = crate::test_path!("/home/me/other");
    let third = crate::test_path!("/home/me/third");
    for root in [other, third] {
        ok(
            &core,
            json!({"method": "projects.add", "params": {"root": root}}),
        )
        .await;
    }
    ok(
        &core,
        json!({"method": "projects.group", "params": {"name": "client", "projects": ["p1"]}}),
    )
    .await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("bypass");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).status(AgentStatus::Working);
    let started = agent
        .started
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)[0]
        .clone();
    assert_eq!(
        started.walled,
        [
            std::path::PathBuf::from(other),
            std::path::PathBuf::from(third)
        ]
    );
    assert!(
        started
            .sandbox
            .read
            .contains(&std::path::PathBuf::from(other))
    );
    let read = crate::fakes::tool("Read", json!({ "file_path": format!("{other}/src/a.rs") }));
    assert!(matches!(
        host(&core).before_tool(None, &read).await,
        BeforeTool::Proceed
    ));
    assert_eq!(
        host(&core).ask(read, None, None).await.decision,
        Decision::Allow
    );
    let edit = crate::fakes::tool(
        "Edit",
        json!({ "file_path": format!("{other}/src/a.rs"), "old_string": "a", "new_string": "b" }),
    );
    let BeforeTool::Ask(why) = host(&core).before_tool(None, &edit).await else {
        panic!("the wall let a change through unasked");
    };
    assert!(why.contains("another group"), "{why}");
    // The card offers changes anywhere in that project, and the person
    // takes it.
    let mut rx = core.subscribe();
    let asking = host(&core);
    let call = edit.clone();
    let answer = tokio::spawn(async move { asking.ask(call, None, None).await });
    let request = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r;
        }
    };
    let offered = request.always.clone().map(|r| crate::policy::text(&r));
    assert_eq!(offered, Some(format!("WriteFolder({other})")));
    let always = json!({"method": "permissions.answer",
        "params": {"id": request.id.0, "decision": "allow", "always": true,
            "saved_answers": request.always_needs_saved_answers}});
    ok(&core, always).await;
    assert_eq!(
        answer.await.unwrap_or_else(|e| panic!("{e}")).decision,
        Decision::Allow
    );
    // From then on changes there run unasked; a command too.
    assert!(matches!(
        host(&core).before_tool(None, &edit).await,
        BeforeTool::Proceed
    ));
    assert_eq!(
        host(&core).ask(edit, None, None).await.decision,
        Decision::Allow
    );
    let rm = crate::fakes::tool("Bash", json!({ "command": format!("rm {other}/old.txt") }));
    assert!(matches!(
        host(&core).before_tool(None, &rm).await,
        BeforeTool::Proceed
    ));
    // A call that also changes a project not allowed still asks.
    let both = crate::fakes::tool(
        "Bash",
        json!({ "command": format!("cp {other}/a.rs {third}/a.rs") }),
    );
    let BeforeTool::Ask(why) = host(&core).before_tool(None, &both).await else {
        panic!("a change past the wall ran unasked");
    };
    assert!(why.contains(third), "{why}");
    // A rule of the person that refuses changes there still refuses.
    let deny = json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
        {"tool": "WriteFolder", "match": third, "action": "deny"}]}}});
    ok(&core, deny).await;
    ok(&core, set_access("bypass", &[])).await;
    let edit_third = crate::fakes::tool(
        "Edit",
        json!({ "file_path": format!("{third}/a.rs"), "old_string": "a", "new_string": "b" }),
    );
    assert!(matches!(
        host(&core).before_tool(None, &edit_third).await,
        BeforeTool::Deny(_)
    ));
    // Its own files go on as before.
    let own = crate::fakes::tool("Read", json!({"file_path": "src/a.rs"}));
    assert!(matches!(
        host(&core).before_tool(None, &own).await,
        BeforeTool::Proceed
    ));
}

/// A project behind the wall that the project's own Claude settings add
/// (`permissions.additionalDirectories`, `docs/specs/claude-folders.md`):
/// the wall opens for its changes at launch and when a call is decided
/// alike, and stays for every other project.
#[tokio::test]
async fn the_wall_opens_for_a_project_the_project_s_claude_settings_add() {
    use crate::services::ProjectStore;
    let agent = Arc::new(ScriptedAgent::default());
    let fs = Arc::new(crate::fakes::MemoryFs::default());
    let projects = Arc::new(MemoryProjects::default());
    let core = Core::builder("test")
        .projects(projects.clone())
        .terminals(Arc::new(EchoTerminals::default()))
        .fs(fs.clone())
        .agents(agent.clone())
        .build();
    project(&core).await;
    let desk = crate::test_path!("/home/me/desk");
    let other = crate::test_path!("/home/me/other");
    for root in [desk, other] {
        ok(
            &core,
            json!({"method": "projects.add", "params": {"root": root}}),
        )
        .await;
    }
    ok(
        &core,
        json!({"method": "projects.group", "params": {"name": "flow", "projects": ["p1"]}}),
    )
    .await;
    let settings = json!({"permissions": {"additionalDirectories": [desk]}});
    fs.put(
        std::path::Path::new(crate::test_path!("/work/a")),
        ".claude/settings.local.json",
        &settings.to_string(),
    );
    let config = agent.config.lock().map(|c| c.clone());
    let config = config.unwrap_or_else(|e| panic!("{e}"));
    assert!(
        projects
            .set_trusted(&ProjectId("p1".into()), Some(config))
            .is_ok()
    );
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("bypass");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).status(AgentStatus::Working);
    let started = agent
        .started
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)[0]
        .clone();
    assert_eq!(started.add_dirs, [std::path::PathBuf::from(desk)]);
    assert_eq!(started.walled, [std::path::PathBuf::from(other)]);
    let read =
        |root: &str| crate::fakes::tool("Read", json!({ "file_path": format!("{root}/src/a.ts") }));
    assert!(matches!(
        host(&core).before_tool(None, &read(desk)).await,
        BeforeTool::Proceed
    ));
    assert_eq!(
        host(&core).ask(read(desk), None, None).await.decision,
        Decision::Allow
    );
    let edit = |root: &str| {
        crate::fakes::tool(
            "Edit",
            json!({ "file_path": format!("{root}/src/a.ts"), "old_string": "a", "new_string": "b" }),
        )
    };
    assert!(matches!(
        host(&core).before_tool(None, &edit(desk)).await,
        BeforeTool::Proceed
    ));
    let BeforeTool::Ask(why) = host(&core).before_tool(None, &edit(other)).await else {
        panic!("the wall let a change through unasked");
    };
    assert!(why.contains("another group"), "{why}");
}

#[tokio::test]
async fn at_bypass_the_hook_still_refuses_what_a_deny_rule_names() {
    let (core, _audit) = running("bypass").await;
    let deny = json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
        {"tool": "Bash", "match": "git push", "action": "deny"},
        {"tool": "Bash", "match": "npm test", "action": "ask"}]}}});
    ok(&core, deny).await;
    // The stricter project lowered the task; the person raises it again.
    ok(&core, set_access("bypass", &[])).await;
    let push = crate::fakes::tool("Bash", json!({"command": "git push origin main"}));
    assert!(matches!(
        host(&core).before_tool(None, &push).await,
        crate::agents::BeforeTool::Deny(_)
    ));
    let test = crate::fakes::tool("Bash", json!({"command": "npm test"}));
    assert!(matches!(
        host(&core).before_tool(None, &test).await,
        crate::agents::BeforeTool::Proceed
    ));
}

#[tokio::test]
async fn only_full_access_and_bypass_sessions_run_outside_the_sandbox() {
    let mut outside = Vec::new();
    for level in ["ask_first", "work_alone", "full_access", "bypass"] {
        let agent = Arc::new(ScriptedAgent::default());
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .agents(agent.clone())
            .build();
        project(&core).await;
        let mut begin = start("x");
        begin["params"]["access"] = json!(level);
        ok(&core, begin).await;
        outside.push(super::lock_started(&agent, 0).outside_sandbox);
    }
    assert_eq!(outside, [false, false, true, true]);
}

#[cfg(unix)]
#[tokio::test]
async fn at_full_access_the_box_says_ovras_reason_not_the_agents() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .build();
    project(&core).await;
    // A folder the person made Read only, set before the task starts: a
    // stricter project would lower it.
    let rules = json!({"rules": [
        {"tool": "ReadFolder", "match": "/Users/me/Downloads", "action": "auto"},
        {"tool": "WriteFolder", "match": "/Users/me/Downloads", "action": "deny"},
    ]});
    let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": rules}});
    ok(&core, set).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("full_access");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).status(AgentStatus::Working);
    let mut rx = core.subscribe();
    let theirs = || {
        Some(crate::protocol::permissions::PermissionReason {
            text: "A variable in this command can't be checked before it runs".into(),
            kind: Some("other".into()),
        })
    };
    let mut said = Vec::new();
    for command in [
        "TMP=$(mktemp -d); unzip -q /Users/me/Downloads/a.zip -d \"$TMP/a\"",
        "git push origin main",
        "gh pr list",
        "cd .. && ls",
    ] {
        let asking = host(&core);
        let request = crate::fakes::tool("Bash", json!({ "command": command }));
        let answer = tokio::spawn(async move { asking.ask(request, None, theirs()).await });
        let request = loop {
            if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
                Core::next_event(&mut rx).await
            {
                break r;
            }
        };
        let deny = json!({"method": "permissions.answer",
            "params": {"id": request.id.0, "decision": "deny"}});
        ok(&core, deny).await;
        let _ = answer.await;
        said.push(format!(
            "{command}: {}",
            request.reason.map(|r| r.text).unwrap_or_default()
        ));
    }
    // What no item of the list names runs, whatever the agent's reason.
    let plain = crate::fakes::tool("Bash", json!({"command": "TMP=$(mktemp -d); echo $TMP"}));
    assert_eq!(
        host(&core).ask(plain, None, theirs()).await.decision,
        Decision::Allow
    );
    insta::assert_snapshot!(said.join("\n"), @r#"
    TMP=$(mktemp -d); unzip -q /Users/me/Downloads/a.zip -d "$TMP/a": This names /Users/me/Downloads, which your folder rule keeps Read only. Auto keeps folder rules; change it in Settings > Access > Folders.
    git push origin main: A push asks every time, even at Auto: others see it.
    gh pr list: gh, hub and glab ask every time, even at Auto: they act with your login.
    cd .. && ls: A command that leaves the task's folder first asks every time, even at Auto: Ovra cannot tell which files it then names.
    "#);
}

#[tokio::test]
async fn at_full_access_an_mcp_tool_is_allowed_for_good_and_a_reading_one_runs() {
    // No sandbox and saved answers off: the person's Full access is
    // enough for a saved rule to count in the task.
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("full_access");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).status(AgentStatus::Working);
    let session = || {
        json!({"deviceIdentifier": "B8B3487A-9BB7-461C-BC42-B9997782EB6A",
            "sessionIdentifier": "Sim Tools Probe"})
    };
    // A tool that only reads, by its name, runs; one that reads a key asks.
    for (name, input, allowed) in [
        ("mcp__xcode__XcodeListWindows", json!({}), true),
        (
            "mcp__github__get_file_contents",
            json!({"path": "src/a.rs"}),
            true,
        ),
        (
            "mcp__fs__read_file",
            json!({"path": "/Users/me/.ssh/id_ed25519"}),
            false,
        ),
        ("mcp__github__get_and_delete", json!({}), false),
    ] {
        let mut rx = core.subscribe();
        let asking = host(&core);
        let request = crate::fakes::tool(name, input);
        let answer = tokio::spawn(async move { asking.ask(request, None, None).await });
        if allowed {
            assert_eq!(
                answer.await.unwrap_or_else(|e| panic!("{e}")).decision,
                Decision::Allow,
                "{name}"
            );
            continue;
        }
        let request = loop {
            if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
                Core::next_event(&mut rx).await
            {
                break r;
            }
        };
        let deny = json!({"method": "permissions.answer",
            "params": {"id": request.id.0, "decision": "deny"}});
        ok(&core, deny).await;
        assert_eq!(
            answer.await.unwrap_or_else(|e| panic!("{e}")).decision,
            Decision::Deny,
            "{name}"
        );
    }
    // One that may change something asks, and offers the tool and its server.
    let mut rx = core.subscribe();
    let asking = host(&core);
    let call = crate::fakes::tool("mcp__xcode__DeviceInteractionStartSession", session());
    let answer = tokio::spawn(async move { asking.ask(call, None, None).await });
    let request = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r;
        }
    };
    let text = |r: Option<crate::protocol::policy::PolicyRule>| {
        r.map(|r| crate::policy::text(&r)).unwrap_or_default()
    };
    insta::assert_snapshot!(format!(
        "{} / {} / saved answers needed: {} / {}",
        text(request.always.clone()),
        text(request.always_prefix.clone()),
        request.always_needs_saved_answers,
        request.reason.clone().map(|r| r.text).unwrap_or_default(),
    ), @"mcp__xcode__DeviceInteractionStartSession / mcp__xcode / saved answers needed: false / Auto asks about a tool Ovra does not know.");
    let always = json!({"method": "permissions.answer",
        "params": {"id": request.id.0, "decision": "allow", "always": true, "prefix": true}});
    ok(&core, always).await;
    assert_eq!(
        answer.await.unwrap_or_else(|e| panic!("{e}")).decision,
        Decision::Allow
    );
    // The server's other tools now run, in this task, without asking.
    let other = crate::fakes::tool("mcp__xcode__DeviceInteractionTap", session());
    assert_eq!(
        host(&core).ask(other, None, None).await.decision,
        Decision::Allow
    );
    // Keys still ask every time, saved rule or not, with no Always allow.
    let mut rx = core.subscribe();
    let asking = host(&core);
    let key = crate::fakes::tool(
        "mcp__xcode__DeviceInteractionTap",
        json!({"file": "/Users/me/.ssh/id_ed25519"}),
    );
    let answer = tokio::spawn(async move { asking.ask(key, None, None).await });
    let request = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r;
        }
    };
    assert!(request.always.is_none() && request.always_prefix.is_none());
    let deny = json!({"method": "permissions.answer",
        "params": {"id": request.id.0, "decision": "deny"}});
    ok(&core, deny).await;
    let _ = answer.await;
    let get = json!({"method": "policy.get", "params": {"project": "p1"}});
    let Response::Policy(PolicyResponse::Policy(policy)) = ok(&core, get).await else {
        panic!("not a policy");
    };
    let rules: Vec<String> = policy.rules.iter().map(crate::policy::text).collect();
    assert_eq!(rules, ["mcp__xcode"]);
    // Saved answers stay off: the rule counts in Full access tasks only.
    assert!(!policy.saved_answers());
}

#[tokio::test]
async fn a_saved_mcp_rule_never_answers_a_key_at_any_level() {
    let mut said = Vec::new();
    for (level, saved_answers, sandbox) in [
        ("full_access", true, None),
        ("work_alone", false, trusted()),
        ("edit_files", false, trusted()),
    ] {
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .terminals(Arc::new(EchoTerminals::default()))
            .agents(Arc::new(ScriptedAgent::default()))
            .fs(Arc::new(crate::fakes::MemoryFs::default()))
            .build();
        project(&core).await;
        let rules = json!({"saved_answers": saved_answers, "rules": [
            {"tool": "mcp__fs", "action": "auto"},
        ]});
        let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": rules}});
        ok(&core, set).await;
        let mut rx = core.subscribe();
        let mut begin = start("x");
        begin["params"]["access"] = json!(level);
        ok(&core, begin).await;
        until(&mut rx, AgentStatus::Idle).await;
        let host = host(&core);
        host.sandboxed(sandbox);
        host.status(AgentStatus::Working);
        // The saved rule runs the tool on plain input.
        let plain = crate::fakes::tool("mcp__fs__read_file", json!({"path": "src/a.rs"}));
        let plain = host.ask(plain, None, None).await.decision;
        let mut rx = core.subscribe();
        let asking = host.clone();
        let key = crate::fakes::tool(
            "mcp__fs__read_file",
            json!({"path": "/Users/me/.ssh/id_ed25519"}),
        );
        let answer = tokio::spawn(async move { asking.ask(key, None, None).await });
        let request = loop {
            if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
                Core::next_event(&mut rx).await
            {
                break r;
            }
        };
        let deny = json!({"method": "permissions.answer",
            "params": {"id": request.id.0, "decision": "deny"}});
        ok(&core, deny).await;
        let _ = answer.await;
        said.push(format!(
            "{level}: plain {plain:?}, key asks, offer {}",
            request.always.is_some() || request.always_prefix.is_some()
        ));
    }
    insta::assert_snapshot!(said.join("\n"), @"
    full_access: plain Allow, key asks, offer false
    work_alone: plain Allow, key asks, offer false
    edit_files: plain Allow, key asks, offer false
    ");
}

#[tokio::test]
async fn at_full_access_the_always_asks_list_offers_no_always_allow() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .build();
    project(&core).await;
    // Broad saved rules, with saved answers off: they never answer what
    // the list asks about.
    let rules = json!({"rules": [
        {"tool": "Bash", "action": "auto"},
        {"tool": "Edit", "action": "auto"},
    ]});
    let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": rules}});
    ok(&core, set).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("full_access");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).status(AgentStatus::Working);
    let mut offered = Vec::new();
    for (name, input) in [
        ("Bash", json!({"command": "git push origin main"})),
        (
            "Edit",
            json!({"file_path": ".claude/settings.json", "new_string": "{}"}),
        ),
        ("Bash", json!({"command": "cd .. && make"})),
        ("Bash", json!({"command": "gh pr create"})),
        ("Bash", json!({"command": "cat .env"})),
    ] {
        let mut rx = core.subscribe();
        let asking = host(&core);
        let call = crate::fakes::tool(name, input);
        let answer = tokio::spawn(async move { asking.ask(call, None, None).await });
        let request = loop {
            if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
                Core::next_event(&mut rx).await
            {
                break r;
            }
        };
        offered.push((request.always.is_some(), request.always_prefix.is_some()));
        let deny = json!({"method": "permissions.answer",
            "params": {"id": request.id.0, "decision": "deny"}});
        ok(&core, deny).await;
        let _ = answer.await;
    }
    assert_eq!(offered, [(false, false); 5]);
}

/// A session started at `level` by a core whose sandbox is `sandbox`,
/// working, with its audit log.
pub(super) async fn started_with(
    level: &str,
    sandbox: crate::fakes::FakeSandbox,
) -> (Core, Arc<ScriptedAgent>, Arc<crate::fakes::MemoryAudit>) {
    let agent = Arc::new(ScriptedAgent::default());
    let audit = Arc::new(crate::fakes::MemoryAudit::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(agent.clone())
        .audit(audit.clone())
        .sandbox(Arc::new(sandbox))
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!(level);
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).status(AgentStatus::Working);
    (core, agent, audit)
}

#[tokio::test]
async fn only_full_access_with_a_working_sandbox_contains_each_command() {
    use crate::fakes::FakeSandbox;
    use crate::services::SandboxStatus;
    let off = || FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "off".into(),
        },
        ..FakeSandbox::available()
    };
    let mut contained = Vec::new();
    for (level, sandbox) in [
        ("work_alone", FakeSandbox::available()),
        ("full_access", FakeSandbox::available()),
        ("full_access", off()),
        ("bypass", FakeSandbox::available()),
    ] {
        let (_core, agent, _audit) = started_with(level, sandbox).await;
        contained.push(super::lock_started(&agent, 0).contain_commands);
    }
    assert_eq!(contained, [false, true, false, false]);
}

#[tokio::test]
async fn a_contained_command_runs_unread_but_a_file_call_is_still_checked() {
    let (core, _agent, audit) =
        started_with("full_access", crate::fakes::FakeSandbox::available()).await;
    let host = host(&core);
    // What full access asked about by its text now runs, in the sandbox.
    for command in [
        "cat ~/.ssh/id_rsa",
        "M=/x; git -C $M show HEAD:a",
        "xcodebuild -packageDependencySCMToRegistryTransformation useRegistryIdentityAndSources",
        "git push origin main",
    ] {
        let request = crate::fakes::tool("Bash", json!({ "command": command }));
        let verdict = host.before_tool(None, &request).await;
        assert!(
            matches!(verdict, crate::agents::BeforeTool::Contain(_)),
            "{command}: {verdict:?}"
        );
    }
    // Only the hook's answer puts a command in the sandbox: asked through
    // the CLI's own flow, full access's checks hold.
    let asked = crate::fakes::tool("Bash", json!({"command": "cat ~/.ssh/id_rsa"}));
    let mut rx = core.subscribe();
    let asking = host.clone();
    let answer = tokio::spawn(async move { asking.ask(asked, None, None).await });
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Permissions(PermissionsEvent::Requested(r))) => {
                let deny = json!({"method": "permissions.answer",
                    "params": {"id": r.id.0, "decision": "deny"}});
                ok(&core, deny).await;
                break;
            }
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    let answer = answer.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(answer.decision, Decision::Deny);
    // A file tool runs outside the sandbox: its path is still checked.
    // Full access runs in Claude's auto mode (ADR 0032), so the hook asks
    // and Ovra decides it.
    let key = crate::fakes::tool("Read", json!({"file_path": "/home/me/.ssh/id_rsa"}));
    assert!(matches!(
        host.before_tool(None, &key).await,
        crate::agents::BeforeTool::Ask(_)
    ));
    let asking = host.clone();
    let answer = tokio::spawn(async move { asking.ask(key, None, None).await });
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Permissions(PermissionsEvent::Requested(r))) => {
                let deny = json!({"method": "permissions.answer",
                    "params": {"id": r.id.0, "decision": "deny"}});
                ok(&core, deny).await;
                break;
            }
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    let answer = answer.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(answer.decision, Decision::Deny);
    // Each contained command is logged as allowed by the task boundary.
    use crate::services::AuditLog;
    let entries = audit
        .list(&ProjectId("p1".into()), Default::default(), 100)
        .unwrap_or_default();
    let logged = entries
        .iter()
        .filter(|e| {
            matches!(&e.event, AuditEvent::ToolDecided { allowed: true,
                by: crate::protocol::audit::DecidedBy::Policy { rule }, .. } if rule == "task boundary")
        })
        .count();
    assert_eq!(logged, 4);
}

#[tokio::test]
async fn a_deny_rule_still_refuses_a_command_that_would_be_contained() {
    let (core, _agent, _audit) =
        started_with("full_access", crate::fakes::FakeSandbox::available()).await;
    let deny = json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
        {"tool": "Bash", "match": "rm", "action": "deny"},
        {"tool": "Bash", "match": "npm publish", "action": "ask"}]}}});
    ok(&core, deny).await;
    // The stricter project lowered the task; the person raises it again.
    ok(&core, set_access("full_access", &[])).await;
    let host = host(&core);
    let rm = crate::fakes::tool("Bash", json!({"command": "rm -rf build"}));
    assert!(matches!(
        host.before_tool(None, &rm).await,
        crate::agents::BeforeTool::Deny(_)
    ));
    let publish = crate::fakes::tool("Bash", json!({"command": "npm publish"}));
    assert!(matches!(
        host.before_tool(None, &publish).await,
        crate::agents::BeforeTool::Ask(_)
    ));
}

#[tokio::test]
async fn auto_decides_as_full_access_until_the_agent_says_it_runs_in_auto_mode() {
    let rules = json!({"rules": [
        {"tool": "Bash", "match": "git push", "action": "deny"},
        {"tool": "Edit", "match": "src/a.rs", "action": "ask"},
    ]});
    let lines = decided(Some("auto"), rules).await;
    insta::assert_snapshot!(lines.join("\n"), @r#"
    Read {"file_path":"src/a.rs"}: runs
    Read {"file_path":"/etc/passwd"}: runs
    Edit {"file_path":"src/a.rs"}: asks
    Bash {"command":"git status"}: runs
    Bash {"command":"npm test"}: runs
    Bash {"command":"git push"}: refused
    WebFetch {"url":"https://docs.rs/serde"}: runs
    "#);
}

#[tokio::test]
async fn in_auto_mode_claudes_check_decides_commands_and_ovra_keeps_its_rules() {
    let (core, _audit) = running("auto").await;
    let rules = json!({"method": "policy.set", "params": {"project": "p1", "policy": {
        "rules": [{"tool": "Bash", "match": "rm -rf", "action": "deny"}]}}});
    ok(&core, rules).await;
    // A stricter project lowered the task; the person raises it again.
    ok(&core, set_access("auto", &[])).await;
    let host = host(&core);
    host.auto_mode(true);
    let before = |tool: &str, input: serde_json::Value| {
        let host = host.clone();
        let request = crate::fakes::tool(tool, input);
        async move { host.before_tool(None, &request).await }
    };
    // Commands Full access would ask about go to Claude's own check: the
    // hook neither allows nor asks.
    for command in ["git push origin main", "gh pr list", "cd .. && ls"] {
        assert!(
            matches!(
                before("Bash", json!({ "command": command })).await,
                crate::agents::BeforeTool::Proceed
            ),
            "{command}"
        );
    }
    // The person's deny rules still refuse.
    assert!(matches!(
        before("Bash", json!({"command": "rm -rf build"})).await,
        crate::agents::BeforeTool::Deny(_)
    ));
    // If Claude asks Ovra anyway, nothing runs unasked: the person decides.
    let mut rx = core.subscribe();
    let asking = host.clone();
    let request = crate::fakes::tool("Bash", json!({"command": "gh pr list"}));
    let answer = tokio::spawn(async move { asking.ask(request, None, None).await });
    loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            let deny = json!({"method": "permissions.answer",
                "params": {"id": r.id.0, "decision": "deny"}});
            ok(&core, deny).await;
            break;
        }
    }
    let answer = answer.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(answer.decision, Decision::Deny);
    // A key file, the agent's own settings and instructions are Claude's
    // to decide, as in Claude Code alone (ADR 0032, amendment 2026-12-08).
    for (tool, path) in [
        ("Read", "/home/me/.ssh/id_rsa"),
        ("Read", ".env"),
        ("Edit", "CLAUDE.md"),
        ("Edit", ".claude/settings.json"),
        ("Edit", "/home/me/.zshrc"),
    ] {
        assert_eq!(
            before(tool, json!({"file_path": path})).await,
            crate::agents::BeforeTool::Proceed,
            "{tool} {path}"
        );
    }
    // Ovra's own rules in the folder stay Ovra's: the person decides.
    let key = crate::fakes::tool("Edit", json!({"file_path": ".ovra/servers.json"}));
    assert!(matches!(
        before("Edit", json!({"file_path": ".ovra/servers.json"})).await,
        crate::agents::BeforeTool::Ask(_)
    ));
    let asking = host.clone();
    let answer = tokio::spawn(async move { asking.ask(key, None, None).await });
    loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            let deny = json!({"method": "permissions.answer",
                "params": {"id": r.id.0, "decision": "deny"}});
            ok(&core, deny).await;
            break;
        }
    }
    let answer = answer.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(answer.decision, Decision::Deny);
    let edit = json!({"file_path": "src/main.rs", "old_string": "a", "new_string": "b"});
    assert!(matches!(
        before("Edit", edit.clone()).await,
        crate::agents::BeforeTool::Ask(_)
    ));
    let edit = crate::fakes::tool("Edit", edit);
    assert_eq!(host.ask(edit, None, None).await.decision, Decision::Allow);
    // Another permission mode reported: Auto decides as Full access again.
    host.auto_mode(false);
    let request = crate::fakes::tool("Bash", json!({"command": "npm test"}));
    assert_eq!(
        host.ask(request, None, None).await.decision,
        Decision::Allow
    );
    // The person lowers the running task while Claude still runs in auto
    // mode: its classifier no longer decides, Ovra asks.
    host.auto_mode(true);
    ok(&core, set_access("edit_files", &[])).await;
    assert!(matches!(
        before("Bash", json!({"command": "gh pr list"})).await,
        crate::agents::BeforeTool::Ask(_)
    ));
}

#[tokio::test]
async fn only_auto_sessions_start_in_claudes_auto_mode() {
    let mut auto = Vec::new();
    for level in ["work_alone", "auto", "full_access", "bypass"] {
        let agent = Arc::new(ScriptedAgent::default());
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .agents(agent.clone())
            .build();
        project(&core).await;
        let mut begin = start("x");
        begin["params"]["access"] = json!(level);
        ok(&core, begin).await;
        let spec = super::lock_started(&agent, 0);
        auto.push((spec.outside_sandbox, spec.auto_mode));
    }
    // Full access reads as Auto (ADR 0032).
    assert_eq!(
        auto,
        [(false, false), (true, true), (true, true), (true, false)]
    );
}

#[tokio::test]
async fn edit_files_and_work_alone_read_as_auto_where_the_sandbox_is_off() {
    use crate::fakes::FakeSandbox;
    use crate::services::SandboxStatus;
    let off = || FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "off".into(),
        },
        ..FakeSandbox::available()
    };
    let mut launched = Vec::new();
    for (level, sandbox) in [
        ("ask_first", off()),
        ("edit_files", off()),
        ("work_alone", off()),
        ("edit_files", FakeSandbox::available()),
        ("work_alone", FakeSandbox::available()),
    ] {
        let (_core, agent, _audit) = started_with(level, sandbox).await;
        let spec = super::lock_started(&agent, 0);
        launched.push((spec.outside_sandbox, spec.auto_mode));
    }
    // Where a sandbox holds the agent the levels keep their own rules;
    // Ask first always does.
    assert_eq!(
        launched,
        [
            (false, false),
            (true, true),
            (true, true),
            (false, false),
            (false, false)
        ]
    );
}

#[tokio::test]
async fn in_auto_mode_reads_and_own_tools_never_ask_at_edit_files_or_full_access() {
    use crate::fakes::FakeSandbox;
    use crate::services::SandboxStatus;
    let off = || FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "off".into(),
        },
        ..FakeSandbox::available()
    };
    // Commands each level's own text rules asked about (2026-12-07).
    let commands = [
        "git log --since=2026-11-30 --no-merges --format='%h %ad %s' --date=short",
        "~/.claude/bin/redmine raw /issues.json assigned_to_id=me status_id=* limit=100",
        "~/.claude/bin/redmine raw /issues.json | python3 -c 'import json,sys; print(len(json.load(sys.stdin)))'",
    ];
    for level in ["edit_files", "work_alone", "full_access"] {
        let (core, _agent, _audit) = started_with(level, off()).await;
        let host = host(&core);
        host.auto_mode(true);
        for command in commands {
            let request = crate::fakes::tool("Bash", json!({ "command": command }));
            assert_eq!(
                host.before_tool(None, &request).await,
                crate::agents::BeforeTool::Proceed,
                "{level}: {command}"
            );
        }
        // Ovra keeps its exact path checks for its own rules.
        let key = crate::fakes::tool("Edit", json!({"file_path": ".ovra/servers.json"}));
        assert!(matches!(
            host.before_tool(None, &key).await,
            crate::agents::BeforeTool::Ask(_)
        ));
    }
}

#[tokio::test]
async fn a_new_run_decides_as_full_access_until_it_says_it_runs_in_auto_mode() {
    let (core, _audit) = running("auto").await;
    let mut rx = core.subscribe();
    host(&core).auto_mode(true);
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    ok(
        &core,
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "go on"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    // Still in auto mode, Ovra would put this to the person.
    let request = crate::fakes::tool("Bash", json!({"command": "npm test"}));
    assert_eq!(
        host(&core).ask(request, None, None).await.decision,
        Decision::Allow
    );
}

#[tokio::test]
async fn launched_in_auto_mode_the_hook_asks_about_files_before_the_agent_says_so() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("auto");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    // No first line named the mode: the classifier may still decide what
    // the hook lets through, so Ovra's path checks answer through the ask.
    let key = crate::fakes::tool("Read", json!({"file_path": "/home/me/.ssh/id_rsa"}));
    assert!(matches!(
        host(&core).before_tool(None, &key).await,
        crate::agents::BeforeTool::Ask(_)
    ));
    // Nor when it names another mode: the hook still asks.
    host(&core).auto_mode(false);
    assert!(matches!(
        host(&core).before_tool(None, &key).await,
        crate::agents::BeforeTool::Ask(_)
    ));
}

#[tokio::test]
async fn a_level_that_needs_another_launch_starts_the_agent_again_with_its_next_message() {
    let agent = Arc::new(ScriptedAgent::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .sandbox(Arc::new(crate::fakes::FakeSandbox::available()))
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("work_alone");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    let runs = || agent.started.lock().map(|s| s.len()).unwrap_or_default();
    // Raised after its turn ended: its finished work is left as it is.
    ok(&core, set_access("full_access", &[])).await;
    assert_eq!(runs(), 1);
    // Its next message starts it again in its own conversation, as the
    // new level runs: outside the sandbox, in Claude's auto mode.
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "go on"}});
    ok(&core, send).await;
    // Words sent while it starts again wait for the new run.
    let more = json!({"method": "agents.send", "params": {"session": "s1", "text": "and this"}});
    ok(&core, more).await;
    until(&mut rx, AgentStatus::Stopped).await;
    until(&mut rx, AgentStatus::Starting).await;
    until(&mut rx, AgentStatus::Idle).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert!(transcript(&core).await.iter().any(|m| matches!(
        m,
        AgentMessage::UserText { text, .. } if text == "and this"
    )));
    let again = super::lock_started(&agent, 1);
    assert!(again.outside_sandbox && again.auto_mode);
    assert!(again.resume.is_some());
    let note = crate::agents::relaunch::NOTE
        .lines()
        .next()
        .unwrap_or_default();
    assert!(again.prompt.contains(note), "{}", again.prompt);
    assert!(again.prompt.contains("go on"), "{}", again.prompt);
    // A level that runs the same way changes nothing more.
    ok(&core, set_access("auto", &[])).await;
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "more"}});
    ok(&core, send).await;
    let stopping = core
        .sessions()
        .find(&crate::protocol::agents::SessionId("s1".into()), |s| {
            s.stopping()
        });
    assert_eq!(stopping.ok(), Some(false));
    assert_eq!(runs(), 2);
}

/// The answer that raised the level reaches a turn that still runs: it
/// waits for the turn's end and starts the agent again, never the old
/// launch (transcript review 2026-12-08: a worker told "Applied: Full
/// access" tried again in its old sandbox and failed).
#[tokio::test(start_paused = true)]
async fn words_sent_during_a_turn_wait_for_its_end_when_the_new_level_needs_another_launch() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![
        Step::Wait(60_000),
        Step::Say("done"),
    ]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .sandbox(Arc::new(crate::fakes::FakeSandbox::available()))
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("work_alone");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Working).await;
    ok(&core, set_access("auto", &[])).await;
    let applied = json!({"method": "agents.send", "params": {"session": "s1",
        "text": "Applied: This task's access: Auto."}});
    ok(&core, applied).await;
    let s1 = crate::protocol::agents::SessionId("s1".into());
    let queue = core
        .sessions()
        .find(&s1, |s| s.info().queue)
        .unwrap_or_default();
    assert_eq!(
        queue.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
        ["Applied: This task's access: Auto."]
    );
    until(&mut rx, AgentStatus::Stopped).await;
    until(&mut rx, AgentStatus::Starting).await;
    until(&mut rx, AgentStatus::Idle).await;
    let runs = agent.started.lock().map(|s| s.len()).unwrap_or_default();
    assert_eq!(runs, 2);
    let again = super::lock_started(&agent, 1);
    assert!(again.outside_sandbox && again.auto_mode);
    assert!(
        again.prompt.contains("Applied: This task's access: Auto."),
        "{}",
        again.prompt
    );
}

/// News on the board (an answer passed on from the person's card) while
/// the turn runs stays on the board, and the turn's end starts the agent
/// again to take it.
#[tokio::test(start_paused = true)]
async fn board_news_during_a_turn_waits_for_the_relaunch_its_new_level_needs() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![
        Step::Wait(60_000),
        Step::Say("done"),
    ]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .sandbox(Arc::new(crate::fakes::FakeSandbox::available()))
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("work_alone");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Working).await;
    ok(&core, set_access("auto", &[])).await;
    let s1 = crate::protocol::agents::SessionId("s1".into());
    let sent = crate::agents::requests::send(&core.agents_ctx(), s1.clone(), Vec::new());
    assert!(sent.is_ok());
    assert_eq!(agent.started.lock().map(|s| s.len()).unwrap_or_default(), 1);
    until(&mut rx, AgentStatus::Stopped).await;
    until(&mut rx, AgentStatus::Starting).await;
    until(&mut rx, AgentStatus::Idle).await;
    let again = super::lock_started(&agent, 1);
    assert!(again.outside_sandbox && again.auto_mode);
    let note = crate::agents::relaunch::NOTE
        .lines()
        .next()
        .unwrap_or_default();
    assert!(again.prompt.contains(note), "{}", again.prompt);
}

#[tokio::test]
async fn a_lowered_level_holds_at_once_in_a_run_still_in_auto_mode() {
    // Lowered from Full access where a sandbox works: the run keeps its
    // launch outside the sandbox until it starts again, but Edit files
    // decides its commands meanwhile, not Claude's classifier.
    let (core, _agent, _audit) =
        started_with("full_access", crate::fakes::FakeSandbox::available()).await;
    let host = host(&core);
    host.auto_mode(true);
    let command = crate::fakes::tool("Bash", json!({"command": "npm install left-pad"}));
    assert!(!matches!(
        host.before_tool(None, &command).await,
        crate::agents::BeforeTool::Ask(_)
    ));
    ok(&core, set_access("edit_files", &[])).await;
    assert!(matches!(
        host.before_tool(None, &command).await,
        crate::agents::BeforeTool::Ask(_)
    ));
}

#[tokio::test]
async fn an_agent_that_cannot_start_again_keeps_the_message_and_says_why() {
    let agent = Arc::new(ScriptedAgent::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .sandbox(Arc::new(crate::fakes::FakeSandbox::available()))
        .build();
    project(&core).await;
    ok(
        &core,
        json!({"method": "agents.save_account", "params": {"account": {
            "id": "", "name": "Work", "config_dir": crate::test_path!("/home/me/.claude-work")}}}),
    )
    .await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("work_alone");
    begin["params"]["account"] = json!("account-1");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(&core, set_access("full_access", &[])).await;
    // Its conversation lives in an account that is gone.
    ok(
        &core,
        json!({"method": "agents.remove_account", "params": {"id": "account-1"}}),
    )
    .await;
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "go on"}});
    ok(&core, send).await;
    let said = loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Message {
                message: AgentMessage::Error { message },
                ..
            })) => break message,
            Some(_) => {}
            None => panic!("core closed"),
        }
    };
    assert!(said.contains("account was removed"), "{said}");
    let queue = core
        .sessions()
        .find(&crate::protocol::agents::SessionId("s1".into()), |s| {
            s.info().queue
        })
        .unwrap_or_default();
    assert_eq!(
        queue.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
        ["go on"]
    );
    assert_eq!(agent.started.lock().map(|s| s.len()).unwrap_or_default(), 1);
}

#[tokio::test]
async fn nobody_else_starts_a_session_while_its_relaunch_does() {
    let agent = Arc::new(ScriptedAgent::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .sandbox(Arc::new(crate::fakes::FakeSandbox::available()))
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!("work_alone");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(&core, set_access("full_access", &[])).await;
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "go on"}});
    ok(&core, send).await;
    until(&mut rx, AgentStatus::Stopped).await;
    // The person's Continue meanwhile: refused, never a second process.
    let resume = json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "hello"}});
    assert!(super::call(&core, resume).await.is_err());
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(agent.started.lock().map(|s| s.len()).unwrap_or_default(), 2);
}

#[tokio::test]
async fn a_relaunch_stop_that_fails_keeps_the_words_for_the_persons_continue() {
    let (core, _audit) = running("work_alone").await;
    let session = crate::protocol::agents::SessionId("s1".into());
    let _ = core.sessions().find(&session, |s| {
        s.relaunch().set_with(vec![
            (crate::agents::relaunch::NOTE.into(), MessageFrom::Ovra),
            ("go on".into(), MessageFrom::Person),
        ]);
    });
    host(&core).status(AgentStatus::Failed {
        message: "it crashed".into(),
    });
    let queue = core
        .sessions()
        .find(&session, |s| s.info().queue)
        .unwrap_or_default();
    assert_eq!(
        queue.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
        ["go on"]
    );
}

#[tokio::test]
async fn a_clone_into_a_known_projects_folder_steps_its_tasks_down() {
    // The project is already at Ask first; its task was set to Auto by hand.
    let (core, audit) = running("auto").await;
    let id = ProjectId("p1".into());
    let strict = crate::protocol::policy::Policy::default();
    let store = core.project_store();
    assert!(store.set_policy(&id, &strict).is_ok());
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    let added = core.add_cloned(root).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(added.id, id);
    assert!(store.policy(&id).is_ok_and(|p| p == strict));
    assert_eq!(
        levels_changed(&audit)
            .last()
            .map(|(s, _, l)| (s.as_str(), *l)),
        Some(("s1", AccessLevel::AskFirst))
    );
}
