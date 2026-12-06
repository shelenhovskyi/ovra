//! Tools agents get from extensions (`ext::agent_side`, ADR 0031
//! amendment 2026-12-06).

use super::*;
use crate::fakes::{FakeExtensions, FakeLongRuns};
use crate::protocol::ext::ExtResponse;
use crate::protocol::projects::ProjectId;
use crate::services::ProjectStore;

const PICKED: &str = crate::test_path!("/picked/firebase");
const PICKED_2: &str = crate::test_path!("/picked/firebase-2");

fn manifest(program: &str) -> serde_json::Value {
    json!({
        "id": "acme.firebase", "name": "Firebase", "version": "1",
        "agent_tools": [{
            "name": "emulator_logs",
            "description": "Reads the emulators' log.",
            "run": { "program": program, "args": ["-n", "${lines}", "${ext}/x.log"] },
            "inputs": [{ "name": "lines", "type": "number", "default": "20" }],
            "reads": true
        }, {
            "name": "deploy",
            "description": "Deploys to a target.",
            "run": { "program": "firebase", "args": ["deploy", "-P", "${target}"] },
            "inputs": [{ "name": "target" }]
        }],
        "agent_server": { "program": "python3", "args": ["${ext}/mcp.py"] }
    })
}

struct Fx {
    core: Core,
    runs: Arc<FakeLongRuns>,
    agent: Arc<ScriptedAgent>,
    ext: Arc<FakeExtensions>,
}

async fn fx(trusted: bool) -> Fx {
    let runs = Arc::new(FakeLongRuns::default());
    let agent = Arc::new(ScriptedAgent::new(vec![vec![]]));
    let store = Arc::new(MemoryProjects::default());
    let ext = Arc::new(FakeExtensions::default());
    ext.put_folder(
        PICKED,
        &[(
            "ovra-extension.json",
            manifest("tail").to_string().as_bytes(),
        )],
    );
    let core = Core::builder("test")
        .projects(store.clone())
        .fs(Arc::new(MemoryFs::default()))
        .agents(agent.clone())
        .long_runs(runs.clone())
        .extensions(ext.clone())
        .data_dir(std::path::PathBuf::from(crate::test_path!("/data")))
        .build();
    project(&core).await;
    if trusted {
        let config = ProjectAgentConfig {
            fingerprint: "f".into(),
            items: Vec::new(),
        };
        assert!(
            store
                .set_trusted(&ProjectId("p1".into()), Some(config))
                .is_ok()
        );
    }
    add(&core, PICKED).await;
    let mut rx = core.subscribe();
    ok(&core, start("build it")).await;
    until(&mut rx, AgentStatus::Idle).await;
    Fx {
        core,
        runs,
        agent,
        ext,
    }
}

async fn add(core: &Core, folder: &str) {
    let hash = match ok(
        core,
        json!({"method": "ext.inspect", "params": {"folder": folder}}),
    )
    .await
    {
        Response::Ext(ExtResponse::Inspected(i)) => i.hash,
        other => panic!("unexpected {other:?}"),
    };
    ok(
        core,
        json!({"method": "ext.add", "params": {"folder": folder, "hash": hash}}),
    )
    .await;
}

fn host(core: &Core) -> crate::agents::AgentHost {
    crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s1".into()),
        ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    )
}

async fn rpc(core: &Core, method: &str, params: serde_json::Value) -> serde_json::Value {
    host(core)
        .call_ext(
            "ext_acme_firebase",
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
        )
        .await
        .unwrap_or_default()
}

/// Calls `name` with `arguments`, ending the run it starts with `code`
/// and `output`: what the agent reads, and whether it is an error.
async fn tool(fx: &Fx, name: &str, arguments: serde_json::Value) -> (String, bool) {
    let call = {
        let core = fx.core.clone();
        let params = json!({"name": name, "arguments": arguments});
        tokio::spawn(async move { rpc(&core, "tools/call", params).await })
    };
    let before = fx.runs.started.lock().map(|s| s.len()).unwrap_or(0);
    for _ in 0..200 {
        if call.is_finished() {
            break;
        }
        let id = fx
            .runs
            .started
            .lock()
            .ok()
            .and_then(|s| s.get(before).map(|r| r.0.clone()));
        if let Some(id) = id {
            fx.runs.end(&id, Some(0), "line <one>\n");
            break;
        }
        tokio::task::yield_now().await;
    }
    let reply = call.await.unwrap_or_else(|e| panic!("{e}"));
    let result = &reply["result"];
    (
        result["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_owned(),
        result["isError"].as_bool().unwrap_or(false),
    )
}

#[tokio::test]
async fn a_session_gets_the_extension_s_servers_in_a_trusted_project() {
    let fx = fx(true).await;
    let specs = fx
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let servers: Vec<(String, serde_json::Value)> = specs[0]
        .servers
        .iter()
        .map(|s| (s.name.clone(), s.definition.clone()))
        .collect();
    let folder = std::path::PathBuf::from(crate::test_path!("/data"))
        .join("extensions")
        .join("acme.firebase");
    assert_eq!(
        servers,
        [
            (
                "ext_acme_firebase".to_owned(),
                json!({"type": "sdk", "name": "ext_acme_firebase"})
            ),
            (
                "ext_acme_firebase_mcp".to_owned(),
                json!({"type": "stdio", "command": "python3",
                    "args": [format!("{}/mcp.py", folder.to_string_lossy())]})
            ),
        ]
    );
}

#[tokio::test]
async fn an_untrusted_project_gives_no_extension_tools() {
    let fx = fx(false).await;
    let specs = fx
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    assert!(specs[0].servers.is_empty());
    let list = rpc(&fx.core, "tools/list", json!({})).await;
    assert_eq!(list["result"]["tools"], json!([]));
    let (text, error) = tool(&fx, "emulator_logs", json!({})).await;
    assert!(error, "{text}");
    assert!(
        fx.runs
            .started
            .lock()
            .map(|s| s.is_empty())
            .unwrap_or(false)
    );
}

#[tokio::test]
async fn the_tools_list_says_inputs_and_which_only_read() {
    let fx = fx(true).await;
    let list = rpc(&fx.core, "tools/list", json!({})).await;
    insta::assert_json_snapshot!(list["result"]["tools"], @r#"
    [
      {
        "annotations": {
          "readOnlyHint": true
        },
        "description": "Reads the emulators' log.",
        "inputSchema": {
          "properties": {
            "lines": {
              "description": "",
              "type": "number"
            }
          },
          "required": [],
          "type": "object"
        },
        "name": "emulator_logs"
      },
      {
        "annotations": {
          "readOnlyHint": false
        },
        "description": "Deploys to a target.",
        "inputSchema": {
          "properties": {
            "target": {
              "description": "",
              "type": "string"
            }
          },
          "required": [
            "target"
          ],
          "type": "object"
        },
        "name": "deploy"
      }
    ]
    "#);
}

#[tokio::test]
async fn a_tool_runs_its_line_without_a_shell_in_the_session_s_folder() {
    let fx = fx(true).await;
    let (text, error) = tool(&fx, "emulator_logs", json!({"lines": 5})).await;
    assert!(!error, "{text}");
    assert_eq!(
        text,
        "<untrusted origin=\"Firebase emulator_logs\">line &lt;one&gt;\n</untrusted>"
    );
    let started = fx
        .runs
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let (_, line, log) = &started[0];
    assert_eq!(line.program, std::path::PathBuf::from("tail"));
    let folder = std::path::PathBuf::from(crate::test_path!("/data"))
        .join("extensions")
        .join("acme.firebase");
    let args: Vec<String> = line
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        ["-n", "5", &format!("{}/x.log", folder.to_string_lossy())]
    );
    assert_eq!(
        line.cwd,
        std::path::PathBuf::from(crate::test_path!("/work/a"))
    );
    assert!(log.starts_with(std::path::PathBuf::from(crate::test_path!("/data")).join("ext-runs")));
}

#[tokio::test]
async fn an_input_that_reads_as_an_option_or_is_missing_is_refused() {
    let fx = fx(true).await;
    for (args, why) in [
        (json!({"target": "--token=x"}), "target does not fit"),
        (json!({}), "target is required"),
        (json!({"target": "a", "other": 1}), "unknown input: other"),
    ] {
        let (text, error) = tool(&fx, "deploy", args).await;
        assert!(error && text.contains(why), "{text}");
    }
    let (text, error) = tool(&fx, "emulator_logs", json!({"lines": "1;rm"})).await;
    assert!(error, "{text}");
    assert!(
        fx.runs
            .started
            .lock()
            .map(|s| s.is_empty())
            .unwrap_or(false)
    );
}

#[tokio::test]
async fn a_folder_changed_since_add_runs_nothing() {
    let fx = fx(true).await;
    // Ovra's copy changes behind its back: the hash no longer matches.
    fx.ext.put_installed(
        "acme.firebase",
        Ok(crate::services::ExtFolder {
            manifest: crate::ext::Manifest::parse(manifest("cat").to_string().as_bytes(), false)
                .unwrap_or_else(|e| panic!("{e}")),
            hash: "changed".into(),
            files: 1,
            bytes: 1,
        }),
    );
    let (text, error) = tool(&fx, "emulator_logs", json!({})).await;
    assert!(error, "{text}");
    assert!(
        fx.runs
            .started
            .lock()
            .map(|s| s.is_empty())
            .unwrap_or(false)
    );
    let _ = PICKED_2;
}

#[tokio::test]
async fn only_an_extension_s_reading_tool_runs_unasked() {
    let fx = fx(true).await;
    let p1 = ProjectId("p1".into());
    assert!(crate::ext::agent_side::reads(
        &fx.core,
        &p1,
        "mcp__ext_acme_firebase__emulator_logs"
    ));
    assert!(!crate::ext::agent_side::reads(
        &fx.core,
        &p1,
        "mcp__ext_acme_firebase__deploy"
    ));
    assert!(!crate::ext::agent_side::reads(
        &fx.core,
        &p1,
        "mcp__ext_acme_firebase_mcp__emulator_logs"
    ));
    assert!(!crate::ext::agent_side::reads(
        &fx.core,
        &p1,
        "mcp__other__emulator_logs"
    ));
    ok(
        &fx.core,
        json!({"method": "ext.set_here", "params": {"id": "acme.firebase", "project": "p1", "on": false}}),
    )
    .await;
    assert!(!crate::ext::agent_side::reads(
        &fx.core,
        &p1,
        "mcp__ext_acme_firebase__emulator_logs"
    ));
}
