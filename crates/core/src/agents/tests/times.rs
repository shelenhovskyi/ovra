//! "Waiting since": the core says when a request was asked and since when
//! a session has its status.

use super::*;

/// Later than any clock that is merely unset.
const RECENT_MS: u64 = 1_700_000_000_000;

#[tokio::test]
async fn a_request_and_a_status_say_since_when_they_wait() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Use {
        tool: "Bash",
        input: json!({"command": "ls"}),
    }]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("x")).await;
    let waiting = loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Status {
                status: AgentStatus::WaitingForApproval,
                since_ms,
                ..
            })) => break since_ms,
            Some(_) => {}
            None => panic!("core closed"),
        }
    };
    let info = &sessions(&core).await[0];
    // The event and the list agree, so a card needs no clock of its own.
    assert_eq!(info.status_since_ms, waiting);
    assert!(waiting.is_some_and(|ms| ms > RECENT_MS));
    assert!(info.started_ms <= info.status_since_ms && info.status_since_ms <= info.active_ms);

    let asked = match ok(&core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) => p[0].asked_ms,
        other => panic!("unexpected {other:?}"),
    };
    // Asked before the session showed as waiting for it.
    assert!(asked > RECENT_MS && Some(asked) <= waiting);
}

#[test]
fn times_from_before_they_were_kept_read_as_unknown() {
    let request = json!({"id": "perm1", "session": "s1", "project": "p1", "tool": "Bash",
        "input": {}, "title": null});
    let request: crate::protocol::permissions::PermissionRequest =
        serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(request.asked_ms, 0);
    let status = json!({"type": "agents.status", "data": {
        "session": "s1", "project": "p1", "status": {"state": "idle"}}});
    let status: AgentsEvent = serde_json::from_value(status).unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(status, AgentsEvent::Status { since_ms: None, .. }));
}
