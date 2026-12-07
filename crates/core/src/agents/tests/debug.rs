//! Agents' debugger (`agents::debug`).

use super::*;
use crate::agents::debug::{Adapter, Launch, words};
use crate::fakes::{FakeDebugStep, FakeDebuggers};
use crate::services::{ToolCaller, ToolRole};

struct Fx {
    core: Core,
    dbg: Arc<FakeDebuggers>,
}

/// A session outside a sandbox at the default level.
async fn fx() -> Fx {
    fx_in(false).await
}

/// A session in a sandbox when `sandboxed`, on a computer without one
/// otherwise.
async fn fx_in(sandboxed: bool) -> Fx {
    let dbg = Arc::new(FakeDebuggers::default());
    let agent = ScriptedAgent::new(vec![vec![]]);
    if sandboxed {
        *agent
            .sandbox
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some(crate::protocol::agents::SandboxReport {
                name: "fake".into(),
                network: crate::protocol::agents::SandboxNetwork::Open,
                gaps: Vec::new(),
            });
    }
    let mut core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(agent))
        .debuggers(dbg.clone());
    if sandboxed {
        core = core.sandbox(Arc::new(crate::fakes::FakeSandbox::available()));
    }
    let core = core.build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("fix it")).await;
    until(&mut rx, AgentStatus::Idle).await;
    Fx { core, dbg }
}

fn caller() -> ToolCaller {
    ToolCaller {
        session: crate::protocol::agents::SessionId("s1".into()),
        project: crate::protocol::projects::ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

/// Calls `debug_start` and allows the program if the person is asked.
async fn debug_start(
    core: &Core,
    command: &'static str,
    breakpoints: Vec<(String, u64, Option<String>)>,
) -> Result<String, ProtocolError> {
    let mut rx = core.subscribe();
    let call = {
        let core = core.clone();
        tokio::spawn(async move {
            core.debug_start(&caller(), command, "Find the bug", &breakpoints)
                .await
        })
    };
    let asked = async {
        loop {
            if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
                Core::next_event(&mut rx).await
            {
                break r.id.0;
            }
        }
    };
    tokio::pin!(call);
    let id = tokio::select! {
        done = &mut call => return done.unwrap_or_else(|e| panic!("{e}")),
        id = asked => id,
    };
    ok(
        core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}}),
    )
    .await;
    call.await.unwrap_or_else(|e| panic!("{e}"))
}

fn frame(name: &str, path: &str, line: u64) -> serde_json::Value {
    json!({"id": 1, "name": name, "line": line, "source": {"path": path}})
}

/// The arguments of the last `command` sent.
fn last(dbg: &FakeDebuggers, command: &str) -> serde_json::Value {
    dbg.requests
        .lock()
        .map(|r| {
            r.iter()
                .rev()
                .find(|(_, c, _)| c == command)
                .map(|(_, _, a)| a.clone())
        })
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_default()
}

fn requests(dbg: &FakeDebuggers) -> Vec<String> {
    dbg.requests
        .lock()
        .map(|r| r.iter().map(|(_, c, _)| c.clone()).collect())
        .unwrap_or_default()
}

#[tokio::test(start_paused = true)]
async fn an_agent_stops_its_program_at_a_breakpoint_looks_around_and_runs_it_to_the_end() {
    let fx = fx().await;
    let dir = crate::test_path!("/work/a");
    fx.dbg
        .steps
        .lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .extend([
            FakeDebugStep::Stop {
                reason: "breakpoint".into(),
                frame: frame("slow", &format!("{dir}/app.py"), 3),
            },
            FakeDebugStep::Exit {
                code: 0,
                output: "done <ok>\n".into(),
            },
        ]);
    *fx.dbg.locals.lock().unwrap_or_else(|e| panic!("{e}")) = vec![("n".into(), "41".into())];
    let started = debug_start(
        &fx.core,
        "DEBUG=1 python3 app.py --fast",
        vec![("app.py".into(), 3, None)],
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        started,
        "Started; stopped at <untrusted origin=\"debugger\">slow at app.py:3</untrusted> \
         (<untrusted origin=\"debugger\">breakpoint</untrusted>), thread 1. debug_stack shows \
         its frames and locals."
    );
    // The adapter runs; the program is launched as the agent wrote it.
    let line = fx
        .dbg
        .started
        .lock()
        .map(|s| s[0].1.clone())
        .unwrap_or_else(|e| panic!("{e}"));
    // Its adapter, without the folder on `sys.path`.
    assert!(
        line.args[1]
            .to_string_lossy()
            .starts_with("exec 'python3' -c 'import sys; sys.path.pop(0); import runpy;"),
        "{:?}",
        line.args[1]
    );
    let launch = fx
        .dbg
        .requests
        .lock()
        .map(|r| {
            r.iter()
                .find(|(_, c, _)| c == "launch")
                .map(|(_, _, a)| a.clone())
        })
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_default();
    assert_eq!(launch["program"], "app.py");
    assert_eq!(launch["args"], json!(["--fast"]));
    assert_eq!(launch["env"], json!({"DEBUG": "1"}));
    // Child processes are not followed.
    assert_eq!(launch["subProcess"], false);
    assert_eq!(
        requests(&fx.dbg)[..6],
        [
            "initialize",
            "launch",
            "setBreakpoints",
            "setExceptionBreakpoints",
            "configurationDone",
            "stackTrace"
        ]
    );

    let stack = fx
        .core
        .debug_stack(&caller(), None)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        stack.contains("#0 slow at app.py:3\n#1 main\nLocals of #0:\n  n = 41"),
        "{stack}"
    );
    let value = fx.core.debug_eval(&caller(), "n + 1", None).await;
    assert_eq!(last(&fx.dbg, "evaluate")["context"], "repl");
    assert_eq!(
        value.ok().as_deref(),
        Some("<untrusted origin=\"debugger\">= n + 1</untrusted>")
    );
    let stepped = fx.core.debug_continue(&caller(), Some("sideways")).await;
    assert_eq!(stepped.err().map(|e| e.code), Some(ErrorCode::BadRequest));

    let ended = fx.core.debug_continue(&caller(), None).await;
    assert_eq!(
        ended.ok().as_deref(),
        Some(
            "Went on; The program ended with exit code 0. Its last output:\n\
             <untrusted origin=\"debugger\">done &lt;ok&gt;</untrusted>"
        )
    );
    let after = fx.core.debug_stack(&caller(), None).await;
    assert_eq!(after.err().map(|e| e.code), Some(ErrorCode::Conflict));
}

#[tokio::test(start_paused = true)]
async fn a_breakpoint_is_placed_moved_or_refused_and_debug_stop_ends_it() {
    let fx = fx().await;
    fx.dbg
        .unplaceable
        .lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .insert(9);
    fx.dbg
        .steps
        .lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .push_back(FakeDebugStep::Stop {
            reason: "pause".into(),
            frame: frame("main", "src/main.rs", 2),
        });
    let started = debug_start(&fx.core, "./target/debug/app serve", Vec::new()).await;
    assert!(
        started.as_deref().is_ok_and(|s| s.contains("stopped at")),
        "{started:?}"
    );
    // lldb-dap would run an LLDB command in `repl`: only `watch` evaluates.
    fx.core
        .debug_eval(&caller(), "argc", None)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(last(&fx.dbg, "evaluate")["context"], "watch");
    let running = fx.core.debug_continue(&caller(), None).await;
    assert!(
        running
            .as_deref()
            .is_ok_and(|s| s.contains("still running after 60 s")),
        "{running:?}"
    );
    let line = fx
        .dbg
        .started
        .lock()
        .map(|s| s[0].1.clone())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(line.args[1].to_string_lossy().contains("exec lldb-dap"));
    let placed = fx
        .core
        .debug_break(&caller(), "src/main.rs", 4, None, false)
        .await;
    assert_eq!(placed.ok().as_deref(), Some("Placed it at src/main.rs:4."));
    let refused = fx
        .core
        .debug_break(&caller(), "src/main.rs", 9, None, false)
        .await;
    assert_eq!(
        refused.ok().as_deref(),
        Some(
            "The debugger could not place it at src/main.rs:9: \
             <untrusted origin=\"debugger\">no code here</untrusted>."
        )
    );
    let outside = fx
        .core
        .debug_break(&caller(), "../other/a.rs", 1, None, false)
        .await;
    assert_eq!(outside.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    let stepped = fx.core.debug_continue(&caller(), Some("over")).await;
    assert_eq!(stepped.err().map(|e| e.code), Some(ErrorCode::Conflict));
    let stopped = fx.core.debug_stop(&caller()).await;
    assert_eq!(stopped.ok().as_deref(), Some("Stopped debugging."));
    assert!(requests(&fx.dbg).contains(&"disconnect".to_owned()));
    let again = fx.core.debug_stop(&caller()).await;
    assert_eq!(again.err().map(|e| e.code), Some(ErrorCode::Conflict));
}

#[tokio::test(start_paused = true)]
async fn a_missing_adapter_is_named_and_what_cannot_be_debugged_is_refused_unasked() {
    let fx = fx().await;
    *fx.dbg.missing.lock().unwrap_or_else(|e| panic!("{e}")) =
        Some("/usr/bin/python3: No module named debugpy.adapter".into());
    let missing = debug_start(&fx.core, "python3 -m pytest -k cart", Vec::new()).await;
    let message = missing.err().map(|e| e.message).unwrap_or_default();
    assert!(message.starts_with("debugpy is not installed"), "{message}");

    for command in [
        "python3 a.py | tee log",
        "node server.js",
        "pytest -x",
        "python3 $HOME/a.py",
        "make test",
    ] {
        let refused = fx
            .core
            .debug_start(&caller(), command, "Find the bug", &[])
            .await;
        assert_eq!(
            refused.err().map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{command}"
        );
    }
    // Outside a sandbox only the task's own code, as an eval would run
    // unasked; on a computer without one, refused before anyone is asked.
    for command in [
        "/usr/bin/git status",
        "python3 -m http.server",
        "python3 ../other/a.py",
    ] {
        let outside = fx
            .core
            .debug_start(&caller(), command, "Find the bug", &[])
            .await;
        assert_eq!(
            outside.err().map(|e| e.code),
            Some(ErrorCode::Forbidden),
            "{command}"
        );
    }
    let nothing = fx.core.debug_stack(&caller(), None).await;
    assert_eq!(nothing.err().map(|e| e.code), Some(ErrorCode::Conflict));
}

#[tokio::test(start_paused = true)]
async fn in_a_sandbox_any_program_is_debugged_inside_it() {
    let fx = fx_in(true).await;
    let started = debug_start(&fx.core, "/usr/bin/git status", Vec::new()).await;
    assert!(started.is_ok(), "{started:?}");
    let line = fx
        .dbg
        .started
        .lock()
        .map(|s| s[0].1.clone())
        .unwrap_or_else(|e| panic!("{e}"));
    // The fake sandbox wrapped the adapter line.
    assert!(
        line.args
            .iter()
            .any(|a| a.to_string_lossy().contains("lldb-dap")),
        "{line:?}"
    );
    assert!(
        line.env.iter().any(|(k, _)| k == "OVRA_FAKE_SANDBOX"),
        "{line:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn stopping_the_agent_asks_the_debugger_to_end_its_program() {
    let fx = fx().await;
    debug_start(&fx.core, "./target/debug/app", Vec::new())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    ok(
        &fx.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    for _ in 0..50 {
        if requests(&fx.dbg).contains(&"disconnect".to_owned()) {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(last(&fx.dbg, "disconnect")["terminateDebuggee"], true);
    let nothing = fx.core.debug_stack(&caller(), None).await;
    assert_eq!(nothing.err().map(|e| e.code), Some(ErrorCode::Conflict));
}

#[test]
fn commands_split_as_a_shell_would_and_pick_their_adapter() {
    assert_eq!(
        words(r#"python3 'my app.py' "a \"b\"" c\ d"#).ok(),
        Some(vec![
            "python3".into(),
            "my app.py".into(),
            r#"a "b""#.into(),
            "c d".into()
        ])
    );
    assert_eq!(
        words(r#"a "\$x\`""#).ok(),
        Some(vec!["a".into(), "$x`".into()])
    );
    for refused in [
        "a && b", "a; b", "a > f", "a `b`", "a \"$X\"", "a *.py", "a 'b",
    ] {
        assert!(words(refused).is_err(), "{refused}");
    }
    let cwd = std::path::Path::new(crate::test_path!("/work"));
    let module = Launch::of("python -m pytest -x", cwd).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(module.adapter, Adapter::Debugpy);
    assert_eq!(module.arguments["module"], "pytest");
    assert_eq!(module.arguments["args"], json!(["-x"]));
    let built = Launch::of("RUST_LOG=debug ./target/debug/app --port 1", cwd)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(built.adapter, Adapter::Lldb);
    assert_eq!(built.arguments["env"], json!(["RUST_LOG=debug"]));
    assert_eq!(built.arguments["args"], json!(["--port", "1"]));
    assert!(Launch::of("python3 -c 'print(1)'", cwd).is_err());
    // Quoted, it is the program's name, as a shell takes it.
    assert!(Launch::of("'A=b' ./app", cwd).is_err());
    assert!(Launch::of("A=b ./app", cwd).is_ok_and(|l| l.arguments["env"] == json!(["A=b"])));
    assert!(built.own(cwd));
    assert!(module.own(cwd));
    assert!(!Launch::of("python3 -m http.server", cwd).is_ok_and(|l| l.own(cwd)));
}

#[tokio::test(start_paused = true)]
async fn the_editor_gets_the_agents_breakpoints_and_where_it_stopped() {
    let fx = fx().await;
    let dir = crate::test_path!("/work/a");
    fx.dbg
        .steps
        .lock()
        .unwrap_or_else(|e| panic!("{e}"))
        .push_back(FakeDebugStep::Stop {
            reason: "breakpoint".into(),
            frame: frame("slow", &format!("{dir}/src/app.py"), 3),
        });
    let mut rx = fx.core.subscribe();
    debug_start(
        &fx.core,
        "python3 src/app.py",
        vec![("src/app.py".into(), 3, None)],
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let told = loop {
        if let Some(Event::Debug(e)) = Core::next_event(&mut rx).await {
            break e;
        }
    };
    assert_eq!(
        told,
        crate::protocol::debug::DebugEvent::Changed {
            project: crate::protocol::projects::ProjectId("p1".into())
        }
    );
    let marks = |core: &Core| {
        let core = core.clone();
        async move {
            match ok(
                &core,
                json!({"method": "debug.marks", "params": {"project": "p1"}}),
            )
            .await
            {
                Response::Debug(crate::protocol::debug::DebugResponse::Marks { marks }) => marks
                    .into_iter()
                    .map(|m| (m.file, m.line, m.stopped))
                    .collect::<Vec<_>>(),
                other => panic!("{other:?}"),
            }
        }
    };
    assert_eq!(
        marks(&fx.core).await,
        [
            ("src/app.py".to_owned(), 3, false),
            ("src/app.py".to_owned(), 3, true)
        ]
    );
    fx.core
        .debug_stop(&caller())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(marks(&fx.core).await.is_empty());
}
