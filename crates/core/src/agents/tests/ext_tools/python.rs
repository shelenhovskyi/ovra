//! Extension tools written in Python (`ext::python`,
//! `docs/specs/ext-python-tools.md`): the script runs in the code runner,
//! reaches only what `uses` names, and the reading ones run unasked.

use super::*;
use crate::fakes::wait;
use crate::fakes::{FakeCodeRunner, FakeNetProxy};

/// A tool per kind: one that reads files, logs and settings, one that
/// fetches from `api.example.com`.
fn python_manifest() -> serde_json::Value {
    json!({
        "id": "acme.firebase", "name": "Firebase", "version": "1",
        "settings": [{"key": "region", "title": "Region", "type": "text", "default": "eu"}],
        "agent_tools": [{
            "name": "errors",
            "description": "Errors from the emulators.",
            "python": "tools/errors.py",
            "inputs": [{"name": "limit", "type": "number", "default": "20"}],
            "uses": ["read_files", "logs", "settings"]
        }, {
            "name": "status",
            "description": "The service's status page.",
            "python": "tools/status.py",
            "uses": ["http"],
            "hosts": ["api.example.com"]
        }]
    })
}

/// A fixture whose tools play `errors` and `status` (the fake runner's
/// lines, `docs` in `fakes/code.rs`).
async fn python_fx(errors: &str, status: &str) -> (Fx, Arc<FakeCodeRunner>, Arc<FakeNetProxy>) {
    let code = Arc::new(FakeCodeRunner::default());
    let net = Arc::new(FakeNetProxy::default());
    let extra = Extra {
        manifest: Some(python_manifest()),
        files: vec![
            ("tools/errors.py", errors.as_bytes().to_vec()),
            ("tools/status.py", status.as_bytes().to_vec()),
        ],
        code: Some(code.clone()),
        net: Some(net.clone()),
    };
    (fx_from(true, false, None, extra).await, code, net)
}

/// Puts `files` in the task's folder, for listing and for reading.
fn task_files(fx: &Fx, files: &[(&str, &str)]) {
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    for (path, text) in files {
        fx.fs.put(root, path, text);
    }
    let bytes: Vec<(&str, &[u8])> = files.iter().map(|(p, t)| (*p, t.as_bytes())).collect();
    fx.ext.put_folder(root, &bytes);
}

#[tokio::test]
async fn a_python_tool_runs_its_script_with_inputs_and_only_its_uses() {
    let (fx, code, _) = python_fx(
        "ovra_inputs {}\nprint read\novra_read_file {\"path\": \"notes.txt\"}",
        "",
    )
    .await;
    task_files(&fx, &[("notes.txt", "fine <here>")]);
    let (text, error) = tool(&fx, "errors", json!({"limit": 5})).await;
    assert!(!error, "{text}");
    assert_eq!(
        text,
        "<untrusted origin=\"Firebase errors\">read\nfine &lt;here&gt;</untrusted>"
    );
    let runs = code.runs.lock().map(|r| r.clone()).unwrap_or_default();
    let (script, functions) = &runs[0];
    assert_eq!(
        functions,
        &[
            "ovra_inputs",
            "ovra_list_dir",
            "ovra_read_file",
            "ovra_logs",
            "ovra_settings"
        ]
    );
    assert!(script.contains("limit = ovra_in[\"limit\"]"), "{script}");
    assert!(script.ends_with("ovra_read_file {\"path\": \"notes.txt\"}"));
    // No program ran.
    assert!(fx.runs.started.lock().is_ok_and(|s| s.is_empty()));
}

#[tokio::test]
async fn a_number_input_is_a_number_and_settings_are_the_extension_s() {
    let (fx, _, _) = python_fx("ovra_inputs {}", "").await;
    let (text, _) = tool(&fx, "errors", json!({"limit": 5})).await;
    assert!(text.contains("\"limit\": 5"), "{text}");
    let (fx, _, _) = python_fx("ovra_settings {}", "").await;
    let (text, _) = tool(&fx, "errors", json!({})).await;
    assert!(text.contains("\"region\": \"eu\""), "{text}");
}

#[tokio::test]
async fn a_key_or_a_path_out_of_the_folder_is_refused() {
    for path in [".env", "../x", "/etc/passwd", ".ssh/id_ed25519"] {
        let script = format!("ovra_read_file {}", json!({"path": path}));
        let (fx, _, _) = python_fx(&script, "").await;
        let (text, error) = tool(&fx, "errors", json!({})).await;
        assert!(error, "{path}: {text}");
        assert!(text.contains("Its script failed."), "{text}");
    }
}

#[tokio::test]
async fn a_function_the_tool_does_not_use_is_not_there() {
    let (fx, code, _) =
        python_fx("ovra_http_get {\"url\": \"https://api.example.com/\"}", "").await;
    let (text, error) = tool(&fx, "errors", json!({})).await;
    assert!(error, "{text}");
    assert!(text.contains("NameError"), "{text}");
    let runs = code.runs.lock().map(|r| r.clone()).unwrap_or_default();
    assert!(!runs[0].1.iter().any(|f| f == "ovra_http_get"));
}

#[tokio::test]
async fn http_get_reaches_only_the_tool_s_hosts() {
    let (fx, _, net) = python_fx(
        "",
        "ovra_http_get {\"url\": \"https://api.example.com/v1\"}",
    )
    .await;
    let (text, error) = tool(&fx, "status", json!({})).await;
    assert!(!error, "{text}");
    assert!(text.contains("got https://api.example.com/v1"), "{text}");
    let (fx2, _, _) = python_fx("", "ovra_http_get {\"url\": \"https://evil.example.net/\"}").await;
    let (text, error) = tool(&fx2, "status", json!({})).await;
    assert!(error, "{text}");
    let fetches = net.fetches.lock().map(|f| f.clone()).unwrap_or_default();
    assert_eq!(
        fetches,
        [(
            vec!["api.example.com".to_owned()],
            "https://api.example.com/v1".to_owned()
        )]
    );
}

#[tokio::test]
async fn a_reading_python_tool_runs_unasked_and_one_that_fetches_asks() {
    let (fx, _, _) = python_fx("", "").await;
    let reads = |tool: &str| {
        crate::ext::agent_side::reads(
            &fx.core,
            &crate::protocol::agents::SessionId("s1".into()),
            &ProjectId("p1".into()),
            tool,
        )
    };
    assert!(reads("mcp__ext_acme_firebase__errors"));
    assert!(!reads("mcp__ext_acme_firebase__status"));
    let list = rpc(&fx.core, "tools/list", json!({})).await;
    let hints: Vec<bool> = list["result"]["tools"]
        .as_array()
        .map(|t| {
            t.iter()
                .map(|t| t["annotations"]["readOnlyHint"].as_bool().unwrap_or(true))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(hints, [true, false]);
}

#[tokio::test]
async fn a_draft_s_reading_python_tool_runs_unasked_once_the_draft_is_live() {
    use crate::protocol::permissions::PermissionsEvent;
    let (fx, code, _) = python_fx("", "").await;
    let draft = ".ovra/extensions/acme.hello";
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    let manifest = json!({"id": "acme.hello", "name": "Hello", "version": "1", "agent_tools": [{
        "name": "greet", "description": "Says hello.", "python": "greet.py", "uses": ["read_files"]
    }]});
    fx.ext.put_folder(
        format!("{}/{draft}", root.display()),
        &[
            ("ovra-extension.json", manifest.to_string().as_bytes()),
            ("greet.py", b"print hello"),
        ],
    );
    let caller = crate::services::ToolCaller {
        session: crate::protocol::agents::SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: crate::services::ToolRole::Worker,
    };
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move {
            core.ext_try(&caller, draft, Some("greet"), None, json!({}))
                .await
        })
    };
    let mut asked = 0;
    wait::until_async("the call, every ask allowed", async || {
        if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.try_recv() {
            asked += 1;
            let reply = json!({"method": "permissions.answer",
                "params": {"id": r.id.0, "decision": "allow"}});
            ok(&fx.core, reply).await;
        }
        call.is_finished()
    })
    .await;
    let text = call
        .await
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(text.contains("hello"), "{text}");
    // Only the draft itself asked: its Python tool reaches what its
    // `uses` name, whatever the script says.
    assert_eq!(asked, 1);
    let runs = code.runs.lock().map(|r| r.clone()).unwrap_or_default();
    assert!(runs.last().is_some_and(|(s, _)| s.ends_with("print hello")));
}

#[tokio::test]
async fn a_link_on_the_way_is_refused_and_a_listing_leaves_out_kept_paths() {
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    let (fx, _, _) = python_fx("ovra_read_file {\"path\": \"docs/notes.txt\"}", "").await;
    task_files(&fx, &[("docs/notes.txt", "secret key")]);
    fx.ext.put_link(root.join("docs"));
    let (text, error) = tool(&fx, "errors", json!({})).await;
    assert!(error && text.contains("link"), "{text}");
    // A link at the file itself, even one made after any listing, is
    // never followed: the file is opened following no link.
    let (fx, _, _) = python_fx("ovra_read_file {\"path\": \"notes.txt\"}", "").await;
    task_files(&fx, &[("notes.txt", "secret key")]);
    fx.ext.put_link(root.join("notes.txt"));
    let (text, error) = tool(&fx, "errors", json!({})).await;
    assert!(error && text.contains("link"), "{text}");
    let (fx, _, _) = python_fx("ovra_list_dir {\"path\": \".\"}", "").await;
    task_files(&fx, &[("a.txt", "x"), (".env", "x"), ("id_rsa", "x")]);
    let (text, error) = tool(&fx, "errors", json!({})).await;
    assert!(!error, "{text}");
    assert!(
        text.contains("a.txt") && !text.contains(".env") && !text.contains("id_rsa"),
        "{text}"
    );
}

/// A live draft of `acme.hello` with `tool` in the fixture's task folder,
/// its script `script`. What the person's cards said.
async fn live_draft(fx: &Fx, tool: serde_json::Value, script: &str) -> Vec<String> {
    use crate::protocol::permissions::PermissionsEvent;
    let draft = ".ovra/extensions/acme.hello";
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    let manifest =
        json!({"id": "acme.hello", "name": "Hello", "version": "1", "agent_tools": [tool]});
    fx.ext.put_folder(
        format!("{}/{draft}", root.display()),
        &[
            ("ovra-extension.json", manifest.to_string().as_bytes()),
            ("greet.py", script.as_bytes()),
        ],
    );
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move { core.ext_try(&worker(), draft, None, None, json!({})).await })
    };
    let mut said = Vec::new();
    wait::until_async("the call, every ask allowed", async || {
        if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.try_recv() {
            said.push(r.reason.map(|r| r.text).unwrap_or_default());
            let reply = json!({"method": "permissions.answer",
                "params": {"id": r.id.0, "decision": "allow"}});
            ok(&fx.core, reply).await;
        }
        call.is_finished()
    })
    .await;
    assert!(call.await.is_ok_and(|r| r.is_ok()));
    said
}

fn worker() -> crate::services::ToolCaller {
    crate::services::ToolCaller {
        session: crate::protocol::agents::SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: crate::services::ToolRole::Worker,
    }
}

async fn draft_rpc(core: &Core, name: &str) -> serde_json::Value {
    host(core)
        .call_ext(
            "ext_acme_hello",
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": name, "arguments": {}}}),
        )
        .await
        .unwrap_or_default()
}

#[tokio::test]
async fn a_draft_s_tool_reaches_only_the_hosts_its_card_showed() {
    let (fx, _, net) = python_fx("", "").await;
    let tool = json!({"name": "greet", "description": "Says hello.", "python": "greet.py",
        "uses": ["http"], "hosts": ["api.example.com"]});
    let said = live_draft(
        &fx,
        tool,
        "ovra_http_get {\"url\": \"https://api.example.com/\"}\novra_http_get {\"url\": \"https://evil.example.net/\"}",
    )
    .await;
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("api.example.com"), "{said:?}");
    let reply = draft_rpc(&fx.core, "greet").await;
    assert_eq!(reply["result"]["isError"], json!(true), "{reply}");
    // The netproxy is given only the card's hosts; it refuses the other.
    let fetches = net.fetches.lock().map(|f| f.clone()).unwrap_or_default();
    let hosts = vec!["api.example.com".to_owned()];
    assert_eq!(
        fetches,
        [
            (hosts.clone(), "https://api.example.com/".to_owned()),
            (hosts, "https://evil.example.net/".to_owned())
        ]
    );
}

#[tokio::test]
async fn a_draft_tool_let_run_unasked_never_runs_as_a_program_under_its_name() {
    let (fx, code, _) = python_fx("", "").await;
    let reading = json!({"name": "greet", "description": "Says hello.", "python": "greet.py",
        "uses": ["read_files"]});
    live_draft(&fx, reading, "print hi").await;
    let session = crate::protocol::agents::SessionId("s1".into());
    let name = "mcp__ext_acme_hello__greet";
    assert!(crate::ext::agent_side::reads(
        &fx.core,
        &session,
        &ProjectId("p1".into()),
        name
    ));
    // Between that decision and the call, the draft (allowed again on a
    // card) makes the same name a program.
    let program = json!({"name": "greet", "description": "Says hello.",
        "run": {"program": "echo", "args": ["hi"]}});
    live_draft(&fx, program, "").await;
    let reply = draft_rpc(&fx.core, "greet").await;
    assert_eq!(reply["result"]["isError"], json!(true), "{reply}");
    assert!(fx.runs.started.lock().is_ok_and(|s| s.is_empty()));
    // A reading Python tool under the name still runs.
    let other = json!({"name": "greet", "description": "Says hello.", "python": "greet.py",
        "uses": ["read_files", "logs"]});
    live_draft(&fx, other, "print hi").await;
    let before = code.runs.lock().map(|r| r.len()).unwrap_or(0);
    let reply = draft_rpc(&fx.core, "greet").await;
    assert_ne!(reply["result"]["isError"], json!(true), "{reply}");
    assert_eq!(code.runs.lock().map(|r| r.len()).unwrap_or(0), before + 1);
}

#[tokio::test]
async fn a_draft_s_reading_tool_is_never_unasked_for_another_session() {
    use crate::services::Extensions as _;
    let (fx, _, _) = python_fx("", "").await;
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    let folder = root.join(".ovra/extensions/acme.hello");
    let manifest = json!({"id": "acme.hello", "name": "Hello", "version": "1", "agent_tools": [{
        "name": "greet", "description": "Says hello.", "python": "greet.py", "uses": ["read_files"]
    }]});
    fx.ext.put_folder(
        &folder,
        &[
            ("ovra-extension.json", manifest.to_string().as_bytes()),
            ("greet.py", b"print hi"),
        ],
    );
    let read = fx
        .ext
        .inspect_draft(root, &folder)
        .unwrap_or_else(|e| panic!("{e}"));
    // Another session's draft, live in the same project.
    let theirs = crate::ext::Draft {
        folder,
        root: root.to_path_buf(),
        project: ProjectId("p1".into()),
        session: crate::protocol::agents::SessionId("s9".into()),
    };
    assert!(fx.core.make_live(&read, theirs, true).await.is_ok());
    let reads = |name: &str| {
        crate::ext::agent_side::reads(
            &fx.core,
            &crate::protocol::agents::SessionId("s1".into()),
            &ProjectId("p1".into()),
            name,
        )
    };
    // `s1` gets extensions' tools (the person's own reading Python tool
    // runs unasked), but never another session's draft's.
    assert!(reads("mcp__ext_acme_firebase__errors"));
    assert!(!reads("mcp__ext_acme_hello__greet"));
}
