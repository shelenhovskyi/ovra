use crate::fakes::wait;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::Core;
use crate::fakes::{FakeExtensions, FakeLanguageServers, MemoryProjects};
use crate::protocol::agents::ProjectAgentConfig;
use crate::protocol::ext::{ExtDiagnostic, ExtResponse};
use crate::protocol::lsp::LspResponse;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError, Request, Response};
use crate::services::{Extensions, ProjectStore, ToolOutput};
use crate::test_path;

const ROOT: &str = test_path!("/work/a");
const ZIG: &str = test_path!("/picked/zig");

/// Zig `version` in `folder`, its tools for `files`.
fn put_zig(ext: &FakeExtensions, folder: &str, version: &str, files: &[&str]) {
    let manifest = json!({
        "id": "acme.zig",
        "name": "Zig",
        "version": version,
        "languages": [{ "language": "zig", "files": files, "server": { "program": "zls" } }],
        "formatters": [{ "name": "zig fmt", "files": files, "program": "zig", "args": ["fmt", "--stdin"] }],
        "linters": [{
            "name": "zlint", "files": files, "program": "zlint",
            "args": ["${file}"], "output": "lines"
        }]
    });
    ext.put_folder(
        folder,
        &[("ovra-extension.json", manifest.to_string().as_bytes())],
    );
}

fn put_background(ext: &FakeExtensions, folder: &str) {
    let manifest = json!({
        "id": "acme.beat",
        "name": "Beat",
        "version": "1.0.0",
        "background": { "events": ["file.saved"], "run": { "entry": "bin/beat.js", "interpreter": "node" } }
    });
    ext.put_folder(
        folder,
        &[
            ("ovra-extension.json", manifest.to_string().as_bytes()),
            ("bin/beat.js", b"".as_slice()),
        ],
    );
}

struct Test {
    core: Core,
    store: Arc<MemoryProjects>,
    servers: Arc<FakeLanguageServers>,
    ext: Arc<FakeExtensions>,
}

fn output(stdout: &str, success: bool) -> crate::services::Result<ToolOutput> {
    Ok(ToolOutput {
        stdout: stdout.as_bytes().to_vec(),
        cut: false,
        success,
    })
}

async fn setup(trusted: bool, sandbox: bool) -> Test {
    let store = Arc::new(MemoryProjects::default());
    let mut servers = FakeLanguageServers::default();
    if !sandbox {
        servers.sandbox = None;
        servers.background_sandbox = None;
    }
    let servers = Arc::new(servers);
    let ext = Arc::new(FakeExtensions::default());
    put_zig(&ext, ZIG, "1.0.0", &["*.zig"]);
    let core = Core::builder("test")
        .projects(store.clone())
        .lsp(servers.clone())
        .extensions(ext.clone())
        .build();
    let t = Test {
        core,
        store,
        servers,
        ext,
    };
    t.call(json!({"method": "projects.add", "params": {"root": ROOT}}))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    if trusted {
        t.trust();
    }
    let seen = match t
        .call(json!({"method": "ext.inspect", "params": {"folder": ZIG}}))
        .await
    {
        Ok(Response::Ext(ExtResponse::Inspected(i))) => i,
        other => panic!("unexpected {other:?}"),
    };
    let add = json!({"method": "ext.add", "params": {"folder": ZIG, "hash": seen.hash}});
    t.call(add).await.unwrap_or_else(|e| panic!("{e}"));
    t
}

impl Test {
    fn trust(&self) {
        let config = ProjectAgentConfig {
            fingerprint: "f".into(),
            items: Vec::new(),
        };
        let p1 = ProjectId("p1".into());
        assert!(self.store.set_trusted(&p1, Some(config)).is_ok());
    }

    /// The person's "Run without the sandbox" for Zig.
    fn choose(&self, unsandboxed: bool) {
        let mut accepted = self.ext.accepted().unwrap_or_else(|e| panic!("{e}"));
        if let Some(zig) = accepted.extensions.get_mut("acme.zig") {
            zig.unsandboxed = unsandboxed;
        }
        self.ext
            .set_accepted(&accepted)
            .unwrap_or_else(|e| panic!("{e}"));
    }

    async fn call(&self, json: Value) -> Result<Response, ProtocolError> {
        let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
        self.core.handle(request).await
    }

    async fn inspect(&self, folder: &str) -> crate::protocol::ext::Inspected {
        match self
            .call(json!({"method": "ext.inspect", "params": {"folder": folder}}))
            .await
        {
            Ok(Response::Ext(ExtResponse::Inspected(i))) => i,
            other => panic!("unexpected {other:?}"),
        }
    }

    async fn must(&self, method: &str, params: Value) {
        let answer = self.call(json!({"method": method, "params": params})).await;
        assert!(answer.is_ok(), "{method}: {answer:?}");
    }

    /// Zig's "Run without the sandbox" as its row shows it.
    async fn unsandboxed(&self) -> bool {
        match self.call(json!({"method": "ext.list", "params": {}})).await {
            Ok(Response::Ext(ExtResponse::List(rows))) => rows[0].unsandboxed,
            other => panic!("unexpected {other:?}"),
        }
    }

    async fn format(&self, path: &str) -> Result<Option<String>, ProtocolError> {
        let params = json!({"project": "p1", "path": path, "text": "x  =1\n"});
        match self
            .call(json!({"method": "ext.format", "params": params}))
            .await?
        {
            Response::Ext(ExtResponse::Formatted(text)) => Ok(text),
            other => panic!("unexpected {other:?}"),
        }
    }

    async fn lint(&self, path: &str) -> Vec<ExtDiagnostic> {
        let params = json!({"project": "p1", "path": path, "text": "import os\n"});
        match self
            .call(json!({"method": "ext.lint", "params": params}))
            .await
        {
            Ok(Response::Ext(ExtResponse::Linted(found))) => found,
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[tokio::test]
async fn nothing_runs_for_an_untrusted_project() {
    for sandbox in [true, false] {
        let t = setup(false, sandbox).await;
        t.choose(true);
        t.servers.tool("black", output("x = 1\n", true));
        t.servers
            .tool("zlint", output("src/a.zig:2:3: error: bad\n", false));
        let code = t.format("src/app.py").await.map_err(|e| e.code);
        assert_eq!(code, Err(ErrorCode::Forbidden));
        assert_eq!(t.lint("src/a.zig").await, []);
        assert_eq!(t.servers.runs(), []);
    }
}

#[tokio::test]
async fn without_the_sandbox_ovra_s_tools_run_and_an_extension_s_only_by_choice() {
    for (sandbox, choice) in [(true, false), (true, true), (false, false), (false, true)] {
        let t = setup(true, sandbox).await;
        t.choose(choice);
        t.servers.tool("black", output("x = 1\n", true));
        t.servers.tool("zig", output("const x = 1;\n", true));
        t.servers
            .tool("zlint", output("src/a.zig:2:3: error: bad\n", false));
        let case = format!("sandbox {sandbox}, choice {choice}");
        // Ovra's own, like its language servers (ADR 0007).
        let own = t.format("src/app.py").await;
        assert_eq!(own, Ok(Some("x = 1\n".into())), "{case}");
        let runs = sandbox || choice;
        let zig = t.format("src/a.zig").await.map_err(|e| e.message);
        let found = t.lint("src/a.zig").await.len();
        if runs {
            assert_eq!(zig, Ok(Some("const x = 1;\n".into())), "{case}");
            assert_eq!(found, 1, "{case}");
        } else {
            let why = "Zig runs only with the sandbox or with Run without the sandbox on";
            assert_eq!(zig, Err(why.into()), "{case}");
            assert_eq!(found, 0, "{case}");
        }
        // The service is told what may run unsandboxed; it uses the
        // sandbox whenever there is one.
        let allowed: Vec<(String, bool)> = t
            .servers
            .runs()
            .into_iter()
            .map(|r| (r.program, r.unsandboxed))
            .collect();
        let mut want = vec![("ruff".into(), true), ("black".into(), true)];
        if runs {
            want.extend([("zig".into(), choice), ("zlint".into(), choice)]);
        }
        assert_eq!(allowed, want, "{case}");

        let start = json!({"method": "lsp.start", "params": {"project": "p1", "language": "zig"}});
        let started = t.call(start).await.map(|_| ()).map_err(|e| e.code);
        let want = if runs {
            Ok(())
        } else {
            Err(ErrorCode::Unavailable)
        };
        assert_eq!(started, want, "{case}");
        let offered: Vec<bool> = t.servers.offered().iter().map(|s| s.unsandboxed).collect();
        assert_eq!(offered, [choice], "{case}");

        let rows = t.call(json!({"method": "ext.list", "params": {}})).await;
        let Ok(Response::Ext(ExtResponse::List(rows))) = rows else {
            panic!("unexpected {rows:?}");
        };
        // The page offers the choice where it is the sandbox that is missing.
        assert_eq!(rows[0].needs_sandbox, !sandbox, "{case}");
    }
}

#[tokio::test]
async fn the_first_installed_formatter_formats_through_the_service() {
    let t = setup(true, true).await;
    t.servers.tool("black", output("x = 1\n", true));
    assert_eq!(t.format("src/app.py").await, Ok(Some("x = 1\n".into())));
    let runs = t.servers.runs();
    // Ruff comes first in Ovra's own table but is not installed.
    let programs: Vec<&str> = runs.iter().map(|r| r.program.as_str()).collect();
    assert_eq!(programs, ["ruff", "black"]);
    let black = &runs[1];
    let file = std::path::Path::new(ROOT).join("src").join("app.py");
    let file = file.display().to_string();
    assert_eq!(black.cache, "ovra.languages.formatter2");
    assert_eq!(black.args, ["--quiet", "--stdin-filename", &*file, "-"]);
    assert_eq!(black.root, std::path::Path::new(ROOT));
    assert_eq!(black.input, "x  =1\n");
    assert_eq!(black.timeout, Duration::from_secs(5));

    assert_eq!(t.format("notes.txt").await, Ok(None));
    t.servers.tool("black", output("", false));
    let failed = t.format("src/app.py").await.map_err(|e| e.message);
    assert_eq!(failed, Err("Black could not format this file".into()));
    // Nothing on stdout for some text would wipe the file on save.
    t.servers.tool("black", output("", true));
    let failed = t.format("src/app.py").await.map_err(|e| e.message);
    assert_eq!(failed, Err("Black could not format this file".into()));
    t.servers.tool(
        "black",
        Ok(ToolOutput {
            stdout: Vec::new(),
            cut: true,
            success: true,
        }),
    );
    let failed = t.format("src/app.py").await.map_err(|e| e.message);
    assert_eq!(failed, Err("Black wrote more than 4 MiB".into()));
    let bad = t.format("../x.py").await.map_err(|e| e.code);
    assert_eq!(bad, Err(ErrorCode::Forbidden));
}

#[tokio::test]
async fn a_known_formatter_that_is_not_installed_says_how_to_install_it() {
    // With the sandbox and without it, where Ovra's own run unsandboxed.
    for sandbox in [true, false] {
        let t = setup(true, sandbox).await;
        let missing = t
            .format("src/app.py")
            .await
            .map_err(|e| (e.code, e.message));
        assert_eq!(
            missing,
            Err((
                ErrorCode::NotFound,
                "Ruff is not installed. To install it, run: pipx install ruff".into()
            )),
            "sandbox {sandbox}"
        );
    }
}

#[tokio::test]
async fn an_extension_s_tools_run_only_while_it_is_on_here() {
    let t = setup(true, true).await;
    t.servers.tool("zig", output("const x = 1;\n", true));
    t.servers
        .tool("zlint", output("src/a.zig:2:3: error: bad\n", false));
    assert_eq!(
        t.format("src/a.zig").await,
        Ok(Some("const x = 1;\n".into()))
    );
    let found = t.lint("src/a.zig").await;
    assert_eq!(
        found
            .iter()
            .map(|d| (d.line, d.message.as_str(), d.source.as_str()))
            .collect::<Vec<_>>(),
        [(2, "bad", "zlint")]
    );
    let runs = t.servers.runs();
    assert_eq!(runs[0].cache, "acme.zig.formatter0");
    assert_eq!(runs[1].cache, "acme.zig.linter0");
    assert_eq!(runs[1].timeout, Duration::from_secs(15));

    let off = json!({"id": "acme.zig", "project": "p1", "on": false});
    t.call(json!({"method": "ext.set_here", "params": off}))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.format("src/a.zig").await, Ok(None));
    assert_eq!(t.lint("src/a.zig").await, []);
    assert_eq!(t.servers.runs().len(), 2);
}

#[tokio::test]
async fn sarif_from_ovra_s_own_linter_becomes_diagnostics() {
    let t = setup(true, true).await;
    let sarif = json!({"runs": [{"results": [{
        "ruleId": "F401", "level": "error", "message": {"text": "unused"},
        "locations": [{"physicalLocation": {
            "artifactLocation": {"uri": "src/app.py"}, "region": {"startLine": 1}
        }}]
    }]}]});
    t.servers.tool("ruff", output(&sarif.to_string(), false));
    let found = t.lint("src/app.py").await;
    assert_eq!(
        found
            .iter()
            .map(|d| (d.code.as_deref(), d.source.as_str()))
            .collect::<Vec<_>>(),
        [(Some("F401"), "Ruff")]
    );
}

#[tokio::test]
async fn an_extension_s_language_server_is_offered_and_stops_when_it_is_off() {
    let t = setup(true, true).await;
    let status = t
        .call(json!({"method": "lsp.status", "params": {"project": "p1"}}))
        .await;
    let Ok(Response::Lsp(LspResponse::Status(status))) = status else {
        panic!("unexpected {status:?}");
    };
    let zig = status.known.iter().find(|k| k.language == "zig");
    assert_eq!(zig.map(|k| k.files.clone()), Some(vec!["*.zig".into()]));

    let start = json!({"method": "lsp.start", "params": {"project": "p1", "language": "zig"}});
    let Ok(Response::Lsp(LspResponse::Server(info))) = t.call(start).await else {
        panic!("did not start");
    };
    assert_eq!(info.name, "zls");
    let offered = t.servers.offered();
    assert_eq!(
        offered
            .iter()
            .map(|s| (s.ext.as_str(), s.index))
            .collect::<Vec<_>>(),
        [("acme.zig", 0)]
    );
    // Ovra's own servers are offered nothing more.
    let rust = json!({"method": "lsp.start", "params": {"project": "p1", "language": "rust"}});
    t.call(rust).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.servers.offered(), []);

    let off = json!({"id": "acme.zig", "on": false});
    t.call(json!({"method": "ext.set", "params": off}))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let started = t.servers.started();
    assert!(started[0].stopped(), "the extension's server stops");
    assert!(!started[1].stopped(), "Ovra's own keeps running");
}

#[tokio::test]
async fn a_server_whose_extension_was_turned_off_as_it_started_is_stopped() {
    let t = setup(true, true).await;
    let gate = t.servers.hold_starts();
    let core = t.core.clone();
    let start = json!({"method": "lsp.start", "params": {"project": "p1", "language": "zig"}});
    let request: Request = serde_json::from_value(start).unwrap_or_else(|e| panic!("{e}"));
    let starting = tokio::spawn(async move { core.handle(request).await });
    // The service has it, with the extension still on.
    wait::until("a server offered", || !t.servers.offered().is_empty()).await;
    let off = json!({"id": "acme.zig", "on": false});
    t.call(json!({"method": "ext.set", "params": off}))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    gate.add_permits(1);
    let started = starting.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        started.map(|_| ()).map_err(|e| e.code),
        Err(ErrorCode::Conflict)
    );
    assert!(t.servers.started()[0].stopped());
    let status = t
        .call(json!({"method": "lsp.status", "params": {"project": "p1"}}))
        .await;
    let Ok(Response::Lsp(LspResponse::Status(status))) = status else {
        panic!("unexpected {status:?}");
    };
    assert_eq!(status.servers, []);
}

#[tokio::test]
async fn removing_an_extension_forgets_its_caches() {
    let t = setup(true, true).await;
    let off = json!({"id": "acme.zig", "on": false});
    t.call(json!({"method": "ext.set", "params": off}))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.servers.forgotten_exts(), Vec::<String>::new());
    let remove = json!({"method": "ext.remove", "params": {"id": "acme.zig"}});
    t.call(remove).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(t.servers.forgotten_exts(), ["acme.zig"]);
}

#[tokio::test]
async fn run_without_the_sandbox_is_the_person_s_choice_and_asked_again_with_more_reach() {
    let t = setup(true, false).await;
    assert!(!t.unsandboxed().await, "off by default");
    t.must("ext.set_unsandboxed", json!({"id": "acme.zig", "on": true}))
        .await;
    assert!(t.unsandboxed().await);
    let start = json!({"method": "lsp.start", "params": {"project": "p1", "language": "zig"}});
    t.call(start).await.unwrap_or_else(|e| panic!("{e}"));
    t.must(
        "ext.set_unsandboxed",
        json!({"id": "acme.zig", "on": false}),
    )
    .await;
    assert!(
        t.servers.started()[0].stopped(),
        "it no longer runs unsandboxed"
    );

    // An update that brings nothing more keeps the choice ...
    t.must("ext.set_unsandboxed", json!({"id": "acme.zig", "on": true}))
        .await;
    let v2 = test_path!("/picked/zig-2");
    put_zig(&t.ext, v2, "1.1.0", &["*.zig"]);
    let seen = t.inspect(v2).await;
    assert!(!seen.asks && seen.needs_sandbox);
    t.must("ext.add", json!({"folder": v2, "hash": seen.hash}))
        .await;
    assert!(t.unsandboxed().await);
    // ... one that brings more asks it again, off unless set at Add.
    let v3 = test_path!("/picked/zig-3");
    put_zig(&t.ext, v3, "1.2.0", &["*.zig", "*.zon"]);
    let seen = t.inspect(v3).await;
    assert!(seen.asks);
    t.must("ext.add", json!({"folder": v3, "hash": seen.hash}))
        .await;
    assert!(!t.unsandboxed().await);
    let add = json!({"folder": v3, "hash": seen.hash, "unsandboxed": true});
    t.must("ext.add", add).await;
    assert!(t.unsandboxed().await);
    // A background command too, said with what it gets and where it goes.
    let only = test_path!("/picked/beat");
    put_background(&t.ext, only);
    let seen = t.inspect(only).await;
    assert!(seen.needs_sandbox);
    let events = seen.background.map(|b| b.events);
    assert_eq!(events, Some(vec![crate::ext::Event::FileSaved]));
    // With a sandbox there is nothing to ask at Add.
    let t = setup(true, true).await;
    assert!(!t.inspect(ZIG).await.needs_sandbox);
    put_background(&t.ext, only);
    assert!(!t.inspect(only).await.needs_sandbox);
}

#[tokio::test]
async fn a_sandbox_that_cannot_hold_a_background_command_asks_only_for_it() {
    let store = Arc::new(MemoryProjects::default());
    let mut servers = FakeLanguageServers::default();
    servers.background_sandbox = None;
    let ext = Arc::new(FakeExtensions::default());
    put_zig(&ext, ZIG, "1.0.0", &["*.zig"]);
    let only = test_path!("/picked/beat");
    put_background(&ext, only);
    let core = Core::builder("test")
        .projects(store)
        .lsp(Arc::new(servers))
        .extensions(ext)
        .build();
    let inspect = |folder: &'static str| {
        let core = core.clone();
        async move {
            let request = json!({"method": "ext.inspect", "params": {"folder": folder}});
            let request: Request =
                serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
            match core.handle(request).await {
                Ok(Response::Ext(ExtResponse::Inspected(i))) => i.needs_sandbox,
                other => panic!("unexpected {other:?}"),
            }
        }
    };
    assert!(!inspect(ZIG).await);
    assert!(inspect(only).await);
}
