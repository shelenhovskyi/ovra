//! `ovra-daemon --stdio` as the laptop's `ssh` runs it (ADR 0016).

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn a_remote_core_says_hello_answers_and_stops_when_its_client_goes() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_ovra-daemon"))
        .arg("--stdio")
        .arg("--data-dir")
        .arg(data.path())
        .env("RUST_LOG", "warn")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    let mut input = child.stdin.take().unwrap_or_else(|| panic!("no stdin"));
    let mut output = BufReader::new(child.stdout.take().unwrap_or_else(|| panic!("no stdout")));
    let mut line = || {
        let mut text = String::new();
        output
            .read_line(&mut text)
            .unwrap_or_else(|e| panic!("{e}"));
        serde_json::from_str::<serde_json::Value>(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
    };
    // Events the core sends on its own (such as `info.backups`, after the
    // day's backup) may come between the lines this test waits for.
    let mut after_events = |want: &dyn Fn(&serde_json::Value) -> bool| loop {
        let next = line();
        if want(&next) {
            return next;
        }
        assert!(next.get("event").is_some(), "{next}");
    };

    let hello = after_events(&|_| true);
    assert_eq!(hello["hello"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(hello["hello"]["protocol"], 1);
    assert_eq!(hello["hello"]["os"], std::env::consts::OS);
    after_events(&|line| line["event"]["type"] == "info.ready");

    writeln!(input, r#"{{"id":1,"method":"projects.list"}}"#).unwrap_or_else(|e| panic!("{e}"));
    let answer = after_events(&|line| line.get("id").is_some());
    assert_eq!(answer["id"], 1);
    assert_eq!(answer["result"]["type"], "projects.list");
    // A remote machine never offers phone access.
    writeln!(input, r#"{{"id":2,"method":"remote.status"}}"#).unwrap_or_else(|e| panic!("{e}"));
    let answer = after_events(&|line| line.get("id").is_some());
    assert_eq!(answer["error"]["code"], "unavailable");

    drop(input);
    let status = child.wait().unwrap_or_else(|e| panic!("{e}"));
    assert!(status.success(), "{status}");
}
