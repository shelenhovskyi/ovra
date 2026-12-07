use std::sync::Arc;

use ovra_core::fakes::FakeCodeRunner;

use super::*;

fn server() -> IdeServer {
    IdeServer::new()
}

#[test]
fn find_api_gives_one_python_line_per_matching_tool() {
    let found = crate::code::find_api(&server(), ToolRole::Worker, "logs");
    let line = found
        .lines()
        .find(|l| l.starts_with("logs_read("))
        .unwrap_or_else(|| panic!("{found}"));
    assert_eq!(
        line,
        "logs_read(*, filter: str = None, grep: str = None, level: \"debug\"|\"info\"|\"warning\"|\"error\" = None, \
         limit: int = None, since: int = None, source: str = None, wait_ms: int = None)  \
         # Your task's log (servers, page consoles, long runs, devices), newest last"
    );
    assert!(
        found
            .lines()
            .any(|l| l.starts_with("server_logs(*, id: str, ")),
        "{found}"
    );
    let words = crate::code::find_api(&server(), ToolRole::Worker, "browser click");
    assert!(
        words.lines().any(|l| l.starts_with("browser_click(")),
        "{words}"
    );
    // secret() comes with browser_type, and only with it.
    let typing = crate::code::find_api(&server(), ToolRole::Worker, "browser type");
    assert!(typing.lines().any(|l| l.starts_with("secret(")), "{typing}");
    let clicks = crate::code::find_api(&server(), ToolRole::Worker, "click element");
    assert!(
        !clicks.lines().any(|l| l.starts_with("secret(")),
        "{clicks}"
    );
    // Tools a script cannot call are never offered.
    for missing in ["push", "term_open", "run_code", "ask"] {
        let all = crate::code::find_api(&server(), ToolRole::Worker, missing);
        assert!(
            !all.lines().any(|l| l.starts_with(&format!("{missing}("))),
            "{missing}: {all}"
        );
    }
    let none = crate::code::find_api(&server(), ToolRole::Worker, "zebra");
    assert!(none.starts_with("No tool matches. Groups: "), "{none}");
}

#[tokio::test]
async fn run_code_passes_its_calls_to_the_tools_and_answers_as_json() {
    let runner = Arc::new(FakeCodeRunner::default());
    let core = Core::builder("test").code(runner.clone()).build();
    let call = |code: &str| {
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "run_code", "arguments": {"code": code}}})
    };
    let reply = server()
        .handle(
            core.clone(),
            caller(ToolRole::Worker),
            call("print hi\nserver_list {}"),
        )
        .await;
    let text = reply
        .as_ref()
        .and_then(|r| r["result"]["content"][0]["text"].as_str())
        .unwrap_or("");
    let answer: Value = serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"));
    // The caller has no session here, so each call is refused.
    assert!(
        answer["error"]
            .as_str()
            .is_some_and(|e| e.starts_with("ToolError: ")),
        "{answer}"
    );
    assert_eq!(answer["printed"], "hi\n");
    let runs = runner.runs.lock().map(|r| r.clone()).unwrap_or_default();
    let functions = &runs[0].1;
    assert!(functions.iter().any(|f| f == "browser_click"));
    assert!(functions.iter().any(|f| f == "find_api"));
    assert!(!functions.iter().any(|f| f == "push" || f == "run_code"));
    assert!(functions.iter().any(|f| f == "run_long"));

    // A coordinator has no code tools.
    let lead = server()
        .handle(core, caller(ToolRole::Coordinator), call("server_list {}"))
        .await;
    let lead_text = lead
        .as_ref()
        .and_then(|r| r["result"]["content"][0]["text"].as_str())
        .unwrap_or("");
    assert_eq!(lead_text, "unknown tool: run_code");
}
