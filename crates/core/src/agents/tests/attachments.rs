//! The person's attachments in Ovra's data folder (`docs/specs/attachments.md`):
//! a session of their project reads them unasked at every level and its
//! sandbox shows them read-only; another project's, a change, or a path
//! that leaves the folder still asks.

use super::*;
use crate::fakes::{FakeSandbox, MemoryAttachments};
use crate::protocol::projects::ProjectId;
use crate::services::Attachments as _;

async fn started(level: &str, policy: serde_json::Value) -> (Core, Arc<ScriptedAgent>) {
    let agent = Arc::new(ScriptedAgent::default());
    let attachments = Arc::new(MemoryAttachments::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(agent.clone())
        .attachments(attachments.clone())
        .sandbox(Arc::new(FakeSandbox::available()))
        .data_dir(std::path::PathBuf::from(crate::test_path!("/data")))
        .build();
    project(&core).await;
    let shot = crate::path::RelPath::parse("shot.png").unwrap_or_else(|e| panic!("{e}"));
    attachments
        .create(&ProjectId("p1".into()), &shot, b"PNG")
        .unwrap_or_else(|e| panic!("{e}"));
    let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": policy}});
    ok(&core, set).await;
    let mut rx = core.subscribe();
    let mut begin = start("x");
    begin["params"]["access"] = json!(level);
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    let host = host(&core);
    host.sandboxed(Some(crate::protocol::agents::SandboxReport {
        name: "bubblewrap".into(),
        network: crate::protocol::agents::SandboxNetwork::Proxy,
        gaps: Vec::new(),
    }));
    host.status(AgentStatus::Working);
    (core, agent)
}

fn in_attachments(rest: &str) -> String {
    format!("{}/{rest}", MemoryAttachments::ROOT)
}

/// What becomes of `tool` with `input` asked about: it runs, is refused,
/// or asks the person (who says no).
async fn outcome(core: &Core, tool: &str, input: serde_json::Value) -> &'static str {
    use crate::protocol::permissions::Decision;
    let mut rx = core.subscribe();
    let asking = host(core);
    let request = crate::fakes::tool(tool, input);
    let mut answer = tokio::spawn(async move { asking.ask(request, None, None).await });
    loop {
        tokio::select! {
            answer = &mut answer => {
                let answer = answer.unwrap_or_else(|e| panic!("{e}"));
                return match answer.decision {
                    Decision::Allow => "runs",
                    Decision::Deny => "refused",
                };
            }
            event = Core::next_event(&mut rx) => {
                if let Some(Event::Permissions(PermissionsEvent::Requested(r))) = event {
                    let deny = json!({"method": "permissions.answer",
                        "params": {"id": r.id.0, "decision": "deny"}});
                    ok(core, deny).await;
                    let _ = (&mut answer).await;
                    return "asks";
                }
            }
        }
    }
}

#[tokio::test]
async fn a_task_reads_its_projects_attachments_unasked_and_nothing_more() {
    for level in ["ask_first", "auto"] {
        let (core, agent) = started(level, json!({"rules": []})).await;
        let mut lines = Vec::new();
        for (tool, path) in [
            ("Read", in_attachments("p1/shot.png")),
            ("Grep", in_attachments("p1")),
            ("Read", in_attachments("p2/shot.png")),
            ("Read", in_attachments("p1/../p2/shot.png")),
            ("Read", in_attachments("p1/missing.png")),
            ("Edit", in_attachments("p1/shot.png")),
        ] {
            let input = if tool == "Grep" {
                json!({ "pattern": "x", "path": path })
            } else {
                json!({ "file_path": path })
            };
            let rest = path.trim_start_matches(MemoryAttachments::ROOT);
            lines.push(format!(
                "{tool} {rest}: {}",
                outcome(&core, tool, input).await
            ));
        }
        assert_eq!(
            lines,
            [
                "Read /p1/shot.png: runs",
                "Grep /p1: runs",
                "Read /p2/shot.png: asks",
                "Read /p1/../p2/shot.png: asks",
                "Read /p1/missing.png: asks",
                "Edit /p1/shot.png: asks",
            ],
            "{level}"
        );
        // Its sandbox shows its own project's folder alone.
        let spec = agent
            .started
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[0]
            .clone();
        assert!(
            spec.sandbox
                .read
                .contains(&std::path::Path::new(MemoryAttachments::ROOT).join("p1")),
            "{:?}",
            spec.sandbox.read
        );
    }
}

#[tokio::test]
async fn the_persons_deny_rule_still_refuses_a_read_of_an_attachment() {
    let rules = json!({"rules": [{"tool": "Read", "action": "deny"}]});
    let (core, _) = started("auto", rules).await;
    let read = json!({ "file_path": in_attachments("p1/shot.png") });
    assert_eq!(outcome(&core, "Read", read).await, "refused");
}

#[tokio::test]
async fn the_persons_ask_rule_still_asks_before_a_read_of_an_attachment() {
    let rules = json!({"rules": [{"tool": "Read", "action": "ask"}]});
    let (core, _) = started("auto", rules).await;
    let read = json!({ "file_path": in_attachments("p1/shot.png") });
    assert_eq!(outcome(&core, "Read", read).await, "asks");
}
