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

/// The data limit holds where the kernel counts mappings against it.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_worker_that_dies_ends_only_its_script() {
    let host = Host(Mutex::default());
    // Deeper than the native stack allows in many nested lists would be
    // slow to build; a huge allocation over the memory limit does it.
    let mut small = LIMITS;
    small.memory = 64 * 1024 * 1024;
    let outcome = runner()
        .run("x = 'a' * (512 * 1024 * 1024)\nlen(x)", &[], small, &host)
        .await;
    assert!(outcome.result.is_err(), "{:?}", outcome.result);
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
