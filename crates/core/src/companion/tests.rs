use std::sync::Arc;

use serde_json::json;

use super::{allows, shows};
use crate::Core;
use crate::fakes::{MemoryAudit, MemoryProjects, ScriptedAgent, Step};
use crate::protocol::agents::{
    Activity, AgentStatus, AgentsEvent, AgentsRequest, AgentsResponse, SessionId, ToolCall,
    ToolKind,
};
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::board::{Author, BoardEntry, BoardEvent, EntryBody, EntryId};
use crate::protocol::ext::ExtEvent;
use crate::protocol::fs::FsEvent;
use crate::protocol::orchestration::TaskId;
use crate::protocol::permissions::PermissionsResponse;
use crate::protocol::projects::{CloneId, CloneStage, ProjectId, ProjectsEvent};
use crate::protocol::review::{ReviewEvent, ReviewId};
use crate::protocol::{ErrorCode, Event, Request, Response};
use crate::services::AuditLog;

fn request(value: serde_json::Value) -> Request {
    serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{value}: {e}"))
}

#[test]
fn a_phone_reads_answers_replies_and_stops_but_changes_nothing_else() {
    let s = json!({"session": "s1"});
    let p = json!({"project": "p1"});
    let allowed = [
        json!({"method": "info.get"}),
        json!({"method": "projects.list"}),
        // What the window shows, so the phone shows the same.
        json!({"method": "projects.shown"}),
        json!({"method": "agents.list", "params": p}),
        json!({"method": "agents.transcript", "params": s}),
        json!({"method": "agents.capacity", "params": p}),
        json!({"method": "agents.limit"}),
        json!({"method": "agents.send", "params": {"session": "s1", "text": "go on"}}),
        json!({"method": "agents.queue", "params": {"session": "s1", "text": "then this"}}),
        json!({"method": "agents.unqueue", "params": {"session": "s1", "id": 1}}),
        json!({"method": "agents.interrupt", "params": s}),
        json!({"method": "agents.stop", "params": s}),
        json!({"method": "permissions.pending"}),
        json!({"method": "permissions.answer", "params": {"id": "r1", "decision": "allow"}}),
        json!({"method": "permissions.answer", "params": {"id": "r1", "decision": "deny", "message": "no"}}),
        json!({"method": "orchestration.list", "params": p}),
        json!({"method": "review.list", "params": p}),
        json!({"method": "power.get"}),
        json!({"method": "power.set_mode", "params": {"mode": "always"}}),
        // Questions that wait: read the board, answer as the person.
        json!({"method": "board.list", "params": {"task": "t1"}}),
        json!({"method": "board.answer", "params": {"task": "t1", "question": "b1", "text": "Keep"}}),
        // Changing an answer Ovra or the person gave, as the desktop words it.
        json!({"method": "board.post", "params": {"task": "t1", "text": "Changed my answer to b1 (\"Keep?\"): Drop"}}),
        // Keep, its Undo and a plan's approval (ADR 0032, item 20).
        json!({"method": "review.approve", "params": {"id": "v1", "commit": null, "fingerprint": "f"}}),
        json!({"method": "review.undo_keep", "params": {"id": "v1"}}),
        json!({"method": "agents.approve_plan", "params": s}),
        // The Coordinator's conversation, which starts tasks (item 19).
        json!({"method": "coordinator.history", "params": p}),
        json!({"method": "coordinator.read", "params": p}),
        json!({"method": "coordinator.stop", "params": p}),
        json!({"method": "coordinator.send", "params": {"project": "p1", "text": "x"}}),
        json!({"method": "coordinator.start", "params": {"project": "p1", "reply_to": 1}}),
        json!({"method": "coordinator.not_now", "params": {"project": "p1", "reply_to": 1}}),
        // Since 2026-12-07: Discard and its Undo, "Always allow" (never
        // for a key, `checked`), how much the Coordinator decides, and
        // what an agent asked for on its board (orchestration/tests/phone.rs).
        json!({"method": "review.reject", "params": {"id": "v1"}}),
        json!({"method": "review.undo_reject", "params": {"id": "v1"}}),
        json!({"method": "permissions.answer", "params": {"id": "r1", "decision": "allow", "always": true}}),
        json!({"method": "coordinator.set_decides", "params": {"project": "p1", "decides": "alone"}}),
        json!({"method": "agents.set_access", "params": {"session": "s1", "level": "work_alone"}}),
        json!({"method": "agents.grant", "params": {"session": "s1", "path": "/d"}}),
        json!({"method": "agents.revoke", "params": {"session": "s1", "path": "/d"}}),
        json!({"method": "agents.agree", "params": {"session": "s1", "item": {"key": "push_branch"}}}),
        json!({"method": "agents.set_limit", "params": {"limit": 4}}),
        json!({"method": "browser.allow_site", "params": {"session": "s1", "site": {"host": "docs.rs"}}}),
    ];
    for value in allowed {
        assert!(allows(&request(value.clone())), "{value} should be allowed");
    }
    let refused = [
        // The computer's crash reports stay on the computer.
        json!({"method": "info.crash"}),
        json!({"method": "info.dismiss_crash"}),
        json!({"method": "info.window_error", "params": {"text": "x"}}),
        // Only the person at the computer switches its sandbox.
        json!({"method": "setup.sandbox", "params": {"on": false}}),
        // The computer's folders stay on the computer.
        json!({"method": "projects.folders", "params": {}}),
        // Saved answers change what every rule of the project means.
        json!({"method": "permissions.answer", "params": {
            "id": "r1", "decision": "allow", "saved_answers": true}}),
        json!({"method": "permissions.answer", "params": {
            "id": "r1", "decision": "allow", "always": true, "saved_answers": true}}),
        // The agent's browser itself is the computer's.
        json!({"method": "browser.open", "params": {"session": "s1", "url": "https://docs.rs"}}),
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "x"}}),
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "x"}}),
        // The computer's own conversations and terminals stay there.
        json!({"method": "agents.from_terminal", "params": {"project": "p1"}}),
        json!({"method": "agents.take_from_terminal", "params": {"project": "p1", "id": "c-1"}}),
        json!({"method": "agents.continue_in_terminal", "params": {
            "session": "s1", "size": {"cols": 80, "rows": 24}}}),
        // Side questions have no place in the phone's task view yet.
        json!({"method": "agents.aside", "params": {"session": "s1", "question": "x"}}),
        json!({"method": "agents.send", "params": {"session": "s1", "text": "go on",
            "context": [{"kind": "terminal", "title": "zsh", "text": "x", "confirmed": true}]}}),
        json!({"method": "agents.send", "params": {"session": "s1", "text": "go on",
            "context": [{"kind": "file", "path": ".env", "confirmed": true}]}}),
        json!({"method": "agents.queue", "params": {"session": "s1", "text": "then",
            "context": [{"kind": "file", "path": ".env", "confirmed": true}]}}),
        json!({"method": "projects.add", "params": {"root": "/"}}),
        // Only the window says what it shows.
        json!({"method": "projects.set_shown", "params": {"shown": {"projects": [], "hidden": []}}}),
        json!({"method": "projects.create", "params": {"parent": "/", "name": "x"}}),
        json!({"method": "projects.trust", "params": {"id": "p1", "trusted": true}}),
        json!({"method": "fs.read_file", "params": {"project": "p1", "path": "a"}}),
        json!({"method": "terminals.open", "params": {"project": "p1", "size": {"cols": 80, "rows": 24}}}),
        json!({"method": "policy.get", "params": p}),
        json!({"method": "secrets.list", "params": p}),
        json!({"method": "netproxy.get_allowlist", "params": p}),
        json!({"method": "review.diff", "params": {"id": "v1", "path": "a"}}),
        json!({"method": "review.file", "params": {"id": "v1", "path": "a"}}),
        // A commit and protected files stay on the computer.
        json!({"method": "review.approve", "params": {"id": "v1", "commit": "msg"}}),
        json!({"method": "review.approve", "params": {
            "id": "v1", "commit": null, "include_protected": true}}),
        json!({"method": "review.run_check", "params": {"id": "v1"}}),
        json!({"method": "review.warnings", "params": {"id": "v1"}}),
        // A key is called fine at the computer, by its warning.
        json!({"method": "review.key_fine", "params": {"id": "v1", "path": "a", "line": 1}}),
        json!({"method": "review.update", "params": {"id": "v1"}}),
        // Who keeps changes is chosen on the computer.
        json!({"method": "review.auto_keep"}),
        json!({"method": "review.set_auto_keep", "params": {"on": true}}),
        json!({"method": "orchestration.start", "params": {"project": "p1", "prompt": "x"}}),
        json!({"method": "audit.list", "params": p}),
        json!({"method": "schedules.list", "params": p}),
        // Commands run on the computer only.
        json!({"method": "shell.run", "params": {"session": "s1", "command": "ls"}}),
        json!({"method": "shell.list", "params": {"session": "s1"}}),
        json!({"method": "schedules.run_now", "params": {"id": "sc1"}}),
        json!({"method": "schedules.set_enabled", "params": {"enabled": true}}),
        // Tasks start through the Coordinator, with plain text only.
        json!({"method": "orchestration.start", "params": {"project": "p1", "prompt": "x",
            "from_coordinator": true}}),
        json!({"method": "coordinator.send", "params": {"project": "p1", "text": "x",
            "context": [{"kind": "file", "path": ".env", "confirmed": true}]}}),
        json!({"method": "coordinator.start_over", "params": p}),
        json!({"method": "coordinator.undo_start_over", "params": {"project": "p1", "id": 1}}),
        // Other notes and the 30-minute rule stay on the computer.
        json!({"method": "board.post", "params": {"task": "t1", "text": "x"}}),
        json!({"method": "board.set_take_recommended", "params": {"on": true}}),
        // The week and its look back are read and acted on at the computer.
        json!({"method": "stats.week", "params": {"project": "p1", "days": 7}}),
        json!({"method": "stats.look_back", "params": p}),
        json!({"method": "stats.allow", "params": {"project": "p1", "command": "just check"}}),
        // The simulator runs on the computer, for the person there.
        json!({"method": "simulator.status", "params": {}}),
        json!({"method": "simulator.boot", "params": {"device": "A1B2C3D4-0000-4000-8000-000000000001"}}),
        json!({"method": "simulator.input", "params": {"device": "A1B2C3D4-0000-4000-8000-000000000001",
            "input": {"kind": "home"}}}),
        json!({"method": "simulator.install_axe", "params": {}}),
        // Extensions are added, switched and read at the computer (ADR 0031).
        json!({"method": "ext.list", "params": p}),
        json!({"method": "ext.inspect", "params": {"folder": "/x"}}),
        json!({"method": "ext.add", "params": {"folder": "/x", "hash": "h"}}),
        json!({"method": "ext.set", "params": {"id": "acme.x", "on": true}}),
        json!({"method": "ext.set_unsandboxed", "params": {"id": "acme.x", "on": true}}),
        json!({"method": "ext.remove", "params": {"id": "acme.x"}}),
        // The computer's limits and its simulators are the computer's.
        json!({"method": "computer.set", "params": {"devices": 3}}),
        json!({"method": "computer.clean_device", "params": {"device": "A1B2C3D4-0000-4000-8000-000000000001"}}),
        json!({"method": "computer.idle_devices_off"}),
        // The phone has no editor; grammars are fetched for the computer's.
        json!({"method": "grammars.get", "params": {"file": "swift/tree-sitter-swift.wasm"}}),
    ];
    for value in refused {
        assert!(
            !allows(&request(value.clone())),
            "{value} should be refused"
        );
    }
}

#[test]
fn a_phone_gets_status_and_approvals_but_no_files_or_streamed_text() {
    let status = Event::from(AgentsEvent::Status {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        status: AgentStatus::Working,
        since_ms: None,
        activity: None,
        access: None,
    });
    assert!(shows(&status));
    // The Coordinator's conversation, which the phone writes.
    assert!(shows(&Event::from(
        crate::protocol::coordinator::CoordinatorEvent::Message {
            project: ProjectId("p1".into()),
            entry: None,
            removed: None,
            unread: 0,
            answering: Vec::new(),
        }
    )));
    // What a working session is doing: one line, without the call's input.
    assert!(shows(&Event::from(AgentsEvent::Activity {
        session: SessionId("s1".into()),
        activity: Some(Box::new(Activity {
            name: "Edit".into(),
            call: ToolCall {
                kind: ToolKind::Edit,
                paths: vec!["src/a.rs".into()],
                ..ToolCall::default()
            },
        })),
    })));
    assert!(!shows(&Event::from(AgentsEvent::TextDelta {
        session: SessionId("s1".into()),
        text: "secret".into(),
        seq: 1,
        start: true,
    })));
    // A phone hears of a review request by push and re-reads on review.changed.
    assert!(!shows(&Event::Review(ReviewEvent::Requested {
        project: ProjectId("p1".into()),
        id: ReviewId("r1".into()),
    })));
    assert!(!shows(&Event::from(FsEvent::GitChanged {
        project: ProjectId("p1".into()),
    })));
    assert!(!shows(&Event::from(ExtEvent::Changed)));
    // Of the projects events only what the window shows.
    assert!(!shows(&Event::Projects(ProjectsEvent::Changed {
        open: Vec::new()
    })));
    assert!(!shows(&Event::Projects(ProjectsEvent::CloneProgress {
        id: CloneId(1),
        stage: CloneStage::Receiving,
        percent: 5,
    })));
    // Board entries, so the phone lists the questions that wait.
    assert!(shows(&Event::Board(BoardEvent::Changed {
        project: ProjectId("p1".into()),
        task: TaskId("t1".into()),
        entry: BoardEntry {
            id: EntryId("b1".into()),
            author: Author::Coordinator,
            body: EntryBody::Note { text: "x".into() },
            at_ms: None,
        },
        open_for_person: Vec::new(),
    })));
}

#[tokio::test]
async fn a_phone_reads_what_the_window_shows_and_hears_when_it_changes() {
    let core = Core::new("test");
    let phone = core.connect_phone("Pixel");
    let window = core.connect();
    let read = || phone.handle(request(json!({"method": "projects.shown"})));
    let before = read().await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        serde_json::to_value(before).ok(),
        Some(json!({"type": "projects.shown", "data": null}))
    );
    let mut rx = core.subscribe();
    let shown = json!({"projects": ["p2", "p1"], "hidden": ["s3"]});
    window
        .handle(request(
            json!({"method": "projects.set_shown", "params": {"shown": shown}}),
        ))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let event = Core::next_event(&mut rx)
        .await
        .unwrap_or_else(|| panic!("core closed"));
    assert!(phone.shows(&event));
    assert_eq!(
        serde_json::to_value(&event).ok(),
        Some(json!({"type": "projects.shown", "data": shown}))
    );
    let after = read().await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        serde_json::to_value(after).ok(),
        Some(json!({"type": "projects.shown", "data": shown}))
    );
}

#[test]
fn a_phone_client_filters_events_and_a_window_client_does_not() {
    let core = Core::new("test");
    let text = Event::from(AgentsEvent::TextDelta {
        session: SessionId("s1".into()),
        text: "x".into(),
        seq: 1,
        start: true,
    });
    assert!(!core.connect_phone("Pixel").shows(&text));
    assert!(core.connect().shows(&text));
}

#[tokio::test]
async fn a_window_hears_text_as_written_only_of_the_sessions_it_watches() {
    let core = Core::new("test");
    let window = core.connect();
    let delta = |session: &str, start: bool| {
        Event::from(AgentsEvent::TextDelta {
            session: SessionId(session.into()),
            text: "x".into(),
            seq: 2,
            start,
        })
    };
    // Until it says which, it hears all.
    assert!(window.shows(&delta("s2", false)));
    let watch = Request::Agents(AgentsRequest::WatchText {
        sessions: vec![SessionId("s1".into())],
    });
    assert_eq!(
        window.handle(watch).await,
        Ok(Response::Agents(AgentsResponse::WatchText(Vec::new())))
    );
    assert!(window.shows(&delta("s1", false)));
    assert!(!window.shows(&delta("s2", false)));
    // The first piece says the agent is writing.
    assert!(window.shows(&delta("s2", true)));
    // Another window keeps hearing all.
    assert!(core.connect().shows(&delta("s2", false)));
}

/// A core whose agent asks to run `ls` in project `p1`, and a phone
/// "Pixel"; returns once the request waits. A phone may not add projects.
async fn waiting() -> (Core, crate::Client, Arc<MemoryAudit>) {
    let log = Arc::new(MemoryAudit::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Use {
            tool: "Bash",
            input: json!({"command": "ls"}),
        }]])))
        .audit(log.clone())
        .build();
    let phone = core.connect_phone("Pixel");
    let add = request(
        json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
    );
    let refused = phone.handle(add.clone()).await.err().map(|e| e.code);
    assert_eq!(refused, Some(ErrorCode::Forbidden));
    core.handle(add).await.unwrap_or_else(|e| panic!("{e}"));
    let mut rx = core.subscribe();
    core.handle(request(json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "x"}})))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Status {
                status: AgentStatus::WaitingForApproval,
                ..
            })) => break,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    (core, phone, log)
}

/// Waits until the log has a tool decision and returns who made it.
async fn decided_by(log: &MemoryAudit) -> DecidedBy {
    loop {
        let decided = log
            .list(&ProjectId("p1".into()), Default::default(), 100)
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .find_map(|entry| match entry.event {
                AuditEvent::ToolDecided { by, .. } => Some(by),
                _ => None,
            });
        if let Some(by) = decided {
            return by;
        }
        tokio::task::yield_now().await;
    }
}

fn pixel() -> DecidedBy {
    DecidedBy::Phone {
        device: "Pixel".into(),
    }
}

#[tokio::test]
async fn a_phone_answers_and_its_answers_are_recorded_as_its_own() {
    let (_core, phone, log) = waiting().await;
    let id = match phone
        .handle(request(json!({"method": "permissions.pending"})))
        .await
    {
        Ok(Response::Permissions(PermissionsResponse::Pending(p))) => p[0].id.0.clone(),
        other => panic!("unexpected {other:?}"),
    };
    // Turning saved answers on is the computer's.
    let saved = request(json!({"method": "permissions.answer", "params": {
        "id": id, "decision": "allow", "always": true, "saved_answers": true}}));
    assert_eq!(
        phone.handle(saved).await.err().map(|e| e.code),
        Some(ErrorCode::Forbidden)
    );
    phone
        .handle(request(
            json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}}),
        ))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decided_by(&log).await, pixel());
}

/// "Always allow" from a phone adds the request's own rule as the phone's,
/// and never a key's (ADR 0014, amendment 2026-12-07).
#[tokio::test]
async fn a_phone_always_allows_a_command_but_never_a_key() {
    use crate::agents::AgentHost;
    use crate::protocol::agents::{SandboxNetwork, SandboxReport};
    use crate::protocol::permissions::PermissionsEvent;

    let log = Arc::new(MemoryAudit::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]])))
        .audit(log.clone())
        .build();
    let root = crate::test_path!("/w");
    for value in [
        json!({"method": "projects.add", "params": {"root": root}}),
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "x"}}),
    ] {
        core.handle(request(value))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let host = AgentHost::new(
        SessionId("s1".into()),
        ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    );
    host.sandboxed(Some(SandboxReport {
        name: "test".into(),
        network: SandboxNetwork::Proxy,
        gaps: Vec::new(),
    }));
    let phone = core.connect_phone("Pixel");
    let mut rx = core.subscribe();
    for (tool, input, allowed) in [
        ("UseKey", json!({"key": "github"}), false),
        ("Bash", json!({"command": "npm test"}), true),
    ] {
        let asking = host.clone();
        let call = crate::fakes::tool(tool, input);
        let answered = tokio::spawn(async move { asking.ask(call, None, None).await });
        let id = loop {
            // The key's request, put back below, is announced again.
            if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
                Core::next_event(&mut rx).await
                && r.tool == tool
            {
                // A key's own request is the proxy's; the refusal does
                // not depend on the rule it offers.
                assert!(!allowed || r.always.is_some(), "{tool} offers no rule");
                break r.id.0;
            }
        };
        let always = request(json!({"method": "permissions.answer", "params": {
            "id": id, "decision": "allow", "always": true}}));
        let result = phone.handle(always).await;
        if allowed {
            result.unwrap_or_else(|e| panic!("{e}"));
            answered.await.unwrap_or_else(|e| panic!("{e}"));
        } else {
            assert_eq!(result.err().map(|e| e.code), Some(ErrorCode::Forbidden));
            // Past the early check too: the request taken is checked again,
            // put back and still pending, with no rule added.
            let direct = crate::policy::answer_always(
                &core,
                &crate::protocol::permissions::PermissionId(id.clone()),
                crate::protocol::permissions::PermissionAnswer::allow(),
                false,
                false,
                pixel(),
            );
            assert_eq!(direct.err().map(|e| e.code), Some(ErrorCode::Forbidden));
            assert!(
                core.sessions()
                    .permissions
                    .pending()
                    .iter()
                    .any(|r| r.id.0 == id)
            );
            answered.abort();
        }
    }
    let added: Vec<_> = log
        .list(&ProjectId("p1".into()), Default::default(), 100)
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .filter_map(|e| match e.event {
            AuditEvent::RuleAdded { rule, by } => Some((rule.tool, by)),
            _ => None,
        })
        .collect();
    assert_eq!(added, [("Bash".to_owned(), pixel())]);
}

#[tokio::test]
async fn what_a_phone_interrupt_refuses_is_recorded_as_the_phones() {
    let (_core, phone, log) = waiting().await;
    phone
        .handle(request(
            json!({"method": "agents.interrupt", "params": {"session": "s1"}}),
        ))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(decided_by(&log).await, pixel());
}

#[test]
fn a_phone_task_runs_at_bypass_only_with_the_switch_and_never_above_the_machine() {
    use super::capped;
    use crate::protocol::policy::AccessLevel::{AskFirst, Auto, Bypass};
    let core = |mode: &str, phone: bool| {
        let projects = Arc::new(MemoryProjects::default());
        let mut settings = crate::protocol::agents::AgentSettings::default();
        settings.access_switches.phone_access = phone;
        crate::services::ProjectStore::set_agent_settings(projects.as_ref(), settings)
            .unwrap_or_else(|e| panic!("{e}"));
        Core::builder(mode).projects(projects).build()
    };
    let here = core("test", false);
    assert_eq!(capped(&here, Bypass), Auto);
    assert_eq!(capped(&here, Auto), Auto);
    assert_eq!(capped(&here, AskFirst), AskFirst);
    assert_eq!(capped(&core("test", true), Bypass), Bypass);
    let remote = core("remote", true);
    assert_eq!(capped(&remote, Bypass), Auto);
    assert_eq!(capped(&remote, Auto), Auto);
}

#[test]
fn a_phone_may_ask_a_task_to_ask_more_never_less() {
    use super::lower;
    use crate::protocol::policy::AccessLevel::*;
    assert_eq!(lower(Auto, None), Auto);
    assert_eq!(lower(Auto, Some(AskFirst)), AskFirst);
    assert_eq!(lower(Auto, Some(WorkAlone)), WorkAlone);
    assert_eq!(lower(Auto, Some(Bypass)), Auto);
    assert_eq!(lower(EditFiles, Some(Auto)), EditFiles);
}
