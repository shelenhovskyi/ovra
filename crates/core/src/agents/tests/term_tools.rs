//! Agents' terminals (`agents::term_tools`).

use super::*;
use crate::fakes::EchoTerminals;
use crate::fakes::wait;
use crate::protocol::terminals::{AgentTerminal, TerminalId, TerminalsEvent};
use crate::services::{ToolCaller, ToolRole};

struct Fx {
    core: Core,
    terminals: Arc<EchoTerminals>,
    sandbox: Arc<crate::fakes::FakeSandbox>,
}

/// A session outside a sandbox at the default level.
async fn fx() -> Fx {
    fx_with(false, None, vec![vec![]]).await
}

/// A session at `access` (the default when `None`), in a sandbox when
/// `sandboxed` (on a computer without one otherwise), playing `turns`.
async fn fx_with(sandboxed: bool, access: Option<&str>, turns: Vec<Vec<Step>>) -> Fx {
    fx_starting(sandboxed, access, false, turns).await
}

/// [`fx_with`]; `plan_first` starts the task planning first.
async fn fx_starting(
    sandboxed: bool,
    access: Option<&str>,
    plan_first: bool,
    turns: Vec<Vec<Step>>,
) -> Fx {
    let terminals = Arc::new(EchoTerminals::default());
    let agent = ScriptedAgent::new(turns);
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
    let sandbox = Arc::new(crate::fakes::FakeSandbox::available());
    let mut core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(agent))
        .terminals(terminals.clone());
    // Without one, no command can be contained either.
    if sandboxed {
        core = core.sandbox(sandbox.clone());
    }
    let core = core.build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("build it");
    if let Some(access) = access {
        begin["params"]["access"] = json!(access);
    }
    if plan_first {
        begin["params"]["plan_first"] = json!(true);
    }
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    Fx {
        core,
        terminals,
        sandbox,
    }
}

/// The question `term_open` puts to the person: its reason, and whether
/// it offers "Always allow".
async fn question(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> (String, String, bool) {
    loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) = Core::next_event(rx).await
        {
            let reason = r.reason.map(|r| r.text).unwrap_or_default();
            break (r.id.0, reason, r.always.is_some());
        }
    }
}

fn caller(session: &str) -> ToolCaller {
    ToolCaller {
        session: crate::protocol::agents::SessionId(session.into()),
        project: crate::protocol::projects::ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

/// Calls `term_open` with `command` and answers the person's question
/// with `decision`.
async fn open(core: &Core, command: &'static str, decision: &str) -> Result<String, ProtocolError> {
    let mut rx = core.subscribe();
    let call = {
        let core = core.clone();
        tokio::spawn(async move { core.term_open(&caller("s1"), command, "Try the REPL").await })
    };
    let (id, reason, always) = question(&mut rx).await;
    assert!(reason.contains("not asked about"), "{reason}");
    // Outside a sandbox no rule may open it unasked later.
    assert!(!always);
    ok(
        core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": decision}}),
    )
    .await;
    call.await.unwrap_or_else(|e| panic!("{e}"))
}

async fn agents(core: &Core) -> Vec<AgentTerminal> {
    match ok(core, json!({"method": "terminals.agents"})).await {
        Response::Terminals(TerminalsResponse::Agents { terminals }) => terminals,
        other => panic!("{other:?}"),
    }
}

fn t1() -> TerminalId {
    TerminalId("t1".into())
}

#[tokio::test(start_paused = true)]
async fn an_agent_opens_a_terminal_types_into_it_and_reads_its_screen() {
    let fx = fx().await;
    let mut rx = fx.core.subscribe();
    let opened = open(&fx.core, "python3", "allow").await;
    assert!(opened.is_ok_and(|a| a.contains("Terminal t1 still runs")));
    let commands = fx
        .terminals
        .commands
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();
    assert_eq!(commands[0].1.args, ["-c", "python3"]);
    let listed = agents(&fx.core).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].description, "Try the REPL");
    assert!(!listed[0].taken);
    let told = loop {
        if let Some(Event::Terminals(TerminalsEvent::Agents { terminals })) =
            Core::next_event(&mut rx).await
        {
            break terminals;
        }
    };
    assert_eq!(told, listed);

    let keys = ["print(<b>)".to_owned(), "Enter".to_owned()];
    let screen = fx
        .core
        .term_send(&caller("s1"), &t1(), &keys, false, None)
        .await;
    let screen = screen.unwrap_or_else(|e| panic!("{e}"));
    // What the program shows is data, escaped so it cannot end the wrapper.
    assert!(
        screen.contains("<untrusted origin=\"terminal\">print(&lt;b&gt;)</untrusted>"),
        "{screen}"
    );

    let read = fx.core.term_screen(&caller("s1"), &t1(), 0, 0).await;
    assert!(read.is_ok_and(|r| r.starts_with("Its screen. Terminal t1")));
    fx.core
        .term_close(&caller("s1"), &t1())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(agents(&fx.core).await.is_empty());
    assert!(fx.terminals.open_terminals().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_terminal_the_person_refuses_does_not_open() {
    let fx = fx().await;
    let err = open(&fx.core, "psql", "deny").await.err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(fx.terminals.open_terminals().is_empty());
    assert!(agents(&fx.core).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_editor_opens_in_a_terminal_though_bash_would_turn_it_back() {
    let fx = fx().await;
    let opened = open(&fx.core, "vim notes.txt", "allow").await;
    assert!(opened.is_ok(), "{opened:?}");
}

#[tokio::test(start_paused = true)]
async fn the_person_takes_a_terminal_over_and_the_agents_keys_wait() {
    let fx = fx().await;
    open(&fx.core, "python3", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let take = json!({"method": "terminals.take", "params": {"id": "t1", "taken": true}});
    ok(&fx.core, take).await;
    assert!(agents(&fx.core).await[0].taken);
    let keys = ["1".to_owned()];
    let refused = fx
        .core
        .term_send(&caller("s1"), &t1(), &keys, false, None)
        .await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Conflict));
    // Reading still works while the person types.
    assert!(
        fx.core
            .term_screen(&caller("s1"), &t1(), 0, 0)
            .await
            .is_ok()
    );
    let back = json!({"method": "terminals.take", "params": {"id": "t1", "taken": false}});
    ok(&fx.core, back).await;
    assert!(
        fx.core
            .term_send(&caller("s1"), &t1(), &keys, false, None)
            .await
            .is_ok()
    );
}

#[tokio::test(start_paused = true)]
async fn another_sessions_terminal_is_not_the_agents() {
    let fx = fx().await;
    open(&fx.core, "python3", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let keys = ["1".to_owned()];
    let other = fx
        .core
        .term_send(&caller("s2"), &t1(), &keys, false, None)
        .await;
    assert_eq!(other.err().map(|e| e.code), Some(ErrorCode::NotFound));
    let closed = fx.core.term_close(&caller("s2"), &t1()).await;
    assert_eq!(closed.err().map(|e| e.code), Some(ErrorCode::NotFound));
    assert_eq!(agents(&fx.core).await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn stopping_the_session_closes_its_terminals() {
    let fx = fx().await;
    open(&fx.core, "python3", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    ok(
        &fx.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    assert!(agents(&fx.core).await.is_empty());
    assert!(fx.terminals.open_terminals().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_person_closing_an_agents_terminal_forgets_it() {
    let fx = fx().await;
    open(&fx.core, "python3", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    ok(
        &fx.core,
        json!({"method": "terminals.close", "params": {"id": "t1"}}),
    )
    .await;
    assert!(agents(&fx.core).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn outside_a_sandbox_full_access_still_asks_before_the_agent_types_unchecked() {
    let fx = fx_with(false, Some("full_access"), vec![vec![]]).await;
    // Bash would run it unasked at full access; a terminal asks.
    let opened = open(&fx.core, "python3", "allow").await;
    assert!(opened.is_ok(), "{opened:?}");
}

/// Says the session `s1` runs in Claude's auto mode, as its first line would.
fn in_auto_mode(core: &Core) {
    crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s1".into()),
        crate::protocol::projects::ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    )
    .auto_mode(true);
}

#[tokio::test(start_paused = true)]
async fn at_auto_in_claudes_auto_mode_a_terminal_opens_unasked() {
    let fx = fx_with(false, Some("auto"), vec![vec![]]).await;
    in_auto_mode(&fx.core);
    // The classifier judges each term_send, as each Bash call.
    let run = "fvm flutter run --flavor development -d emulator-5554 2>&1 | tee $TMPDIR/ct-run.log";
    let opened = fx.core.term_open(&caller("s1"), run, "Run the app").await;
    assert!(opened.is_ok(), "{opened:?}");
    let keys = ["r".to_owned()];
    let typed = fx
        .core
        .term_send(&caller("s1"), &t1(), &keys, false, None)
        .await;
    assert!(typed.is_ok(), "{typed:?}");
}

/// Full access's text rules ("Always asks") no longer stand before the
/// classifier, which judged `term_open` (ADR 0032, amendment 2026-12-10);
/// the person's own ask rule still asks.
#[tokio::test(start_paused = true)]
async fn at_auto_in_claudes_auto_mode_only_the_persons_rules_ask() {
    let fx = fx_with(false, Some("auto"), vec![vec![]]).await;
    in_auto_mode(&fx.core);
    let opened = fx
        .core
        .term_open(&caller("s1"), "source .env && flutter run", "Run the app")
        .await;
    assert!(opened.is_ok(), "{opened:?}");
    let got = ok(
        &fx.core,
        json!({"method": "policy.get", "params": {"project": "p1"}}),
    )
    .await;
    let mut policy = serde_json::to_value(got).unwrap_or_else(|e| panic!("{e}"));
    let mut policy = policy
        .get_mut("data")
        .map(serde_json::Value::take)
        .unwrap_or(policy);
    if let Some(rules) = policy["rules"].as_array_mut() {
        rules.push(json!({"tool": "Bash", "match": "psql", "action": "ask"}));
    }
    ok(
        &fx.core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": policy}}),
    )
    .await;
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move {
            core.term_open(&caller("s1"), "psql", "Look at the data")
                .await
        })
    };
    let (id, _, _) = question(&mut rx).await;
    let answer = json!({"method": "permissions.answer", "params": {"id": id, "decision": "deny"}});
    ok(&fx.core, answer).await;
    let opened = call.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(opened.err().map(|e| e.code), Some(ErrorCode::Forbidden));
}

/// From the agent's script the classifier judged only the script: the
/// terminal's command keeps "Always asks", and a script cannot wait.
#[tokio::test(start_paused = true)]
async fn at_auto_a_terminal_from_a_script_keeps_the_always_asks_list() {
    let fx = fx_with(false, Some("auto"), vec![vec![]]).await;
    in_auto_mode(&fx.core);
    let (opened, waits) = crate::code::as_script_call(
        caller("s1").session,
        fx.core
            .term_open(&caller("s1"), "source .env && flutter run", "Run the app"),
    )
    .await;
    assert_eq!(
        (opened.err().map(|e| e.code), waits),
        (Some(ErrorCode::Forbidden), true)
    );
    assert!(fx.terminals.open_terminals().is_empty());
}

/// Keys the classifier did not judge never go into a terminal that opened
/// unasked: not from the agent's script, nor once the CLI asked about the
/// `term_send` call. A `term_open` the CLI asked about goes to the person.
#[tokio::test(start_paused = true)]
async fn at_auto_keys_and_terminals_the_classifier_did_not_pass_are_not_unasked() {
    let fx = fx_with(false, Some("auto"), vec![vec![]]).await;
    in_auto_mode(&fx.core);
    let opened = fx
        .core
        .term_open(&caller("s1"), "flutter run", "Run the app")
        .await;
    assert!(opened.is_ok(), "{opened:?}");
    let keys = ["r".to_owned()];
    let (typed, _) = crate::code::as_script_call(
        caller("s1").session,
        fx.core.term_send(&caller("s1"), &t1(), &keys, false, None),
    )
    .await;
    assert_eq!(typed.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    let host = crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s1".into()),
        crate::protocol::projects::ProjectId("p1".into()),
        fx.core.inner_sessions(),
        fx.core.sink(),
    );
    let send = crate::fakes::tool("mcp__ovra__term_send", json!({"id": t1().0, "keys": ["r"]}));
    let _ = host.ask(send, None, None).await;
    let typed = fx
        .core
        .term_send(&caller("s1"), &t1(), &keys, false, None)
        .await;
    assert_eq!(typed.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    // Its next call, which the classifier passed, types.
    let typed = fx
        .core
        .term_send(&caller("s1"), &t1(), &keys, false, None)
        .await;
    assert!(typed.is_ok(), "{typed:?}");
    let opening = crate::fakes::tool(
        "mcp__ovra__term_open",
        json!({"command": "python3", "description": "Try it"}),
    );
    let _ = host.ask(opening, None, None).await;
    let asked = open(&fx.core, "python3", "deny").await;
    assert_eq!(asked.err().map(|e| e.code), Some(ErrorCode::Forbidden));
}

#[tokio::test(start_paused = true)]
async fn below_auto_a_terminal_asks_though_claude_runs_in_auto_mode() {
    let fx = fx_with(false, Some("ask_first"), vec![vec![]]).await;
    in_auto_mode(&fx.core);
    let opened = open(&fx.core, "flutter run", "allow").await;
    assert!(opened.is_ok(), "{opened:?}");
}

#[tokio::test(start_paused = true)]
async fn a_terminal_opened_unasked_takes_no_keys_once_the_level_is_lowered() {
    let fx = fx_with(false, Some("auto"), vec![vec![]]).await;
    in_auto_mode(&fx.core);
    let opened = fx
        .core
        .term_open(&caller("s1"), "flutter run", "Run the app")
        .await;
    assert!(opened.is_ok(), "{opened:?}");
    let lower = json!({"method": "agents.set_access", "params": {
        "session": "s1", "level": "ask_first", "run_waiting": []}});
    ok(&fx.core, lower).await;
    // Claude still runs in auto mode until it starts again.
    let keys = ["r".to_owned()];
    let refused = fx
        .core
        .term_send(&caller("s1"), &t1(), &keys, false, None)
        .await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Conflict));
}

#[tokio::test(start_paused = true)]
async fn at_auto_before_claude_says_it_runs_in_auto_mode_a_terminal_asks() {
    let fx = fx_with(false, Some("auto"), vec![vec![]]).await;
    let opened = open(&fx.core, "flutter run", "allow").await;
    assert!(opened.is_ok(), "{opened:?}");
}

#[tokio::test(start_paused = true)]
async fn a_sandboxed_agents_terminal_opens_in_its_sandbox() {
    let fx = fx_with(true, Some("full_access"), vec![vec![]]).await;
    // In the sandbox it is decided as its Bash call: here, unasked.
    fx.core
        .term_open(&caller("s1"), "python3", "Try the REPL")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let commands = fx
        .terminals
        .commands
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();
    assert!(
        commands[0]
            .1
            .env
            .contains(&("OVRA_FAKE_SANDBOX".into(), Some("1".into())))
    );
    let wrapped = fx.sandbox.wrapped.lock().map(|w| w.len()).unwrap_or(0);
    assert_eq!(wrapped, 1);
}

#[tokio::test(start_paused = true)]
async fn a_terminal_the_session_stopped_for_while_asked_does_not_stay() {
    let fx = fx().await;
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move { core.term_open(&caller("s1"), "python3", "Try it").await })
    };
    question(&mut rx).await;
    ok(
        &fx.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    let opened = call.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(opened.is_err());
    assert!(fx.terminals.open_terminals().is_empty());
    assert!(agents(&fx.core).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_ended_session_leaves_no_terminals() {
    let fx = fx_with(
        false,
        None,
        vec![vec![], vec![Step::Fail("the agent process exited")]],
    )
    .await;
    open(&fx.core, "python3", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let mut rx = fx.core.subscribe();
    ok(
        &fx.core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "go on"}}),
    )
    .await;
    until(
        &mut rx,
        AgentStatus::Failed {
            message: "the agent process exited".into(),
        },
    )
    .await;
    assert!(agents(&fx.core).await.is_empty());
    assert!(fx.terminals.open_terminals().is_empty());
}

#[tokio::test(start_paused = true)]
async fn at_bypass_a_terminal_opens_unasked_as_bash_would_run() {
    let fx = fx_with(false, Some("bypass"), vec![vec![]]).await;
    let opened = fx
        .core
        .term_open(&caller("s1"), "python3", "Try the REPL")
        .await;
    assert!(opened.is_ok(), "{opened:?}");
}

#[tokio::test(start_paused = true)]
async fn a_rule_that_refuses_the_command_refuses_its_terminal() {
    let fx = fx().await;
    let rules = json!({"rules": [{"tool": "Bash", "match": "psql", "action": "deny"}]});
    ok(
        &fx.core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": rules}}),
    )
    .await;
    let refused = fx
        .core
        .term_open(&caller("s1"), "psql", "Look at the data")
        .await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(fx.terminals.open_terminals().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_session_has_four_terminals_at_most() {
    let fx = fx_with(true, Some("full_access"), vec![vec![]]).await;
    for _ in 0..4 {
        fx.core
            .term_open(&caller("s1"), "python3", "Try the REPL")
            .await
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let fifth = fx
        .core
        .term_open(&caller("s1"), "python3", "One more")
        .await;
    assert_eq!(fifth.err().map(|e| e.code), Some(ErrorCode::Conflict));
    assert_eq!(agents(&fx.core).await.len(), 4);
}

#[tokio::test(start_paused = true)]
async fn at_bypass_a_planning_task_is_asked_as_for_bash() {
    let fx = fx_starting(false, Some("bypass"), true, vec![vec![]]).await;
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move { core.term_open(&caller("s1"), "python3", "Try it").await })
    };
    let (id, _, always) = question(&mut rx).await;
    assert!(!always);
    ok(
        &fx.core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": "deny"}}),
    )
    .await;
    let refused = call.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
}

/// The fake terminal `t1`'s output count.
fn seq(fx: &Fx) -> u64 {
    use crate::services::TerminalService;
    fx.terminals.screen(&t1(), 0).map_or(0, |s| s.seq)
}

/// Starts `app_reload` on `t1`; returns once the fake terminal echoed
/// the key it pressed.
async fn reloading(fx: &Fx, full: bool) -> tokio::task::JoinHandle<Result<String, ProtocolError>> {
    let before = seq(fx);
    let reload = {
        let core = fx.core.clone();
        tokio::spawn(async move { core.app_reload(&caller("s1"), &t1(), full).await })
    };
    wait::until("new terminal output", || seq(fx) != before).await;
    reload
}

fn prints(fx: &Fx, text: &str) {
    use crate::services::TerminalService;
    fx.terminals
        .input(&t1(), text)
        .unwrap_or_else(|e| panic!("{e}"));
}

#[tokio::test(start_paused = true)]
async fn app_reload_presses_the_key_and_answers_when_the_app_says_it_reloaded() {
    let fx = fx().await;
    open(&fx.core, "flutter run -d ios", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let reload = reloading(&fx, false).await;
    prints(&fx, "\r\nReloaded 1 of 812 libraries in 310ms.\r\n");
    let answer = reload.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(
        answer
            .as_ref()
            .is_ok_and(|a| a.starts_with("Hot reloaded") && a.contains("Reloaded 1 of 812")),
        "{answer:?}"
    );

    // The old end line is not this restart's: the answer waits it out.
    let full = fx.core.app_reload(&caller("s1"), &t1(), true).await;
    assert!(full.is_ok_and(|a| a.starts_with("Pressed it, but saw no end")));

    // The compiler turns it down.
    let reload = reloading(&fx, false).await;
    prints(
        &fx,
        "\r\nHot reload was rejected:\r\nConst class cannot remove fields\r\n",
    );
    let rejected = reload.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(rejected.is_ok_and(|a| a.starts_with("The reload failed")));

    // The app quits instead.
    let reload = reloading(&fx, true).await;
    fx.terminals.exit(&t1());
    let ended = reload.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(ended.is_ok_and(|a| a.starts_with("The app ended")));
}

#[tokio::test(start_paused = true)]
async fn a_metro_reload_is_answered_when_bundled_not_when_it_starts() {
    let fx = fx().await;
    open(&fx.core, "npx expo start", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let reload = reloading(&fx, false).await;
    prints(&fx, "\r\n\u{203a} Reloading apps\r\n");
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    assert!(!reload.is_finished());
    prints(&fx, "iOS Bundled 300ms index.js (812 modules)\r\n");
    let answer = reload.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(answer.is_ok_and(|a| a.starts_with("Reloaded")));
}

#[tokio::test(start_paused = true)]
async fn app_devtools_gives_the_latest_links_even_while_the_person_types() {
    let fx = fx().await;
    open(&fx.core, "flutter run", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let none = fx.core.app_devtools(&caller("s1"), &t1()).await;
    assert!(none.is_ok_and(|a| a.contains("no debugger or DevTools link yet")));
    prints(
        &fx,
        "A Dart VM Service is available at: http://127.0.0.1:50123/old=/\r\n\
         A Dart VM Service is available at: http://127.0.0.1:50999/new=/\r\n",
    );
    let take = json!({"method": "terminals.take", "params": {"id": "t1", "taken": true}});
    ok(&fx.core, take).await;
    let links = fx
        .core
        .app_devtools(&caller("s1"), &t1())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(links.contains("<untrusted origin=\"terminal\">"), "{links}");
    assert!(links.contains("50999/new") && !links.contains("50123/old"));
    let other = fx.core.app_devtools(&caller("s2"), &t1()).await;
    assert_eq!(other.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test(start_paused = true)]
async fn app_reload_refuses_a_terminal_without_an_app_or_one_the_person_took() {
    let expo = fx().await;
    open(&expo.core, "npx expo start", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let take = json!({"method": "terminals.take", "params": {"id": "t1", "taken": true}});
    ok(&expo.core, take).await;
    let taken = expo.core.app_reload(&caller("s1"), &t1(), false).await;
    assert_eq!(taken.err().map(|e| e.code), Some(ErrorCode::Conflict));
    let other = expo.core.app_reload(&caller("s2"), &t1(), false).await;
    assert_eq!(other.err().map(|e| e.code), Some(ErrorCode::NotFound));

    let python = fx().await;
    open(&python.core, "python3", "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let not_an_app = python.core.app_reload(&caller("s1"), &t1(), false).await;
    assert_eq!(
        not_an_app.err().map(|e| e.code),
        Some(ErrorCode::BadRequest)
    );
}

#[tokio::test(start_paused = true)]
async fn an_ended_sessions_requests_are_marked_to_go_and_kept_again_once_it_works() {
    let fx = fx_with(
        false,
        None,
        vec![vec![], vec![Step::Fail("the agent process exited")], vec![]],
    )
    .await;
    let s1 = crate::protocol::agents::SessionId("s1".into());
    let mut rx = fx.core.subscribe();
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "go on"}});
    ok(&fx.core, send).await;
    until(
        &mut rx,
        AgentStatus::Failed {
            message: "the agent process exited".into(),
        },
    )
    .await;
    assert!(fx.core.net().ended(&s1));
    let resume = json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "again"}});
    ok(&fx.core, resume).await;
    until(&mut rx, AgentStatus::Working).await;
    assert!(!fx.core.net().ended(&s1));
}
