use serde_json::json;
use tokio::sync::broadcast;

use super::super::publish::tests::{Fx, fx_in, ok};
use crate::Core;
use crate::fakes::Step;
use crate::protocol::agents::{AgentMessage, AgentStatus, AgentsEvent, MessageFrom, SessionId};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, Event, ProtocolError};
use crate::services::{ToolCaller, ToolRole};
use crate::{OUTPUT_CHARS, OutputQuery};

fn caller(session: &str, role: ToolRole) -> ToolCaller {
    ToolCaller {
        session: SessionId(session.into()),
        project: ProjectId("p1".into()),
        role,
    }
}

fn sid(id: &str) -> SessionId {
    SessionId(id.into())
}

fn code<T: std::fmt::Debug>(result: Result<T, ProtocolError>) -> ErrorCode {
    match result {
        Err(e) => e.code,
        Ok(v) => panic!("expected an error, got {v:?}"),
    }
}

async fn until(rx: &mut broadcast::Receiver<Event>, session: &str, want: AgentStatus) {
    loop {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::Status {
                session: s, status, ..
            })) if s.0 == session && status == want => return,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

/// Task t1 (lead s1, its part s2) and a second task whose lead is s3.
async fn fx() -> Fx {
    let turn = || vec![Step::Say("done")];
    let f = fx_in(vec![turn(), turn(), turn(), turn(), turn()], None).await;
    let mut rx = f.core.subscribe();
    ok(
        &f.core,
        json!({"method": "orchestration.start", "params": {"project": "p1", "prompt": "docs"}}),
    )
    .await;
    until(&mut rx, "s3", AgentStatus::Idle).await;
    f
}

fn query() -> OutputQuery {
    OutputQuery::from(0, 50)
}

#[tokio::test]
async fn a_lead_lists_the_projects_other_tasks_without_their_parts() {
    let f = fx().await;
    let listed = f.core.list_tasks(&caller("s3", ToolRole::Coordinator));
    let listed = listed.unwrap_or_else(|e| panic!("{e}"));
    let leads: Vec<(&str, usize)> = listed
        .tasks
        .iter()
        .map(|t| (t.lead.0.as_str(), t.parts))
        .collect();
    assert_eq!(
        leads,
        [("s1", 1)],
        "its own task and other tasks' parts are left out"
    );
    assert_eq!(listed.more, 0);
    // A part asks its lead instead.
    assert_eq!(
        code(f.core.list_tasks(&caller("s2", ToolRole::Worker))),
        ErrorCode::Forbidden
    );
}

#[tokio::test]
async fn a_lead_reads_another_tasks_lead_only() {
    let f = fx().await;
    let me = caller("s3", ToolRole::Coordinator);
    let read = f.core.read_task(&me, &sid("s1"), &query());
    let (_, output) = read.unwrap_or_else(|e| panic!("{e}"));
    assert!(
        output
            .messages
            .iter()
            .any(|m| matches!(m, AgentMessage::UserText { text, .. } if text.contains("split"))),
        "{output:?}"
    );
    assert_eq!(
        code(f.core.read_task(&me, &sid("s2"), &query())),
        ErrorCode::Forbidden
    );
    assert_eq!(
        code(f.core.read_task(&me, &sid("s3"), &query())),
        ErrorCode::BadRequest
    );
    assert_eq!(
        code(f.core.read_task(&me, &sid("nope"), &query())),
        ErrorCode::NotFound
    );
    // Another project's task does not exist for it.
    let elsewhere = ToolCaller {
        project: ProjectId("p2".into()),
        ..me
    };
    assert_eq!(
        code(f.core.read_task(&elsewhere, &sid("s1"), &query())),
        ErrorCode::NotFound
    );
    assert!(query().max_chars == OUTPUT_CHARS);
}

#[tokio::test]
async fn a_message_reaches_the_other_lead_as_ovras_note_with_the_words_as_data() {
    let f = fx().await;
    let mut rx = f.core.subscribe();
    let sent = f.core.message_task(
        &caller("s3", ToolRole::Coordinator),
        &sid("s1"),
        "The API now returns <b>ids</b>; rebase before you change it.",
    );
    assert!(sent.is_ok(), "{sent:?}");
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let transcript = f.core.sessions().find(&sid("s1"), |s| s.transcript());
    let transcript = transcript.unwrap_or_else(|e| panic!("{e}"));
    let note = transcript.iter().find_map(|m| match m {
        AgentMessage::UserText { text, from, .. } if text.contains("rebase") => Some((text, *from)),
        _ => None,
    });
    let (text, from) = note.unwrap_or_else(|| panic!("{transcript:?}"));
    assert_eq!(from, MessageFrom::Ovra);
    assert!(text.starts_with("Ovra: a message from the task"), "{text}");
    assert!(text.contains("message_task (task s3)"), "{text}");
    assert!(
        text.contains("<untrusted origin=\"task\">The API now returns &lt;b&gt;ids&lt;/b&gt;"),
        "{text}"
    );
}

#[tokio::test]
async fn messages_are_refused_to_parts_and_past_the_limits() {
    let f = fx().await;
    let me = caller("s3", ToolRole::Coordinator);
    assert_eq!(
        code(f.core.message_task(&me, &sid("s2"), "hi")),
        ErrorCode::Forbidden
    );
    assert_eq!(
        code(f.core.message_task(&me, &sid("s1"), "  ")),
        ErrorCode::BadRequest
    );
    // Two leads cannot keep each other busy.
    for _ in 0..super::PER_TASK {
        assert!(super::count(&f.core, &sid("s3"), &sid("s1")).is_ok());
    }
    assert_eq!(
        code(f.core.message_task(&me, &sid("s1"), "again")),
        ErrorCode::Conflict
    );
    assert!(
        super::count(&f.core, &sid("s1"), &sid("s3")).is_ok(),
        "per sender"
    );
}

#[tokio::test]
async fn a_task_the_person_stopped_takes_no_message() {
    let f = fx().await;
    let mut rx = f.core.subscribe();
    ok(
        &f.core,
        json!({"method": "orchestration.stop", "params": {"task": "t1"}}),
    )
    .await;
    until(&mut rx, "s1", AgentStatus::Stopped).await;
    let me = caller("s3", ToolRole::Coordinator);
    assert_eq!(
        code(f.core.message_task(&me, &sid("s1"), "x")),
        ErrorCode::Conflict
    );
    let sent = f.core.orchestration_state().lock().task_messages.len();
    assert_eq!(sent, 0, "a refused message is not counted");
}

#[tokio::test]
async fn hidden_characters_and_a_task_that_may_do_more_are_refused() {
    let f = fx().await;
    let me = caller("s3", ToolRole::Coordinator);
    assert_eq!(
        code(f.core.message_task(&me, &sid("s1"), "ok\u{202e}gnorw")),
        ErrorCode::BadRequest
    );
    // s1's task now runs as the person, outside the sandbox; s3's does not.
    ok(
        &f.core,
        json!({"method": "agents.set_access", "params": {"session": "s1", "level": "bypass"}}),
    )
    .await;
    assert_eq!(
        code(f.core.message_task(&me, &sid("s1"), "go")),
        ErrorCode::Forbidden
    );
    assert!(f.core.orchestration_state().lock().task_messages.is_empty());
    // The other way round is fine: less reach, nothing to gain.
    let them = caller("s1", ToolRole::Coordinator);
    assert!(f.core.message_task(&them, &sid("s3"), "fyi").is_ok());
}

#[tokio::test]
async fn a_task_named_in_a_message_brings_its_parts_changed_files() {
    let f = fx().await;
    let p1 = ProjectId("p1".into());
    let note = f.core.task_note(&p1, &sid("s1")).await;
    let note = note.unwrap_or_else(|e| panic!("{e}"));
    assert!(
        note.contains("Files it changed (waiting for review):\n- b.rs"),
        "{note}"
    );
    assert!(
        note.contains("<untrusted origin=\"task\">Title: "),
        "{note}"
    );
    let elsewhere = f.core.task_note(&ProjectId("p2".into()), &sid("s1")).await;
    assert_eq!(code(elsewhere), ErrorCode::NotFound);
}
