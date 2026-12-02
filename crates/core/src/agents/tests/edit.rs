//! `agents.edit`: the agent rewrites the lines selected in the editor.

use super::*;
use crate::fakes::MemorySecrets;
use crate::protocol::agents::AgentsResponse;
use crate::protocol::context::ContextWarning;

async fn edit_core() -> (Core, Arc<ScriptedAgent>) {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .secrets(Arc::new(MemorySecrets::default()))
        .build();
    project(&core).await;
    (core, agent)
}

fn edit(path: &str, text: &str, lines: (u32, u32), confirmed: bool) -> serde_json::Value {
    json!({"method": "agents.edit", "params": {
        "project": "p1", "path": path, "text": text, "from_line": lines.0,
        "to_line": lines.1, "ask": "  shout  ", "confirmed": confirmed}})
}

async fn answer(core: &Core, request: serde_json::Value) -> AgentsResponse {
    match ok(core, request).await {
        Response::Agents(response) => response,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn the_agent_answers_new_lines_once_without_tools_or_a_session() {
    let (core, agent) = edit_core().await;
    let text = "fn a() {}\nlet x = 1;\nlet y = 2;\n";
    let got = answer(&core, edit("src/a.rs", text, (2, 3), false)).await;
    assert_eq!(
        got,
        AgentsResponse::Edited {
            text: "LET X = 1;\nLET Y = 2;".into()
        }
    );
    let asked = agent.asked_once.lock().expect("lock").clone();
    assert_eq!(asked.len(), 1);
    let spec = &asked[0];
    assert!(spec.tools.is_none() && spec.servers.is_empty() && !spec.trusted);
    assert!(spec.sandbox.work_dir_read_only);
    insta::assert_snapshot!(spec.prompt);
    assert!(sessions(&core).await.is_empty());
    assert!(agent.started.lock().expect("lock").is_empty());
}

#[tokio::test]
async fn a_secret_looking_file_waits_for_send_anyway() {
    let (core, agent) = edit_core().await;
    let got = answer(&core, edit(".env", "A=1", (1, 1), false)).await;
    assert_eq!(
        got,
        AgentsResponse::EditNeedsInclude {
            warning: ContextWarning::SecretFile
        }
    );
    let token = "x\nkey = ghp_0123456789abcdefghijABCDEFGHIJ012345\n";
    let got = answer(&core, edit("src/a.rs", token, (1, 1), false)).await;
    assert_eq!(
        got,
        AgentsResponse::EditNeedsInclude {
            warning: ContextWarning::SecretText
        }
    );
    assert!(agent.asked_once.lock().expect("lock").is_empty());
    let got = answer(&core, edit(".env", "A=1", (1, 1), true)).await;
    assert_eq!(got, AgentsResponse::Edited { text: "A=1".into() });
}

#[tokio::test]
async fn bad_lines_paths_and_requests_are_refused() {
    let (core, agent) = edit_core().await;
    assert_eq!(
        code(&core, edit("a.rs", "a\nb", (2, 3), false)).await,
        ErrorCode::BadRequest
    );
    assert_eq!(
        code(&core, edit("a.rs", "a", (0, 1), false)).await,
        ErrorCode::BadRequest
    );
    assert_eq!(
        code(&core, edit("../a.rs", "a", (1, 1), false)).await,
        ErrorCode::Forbidden
    );
    let blank = json!({"method": "agents.edit", "params": {
        "project": "p1", "path": "a.rs", "text": "a", "from_line": 1, "to_line": 1, "ask": " \n"}});
    assert_eq!(code(&core, blank).await, ErrorCode::BadRequest);
    let other = json!({"method": "agents.edit", "params": {
        "project": "p9", "path": "a.rs", "text": "a", "from_line": 1, "to_line": 1, "ask": "x"}});
    assert_eq!(code(&core, other).await, ErrorCode::NotFound);
    assert!(agent.asked_once.lock().expect("lock").is_empty());
}
