use serde_json::{Value, json};

use crate::message::{Answer, Start};
use crate::worker;

fn start(code: &str, functions: &[&str]) -> Start {
    Start {
        code: code.to_owned(),
        functions: functions.iter().map(|s| (*s).to_owned()).collect(),
        time_ms: 2_000,
        calls: 50,
        memory: 512 * 1024 * 1024,
    }
}

/// Runs `code`; every call answers `answer(name, arguments)`. Returns the
/// result and the calls made.
fn run(
    start: &Start,
    answer: impl Fn(&str, &Value) -> Answer,
) -> (Result<Value, String>, String, Vec<(String, Value)>) {
    let mut calls = Vec::new();
    let mut ask = |name: &str, arguments: Value| {
        let reply = answer(name, &arguments);
        calls.push((name.to_owned(), arguments));
        reply
    };
    let done = worker::run(start, &mut ask);
    (done.result, done.printed, calls)
}

#[test]
fn a_script_calls_tools_filters_and_returns_a_summary() {
    let code = r#"
hits = []
for page in range(3):
    rows = browser_network(page=page, only="errors")
    for r in rows:
        if r["status"] >= 500:
            hits.append(r["url"])
print("pages", 3)
{"errors": len(hits), "first": hits[:2]}
"#;
    let (result, printed, calls) = run(&start(code, &["browser_network"]), |_, args| {
        let page = args["page"].as_i64().unwrap_or(0);
        Answer::Value(json!([
            {"url": format!("/{page}/a"), "status": 200},
            {"url": format!("/{page}/b"), "status": 503},
        ]))
    });
    assert_eq!(result, Ok(json!({"errors": 3, "first": ["/0/b", "/1/b"]})));
    assert_eq!(printed, "pages 3\n");
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[1].1, json!({"page": 1, "only": "errors"}));
}

#[test]
fn positional_arguments_are_refused_before_the_host() {
    let (result, _, calls) = run(&start("logs_read(5, \"x\")", &["logs_read"]), |_, _| {
        Answer::Value(Value::Null)
    });
    let error = result.err().unwrap_or_default();
    assert!(
        error.contains("TypeError") && error.contains("keyword"),
        "{error}"
    );
    assert!(calls.is_empty());
}

#[test]
fn a_failed_call_raises_and_can_be_caught() {
    let code =
        "try:\n    db_query(sql='x')\n    r = 'no'\nexcept Exception as e:\n    r = str(e)\nr";
    let (result, _, _) = run(&start(code, &["db_query"]), |_, _| {
        Answer::Error("no such table".to_owned())
    });
    assert_eq!(result, Ok(json!("ToolError: no such table")));
}

#[test]
fn files_environment_and_modules_are_refused() {
    for code in [
        "open('/etc/passwd').read()",
        "import os\nos.environ",
        "import os\nos.listdir('/')",
    ] {
        let (result, _, calls) = run(&start(code, &[]), |_, _| Answer::Value(Value::Null));
        let error = result.expect_err(code);
        assert!(
            error.contains("PermissionError") || error.contains("Error"),
            "{code}: {error}"
        );
        assert!(calls.is_empty());
    }
    for code in ["import socket", "import subprocess"] {
        let (result, _, _) = run(&start(code, &[]), |_, _| Answer::Value(Value::Null));
        assert!(
            result
                .as_ref()
                .is_err_and(|e| e.contains("ModuleNotFoundError")),
            "{code}: {result:?}"
        );
    }
}

#[test]
fn a_function_not_given_is_a_name_error() {
    let (result, _, calls) = run(&start("push(branch='main')", &["logs_read"]), |_, _| {
        Answer::Value(Value::Null)
    });
    assert!(
        result.as_ref().is_err_and(|e| e.contains("NameError")),
        "{result:?} {calls:?}"
    );
}

#[test]
fn an_endless_loop_stops_at_the_time_limit() {
    let mut limited = start("while True:\n    pass", &[]);
    limited.time_ms = 50;
    let (result, _, _) = run(&limited, |_, _| Answer::Value(Value::Null));
    assert!(result.is_err_and(|e| e.contains("TimeoutError")));
}

#[test]
fn more_calls_than_the_limit_stop_the_script() {
    let mut limited = start("for i in range(10):\n    logs_read()", &["logs_read"]);
    limited.calls = 3;
    let (result, _, calls) = run(&limited, |_, _| Answer::Value(Value::Null));
    assert!(result.is_err_and(|e| e.contains("more than 3 tool calls")));
    assert_eq!(calls.len(), 3);
}

#[test]
fn a_syntax_error_comes_back_as_text() {
    let (result, _, _) = run(&start("def (:", &[]), |_, _| Answer::Value(Value::Null));
    assert!(result.is_err_and(|e| e.contains("SyntaxError")));
}

#[test]
fn scripts_run_in_this_binary_s_own_workers_on_every_os() {
    // On macOS and Windows too (owner 2026-12-07), not only where the
    // worker confines itself.
    assert!(format!("{:?}", crate::runner()).starts_with("MontyRunner"));
}
