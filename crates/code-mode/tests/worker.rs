//! The runner against a real worker process.

use std::path::PathBuf;
use std::sync::Mutex;

use ovra_code_mode::MontyRunner;
use ovra_core::services::{BoxFuture, CodeHost, CodeLimits, CodeRunner};
use serde_json::{Value, json};

struct Host(Mutex<Vec<String>>);

impl CodeHost for Host {
    fn call<'a>(&'a self, name: &'a str, arguments: Value) -> BoxFuture<'a, Result<Value, String>> {
        if let Ok(mut calls) = self.0.lock() {
            calls.push(name.to_owned());
        }
        Box::pin(async move { Ok(json!({"echo": arguments})) })
    }
}

fn runner() -> MontyRunner {
    MontyRunner::new(
        PathBuf::from(env!("CARGO_BIN_EXE_ovra-code-worker")),
        Vec::new(),
    )
}

const LIMITS: CodeLimits = CodeLimits {
    time: std::time::Duration::from_secs(5),
    calls: 20,
    memory: 512 * 1024 * 1024,
};

#[tokio::test]
async fn a_worker_runs_a_script_and_its_calls_reach_the_host() {
    let host = Host(Mutex::default());
    let functions = vec!["browser_click".to_owned()];
    let outcome = runner()
        .run(
            "r = browser_click(ref='e1')\nprint('ok')\nr['echo']['ref']",
            &functions,
            LIMITS,
            &host,
        )
        .await;
    assert_eq!(outcome.result, Ok(json!("e1")));
    assert_eq!(outcome.printed, "ok\n");
    assert_eq!(host.0.lock().map(|c| c.len()).unwrap_or(0), 1);
}

/// Every OS holds the worker's memory its own way (`src/memory.rs`).
#[tokio::test]
async fn a_worker_that_dies_ends_only_its_script() {
    let host = Host(Mutex::default());
    // Deeper than the native stack allows in many nested lists would be
    // slow to build; a huge allocation over the memory limit does it.
    let mut small = LIMITS;
    small.memory = 64 * 1024 * 1024;
    let outcome = runner()
        // Kept alive, so a limit that does not hold ends in a timeout.
        .run(
            "x = 'a' * (512 * 1024 * 1024)\nwhile True: pass",
            &[],
            small,
            &host,
        )
        .await;
    let error = outcome.result.expect_err("the script went over its memory");
    assert!(
        error.starts_with("the script stopped unexpectedly") || error.contains("MemoryError"),
        "{error}"
    );
}

#[tokio::test]
async fn a_result_too_long_to_read_ends_the_script() {
    let host = Host(Mutex::default());
    let outcome = runner()
        .run("'a' * (5 * 1024 * 1024)", &[], LIMITS, &host)
        .await;
    let error = outcome.result.err().unwrap_or_default();
    assert!(error.contains("over 4 MiB"), "{error}");
}

/// Answers the filter script's `rows()`.
struct Rows(Value);

impl CodeHost for Rows {
    fn call<'a>(&'a self, _: &'a str, _: Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

#[tokio::test]
async fn a_filter_condition_keeps_its_rows_and_names_its_failure() {
    let rows = Rows(json!([
        {"n": 1, "method": "GET", "url": "/api/a", "status": 500},
        {"n": 2, "method": "GET", "url": "/b", "status": 404},
        {"n": 3, "method": "POST", "url": "/api/c", "status": null}
    ]));
    let fields = ["n", "method", "url", "status", "error"];
    let run = |condition: &str| {
        let script = ovra_core::filter_script(condition, &fields).unwrap_or_else(|e| panic!("{e}"));
        let rows = &rows;
        async move {
            runner()
                .run(&script, &["rows".to_owned()], LIMITS, rows)
                .await
                .result
        }
    };
    // Row 3 has no status: the comparison fails there and leaves it out.
    let kept = run("status >= 400 and '/api' in url")
        .await
        .unwrap_or_default();
    assert_eq!(kept[0], json!([true, false, false]));
    assert!(
        kept[1].as_str().is_some_and(|e| e.contains("NoneType")),
        "{kept}"
    );
    let typo = run("staus > 1").await.unwrap_or_default();
    assert_eq!(typo[0], json!([false, false, false]));
    assert!(
        typo[1].as_str().is_some_and(|e| e.contains("staus")),
        "{typo}"
    );
}

/// Answers an extension's Python tool the way the core would, saying
/// which function was called with what.
struct Tool;

impl CodeHost for Tool {
    fn call<'a>(&'a self, name: &'a str, arguments: Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            match name {
                "ovra_inputs" => Ok(json!({"limit": 2, "q": "err"})),
                "ovra_read_file" => Ok(json!(format!("read {}", arguments["path"]))),
                "ovra_logs" => Ok(json!([arguments])),
                _ => Err(format!("{name} is not here")),
            }
        })
    }
}

#[tokio::test]
async fn an_extension_s_python_tool_gets_plain_functions_and_its_inputs() {
    let tool: ovra_core::ext::AgentTool = serde_json::from_value(json!({
        "name": "t", "description": "d", "python": "t.py", "uses": ["read_files", "logs"],
        "inputs": [{"name": "limit", "type": "number"}, {"name": "q"}]
    }))
    .unwrap_or_else(|e| panic!("{e}"));
    let (functions, mut script) = ovra_core::ext::python_preamble(&tool);
    script.push_str("[read_file('a.txt'), logs(grep=q, limit=limit * 10), limit + 1]\n");
    let outcome = runner().run(&script, &functions, LIMITS, &Tool).await;
    assert_eq!(
        outcome.result,
        Ok(json!([
            "read \"a.txt\"",
            [{"source": null, "level": null, "grep": "err", "limit": 20}],
            3
        ]))
    );
    // A function its `uses` does not name is not there.
    let mut script = ovra_core::ext::python_preamble(&tool).1;
    script.push_str("http_get('https://example.com')\n");
    let outcome = runner().run(&script, &functions, LIMITS, &Tool).await;
    let error = outcome.result.err().unwrap_or_default();
    assert!(error.contains("http_get"), "{error}");
}
