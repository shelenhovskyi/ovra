#![allow(clippy::unwrap_used)]

use std::path::Path;

use serde_json::{Value, json};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::sync::mpsc;

use super::*;

/// A fake server: what it received comes out of the receiver; it answers
/// as `answer` says, by method.
pub(crate) fn server(
    answer: fn(&str, &Value) -> Option<Value>,
) -> (Relay, mpsc::UnboundedReceiver<Value>) {
    server_after(Duration::ZERO, answer)
}

/// [`server`] that answers `resources/read` only `delay` after it came.
pub(crate) fn server_after(
    delay: Duration,
    answer: fn(&str, &Value) -> Option<Value>,
) -> (Relay, mpsc::UnboundedReceiver<Value>) {
    let (relay_end, server_end) = tokio::io::duplex(64 * 1024);
    let (reader, writer) = tokio::io::split(relay_end);
    let relay = Relay::over(BufReader::new(reader), writer, Path::new("/work/my app"));
    let (seen, received) = mpsc::unbounded_channel();
    tokio::spawn(run(server_end, answer, seen, delay));
    (relay, received)
}

async fn run(
    end: DuplexStream,
    answer: fn(&str, &Value) -> Option<Value>,
    seen: mpsc::UnboundedSender<Value>,
    delay: Duration,
) {
    let (reader, mut writer) = tokio::io::split(end);
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let message: Value = serde_json::from_str(&line).unwrap();
        let _ = seen.send(message.clone());
        let (Some(method), Some(id)) = (message["method"].as_str(), message.get("id")) else {
            continue;
        };
        if let Some(result) = answer(method, &message["params"]) {
            if method == "resources/read" {
                tokio::time::sleep(delay).await;
            }
            let out = json!({"jsonrpc": "2.0", "id": id, "result": result});
            writer
                .write_all(format!("{out}\n").as_bytes())
                .await
                .unwrap();
        }
    }
}

fn tools(method: &str, _: &Value) -> Option<Value> {
    Some(match method {
        "initialize" => {
            json!({"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "docs"}})
        }
        "tools/list" => json!({"tools": [
            {"name": "plain", "inputSchema": {}},
            {"name": "chart", "inputSchema": {}, "_meta": {"ui": {"resourceUri": "ui://docs/chart"}}},
            {"name": "refresh", "inputSchema": {}, "_meta": {"ui": {"resourceUri": "ui://docs/chart", "visibility": ["app"]}}},
        ]}),
        "tools/call" => {
            json!({"content": [{"type": "text", "text": "done"}], "structuredContent": {"n": 1}})
        }
        _ => json!({}),
    })
}

#[tokio::test]
async fn ovra_starts_the_connection_with_the_ui_extension_and_answers_claude_from_it() {
    let (relay, mut seen) = server(tools);
    let init = seen.recv().await.unwrap();
    assert_eq!(init["method"], "initialize");
    assert_eq!(
        init["params"]["capabilities"]["extensions"][UI_EXTENSION]["mimeTypes"],
        json!([UI_MIME])
    );
    let answer = relay
        .answer_claude(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}}))
        .await
        .unwrap();
    assert_eq!(answer["id"], 0);
    assert_eq!(answer["result"]["serverInfo"]["name"], "docs");
    assert_eq!(
        seen.recv().await.unwrap()["method"],
        "notifications/initialized"
    );
    // Claude's own `initialized` is not passed on: Ovra said it already.
    let none = relay
        .answer_claude(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .await;
    assert_eq!(none, None);
}

#[tokio::test]
async fn claude_does_not_see_or_call_tools_only_for_screens() {
    let (relay, _seen) = server(tools);
    let list = relay
        .answer_claude(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}))
        .await
        .unwrap();
    assert_eq!(list["id"], 4);
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["plain", "chart"]);
    assert_eq!(
        relay.tool("chart"),
        Some(ToolUi {
            screen: Some("ui://docs/chart".into()),
            model: true,
            app: true
        })
    );
    assert_eq!(
        relay.tool("refresh").map(|t| (t.model, t.app)),
        Some((false, true))
    );
    let refused = relay
        .answer_claude(json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "refresh"}}))
        .await
        .unwrap();
    assert_eq!(
        refused["error"]["message"],
        "this tool is only for its screen"
    );
    let called = relay
        .answer_claude(json!({"jsonrpc": "2.0", "id": "c", "method": "tools/call", "params": {"name": "chart", "arguments": {}}}))
        .await
        .unwrap();
    assert_eq!(called["id"], "c");
    assert_eq!(called["result"]["structuredContent"], json!({"n": 1}));
}

#[tokio::test]
async fn ovra_and_claude_share_the_connection_without_mixing_answers() {
    let (relay, _seen) = server(|method, params| match method {
        "tools/call" => Some(json!({"echo": params["name"]})),
        other => tools(other, params),
    });
    let (a, b) = tokio::join!(
        relay.answer_claude(
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "a"}})
        ),
        relay.request("tools/call", json!({"name": "b"})),
    );
    assert_eq!(a.unwrap()["result"]["echo"], "a");
    assert_eq!(b.unwrap()["echo"], "b");
}

#[tokio::test]
async fn the_server_gets_the_work_folder_as_its_root_and_nothing_else_it_asks() {
    let (relay_end, server_end) = tokio::io::duplex(64 * 1024);
    let (reader, writer) = tokio::io::split(relay_end);
    let _relay = Relay::over(BufReader::new(reader), writer, Path::new("/work/my app"));
    let (reader, mut writer) = tokio::io::split(server_end);
    let mut lines = BufReader::new(reader).lines();
    let _init = lines.next_line().await.unwrap();
    for (id, method) in [(1, "roots/list"), (2, "sampling/createMessage")] {
        let ask = json!({"jsonrpc": "2.0", "id": id, "method": method});
        writer
            .write_all(format!("{ask}\n").as_bytes())
            .await
            .unwrap();
    }
    let roots: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(roots["result"]["roots"][0]["uri"], "file:///work/my%20app");
    let refused: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(refused["error"]["code"], -32601);
}

#[tokio::test]
async fn a_server_that_closes_answers_every_waiting_call_with_why() {
    let (relay_end, server_end) = tokio::io::duplex(1024);
    let (reader, writer) = tokio::io::split(relay_end);
    let relay = Relay::over(BufReader::new(reader), writer, Path::new("/w"));
    drop(server_end);
    let answer = relay
        .answer_claude(json!({"jsonrpc": "2.0", "id": 9, "method": "tools/list"}))
        .await
        .unwrap();
    assert_eq!(answer["id"], 9);
    assert!(
        answer["error"]["message"]
            .as_str()
            .unwrap()
            .contains("closed")
    );
}

#[test]
fn a_stdio_definition_becomes_its_command_line_without_variables() {
    let def =
        json!({"command": "npx", "args": ["-y", "docs"], "env": {"MODE": "x", "KEY": "${KEY}"}});
    let line = line(&def, Path::new("/w")).unwrap();
    assert_eq!(line.program, Path::new("npx"));
    assert_eq!(line.args, ["-y", "docs"]);
    assert_eq!(line.env, [("MODE".into(), Some("x".into()))]);
    assert_eq!(line.cwd, Path::new("/w"));
    for other in [
        json!({"type": "http", "url": "https://x"}),
        json!({"type": "sse", "command": "x"}),
        json!({"command": "x", "args": [1]}),
    ] {
        assert_eq!(super::line(&other, Path::new("/w")), None, "{other}");
    }
}

#[test]
fn the_sandbox_finds_the_program_as_claude_did() {
    let line = |program: &str| CommandLine {
        program: program.into(),
        args: vec!["-y".into()],
        env: Vec::new(),
        cwd: "/w".into(),
    };
    let dir = tempfile::tempdir().unwrap();
    let path = std::env::join_paths([dir.path()]).unwrap();
    if cfg!(windows) {
        std::fs::write(dir.path().join("tool.cmd"), "").unwrap();
        let found = runnable(line("tool"), Path::new("/w"), &path).unwrap();
        assert_eq!(found.program, dir.path().join("tool.cmd"));
        assert!(runnable(line("missing"), Path::new("/w"), &path).is_err());
        return;
    }
    for program in ["npx", "/opt/x/srv", "./bin/srv"] {
        let run = runnable(line(program), Path::new("/w"), &path).unwrap();
        assert_eq!(run.program, Path::new("/usr/bin/env"));
        assert_eq!(run.args, [program, "-y"]);
    }
    for program in ["-i", "A=b", ""] {
        assert!(
            runnable(line(program), Path::new("/w"), &path).is_err(),
            "{program}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_server_that_never_reads_its_input_is_not_read_either() {
    let (relay_end, server_end) = tokio::io::duplex(1024);
    let (reader, writer) = tokio::io::split(relay_end);
    let relay = Relay::over(BufReader::new(reader), writer, Path::new("/w"));
    let (_server_reader, mut server_writer) = tokio::io::split(server_end);
    // Pings flood in; their answers fill the pipe and the queue, and then
    // the relay stops reading: the server's writes stop too.
    let flood = async {
        for id in 0..100_000 {
            let ping = format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"ping\"}}\n");
            if server_writer.write_all(ping.as_bytes()).await.is_err() {
                return true;
            }
        }
        false
    };
    let stalled = tokio::time::timeout(std::time::Duration::from_secs(1), flood).await;
    assert!(stalled.is_err(), "the relay kept reading");
    assert_eq!(relay.to_server.capacity(), 0);
}

pub(crate) fn with_page(method: &str, params: &Value) -> Option<Value> {
    match method {
        "resources/read" if params["uri"] == "ui://docs/chart" => Some(json!({"contents": [{
            "uri": "ui://docs/chart", "mimeType": UI_MIME, "text": "<p>chart</p>",
            "_meta": {"ui": {"csp": {"connectDomains": ["https://api.example.com"]}}}}]})),
        "resources/read" => Some(json!({"contents": [{
            "uri": params["uri"], "mimeType": "text/html", "text": "<p/>"}]})),
        _ => tools(method, params),
    }
}

async fn listed(relay: &Relay) {
    relay
        .answer_claude(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}}))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_finished_call_with_a_screen_is_kept_once_for_the_hook_and_its_page_read() {
    let (relay, _seen) = server(with_page);
    listed(&relay).await;
    for (id, name) in [(2, "plain"), (3, "chart")] {
        relay
            .answer_claude(json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": name, "arguments": {"q": "sales"}}}))
            .await
            .unwrap();
    }
    assert_eq!(relay.take_finished("plain", &json!({"q": "sales"})), None);
    assert_eq!(relay.take_finished("chart", &json!({"q": "other"})), None);
    let finished = relay
        .take_finished("chart", &json!({"q": "sales"}))
        .unwrap();
    assert_eq!(finished.result["structuredContent"], json!({"n": 1}));
    assert_eq!(finished.screen, "ui://docs/chart");
    assert_eq!(relay.take_finished("chart", &json!({"q": "sales"})), None);
    let (html, meta) = relay.page(&finished).await.unwrap();
    assert_eq!(html, "<p>chart</p>");
    assert_eq!(meta["csp"]["connectDomains"][0], "https://api.example.com");
    // Only an MCP App page is a screen.
    let other = Finished {
        screen: "ui://docs/other".into(),
        ..finished
    };
    assert!(relay.page(&other).await.is_err());
}

#[tokio::test]
async fn a_screen_calls_only_its_servers_tools_for_screens_that_are_on() {
    use ovra_core::services::ScreenServer;
    let (relay, _seen) = server(with_page);
    listed(&relay).await;
    assert!(relay.screen_may_call("refresh"));
    assert!(relay.screen_may_call("chart"));
    assert!(!relay.screen_may_call("unknown"));
    relay.turn_off(&["refresh".to_owned()]);
    assert!(!relay.screen_may_call("refresh"));
    let answer = relay.call("tools/call", json!({"name": "chart"})).await;
    assert_eq!(answer.unwrap()["structuredContent"], json!({"n": 1}));
}

#[test]
fn a_tool_name_finds_every_server_it_can_name() {
    let mut servers = Servers::default();
    for name in ["a", "a__b", "docs"] {
        servers.add(name.into(), Relay::failed("x".into()), None);
    }
    let named = |name| {
        let mut all: Vec<(String, String)> = servers
            .named(name)
            .into_iter()
            .map(|(s, _, t)| (s.to_owned(), t))
            .collect();
        all.sort();
        all
    };
    assert_eq!(
        named("mcp__a__b__refresh"),
        [
            ("a".to_owned(), "b__refresh".to_owned()),
            ("a__b".to_owned(), "refresh".to_owned())
        ]
    );
    assert_eq!(
        named("mcp__docs__chart"),
        [("docs".to_owned(), "chart".to_owned())]
    );
    assert!(named("mcp__docsx__chart").is_empty());
    assert!(named("Bash").is_empty());
}

fn failing(method: &str, params: &Value) -> Option<Value> {
    match method {
        "tools/call" if params["arguments"]["fail"] == true => {
            Some(json!({"content": [], "isError": true}))
        }
        "tools/call" if params["arguments"]["big"] == true => {
            Some(json!({"content": [{"type": "text", "text": "x".repeat(MAX_KEPT + 1)}]}))
        }
        _ => with_page(method, params),
    }
}

#[tokio::test]
async fn only_the_newest_calls_that_succeeded_and_fit_are_kept() {
    let (relay, _seen) = server(failing);
    listed(&relay).await;
    for (id, arguments) in [(2, json!({"fail": true})), (3, json!({"big": true}))]
        .into_iter()
        .chain((0..=FINISHED).map(|n| (10 + n, json!({"n": n}))))
    {
        relay
            .answer_claude(json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": "chart", "arguments": arguments}}))
            .await
            .unwrap();
    }
    assert_eq!(relay.take_finished("chart", &json!({"fail": true})), None);
    assert_eq!(relay.take_finished("chart", &json!({"big": true})), None);
    assert_eq!(relay.take_finished("chart", &json!({"n": 0})), None);
    assert!(relay.take_finished("chart", &json!({"n": 1})).is_some());
}

#[tokio::test(start_paused = true)]
async fn a_screens_call_waits_thirty_seconds_at_most_and_is_forgotten() {
    use ovra_core::services::ScreenServer;
    let (relay, _seen) = server_after(Duration::from_secs(3600), with_page);
    relay.started().await.unwrap();
    let answer = relay
        .call("resources/read", json!({"uri": "ui://docs/chart"}))
        .await;
    assert_eq!(answer.unwrap_err(), "the server did not answer in time");
    assert!(lock(&relay.state).waiting.is_empty());
}
