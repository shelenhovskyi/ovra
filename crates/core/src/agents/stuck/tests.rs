use serde_json::json;

use super::*;
use crate::protocol::agents::{MessageFrom, ToolKind};

fn call(id: &str, name: &str, command: &str) -> AgentMessage {
    AgentMessage::ToolUse {
        id: id.into(),
        name: name.into(),
        input: json!({"command": command}),
        call: ToolCall {
            kind: ToolKind::Execute,
            command: Some(command.into()),
            ..ToolCall::default()
        },
        parent: None,
    }
}

fn result(id: &str, output: &str, is_error: bool) -> AgentMessage {
    AgentMessage::ToolResult {
        tool_use_id: id.into(),
        output: output.into(),
        is_error,
        parent: None,
    }
}

/// Runs `command` once with `output`.
fn run(watch: &mut Watch, n: u32, command: &str, output: &str, is_error: bool) {
    let id = format!("t{n}");
    watch.see(&call(&id, "Bash", command));
    watch.see(&result(&id, output, is_error));
}

#[tokio::test]
async fn the_same_call_with_the_same_result_three_times_is_a_loop() {
    let mut watch = Watch::default();
    run(&mut watch, 1, "cargo test", "1 failed", true);
    run(&mut watch, 2, "cargo test", "1 failed", true);
    assert_eq!(watch.hint(), None);
    run(&mut watch, 3, "cargo test", "1 failed", true);
    insta::assert_json_snapshot!(watch.hint(), @r#"
    {
      "kind": "repeating",
      "name": "Bash",
      "call": {
        "kind": "execute",
        "command": "cargo test"
      },
      "times": 3
    }
    "#);
    // Told once; a new turn takes the hint along.
    assert!(watch.changed().is_some());
    assert_eq!(watch.changed(), None);
    watch.see(&AgentMessage::UserText {
        at_ms: None,
        text: "try another way".into(),
        from: MessageFrom::Person,
    });
    assert_eq!(
        watch.changed(),
        Some(Change {
            stuck: None,
            lead: false
        })
    );
}

#[tokio::test]
async fn a_rerun_that_gets_a_new_result_is_progress() {
    let mut watch = Watch::default();
    for (n, output) in ["3 failed", "2 failed", "1 failed", "ok"]
        .iter()
        .enumerate()
    {
        run(&mut watch, n as u32, "cargo test", output, false);
    }
    assert_eq!(watch.hint(), None);
}

#[tokio::test]
async fn failures_in_a_row_until_one_works() {
    let mut watch = Watch::default();
    for n in 0..5 {
        run(&mut watch, n, &format!("try {n}"), "not found", true);
    }
    assert_eq!(watch.hint(), Some(Stuck::Failing { times: 5 }));
    run(&mut watch, 9, "ls", "a", false);
    assert_eq!(watch.hint(), None);
}

#[tokio::test]
async fn ovra_tools_subagents_and_old_calls_do_not_count() {
    let mut watch = Watch::default();
    // A coordinator that asks about its workers while it waits.
    for n in 0..4 {
        let id = format!("w{n}");
        watch.see(&call(&id, "mcp__ovra__list_agents", ""));
        watch.see(&result(&id, "working", false));
    }
    // Subagents that each run the same thing.
    for n in 0..4 {
        let id = format!("s{n}");
        let AgentMessage::ToolUse {
            id: i,
            name,
            input,
            call: c,
            ..
        } = call(&id, "Bash", "git status")
        else {
            unreachable!()
        };
        watch.see(&AgentMessage::ToolUse {
            id: i,
            name,
            input,
            call: c,
            parent: Some("task".into()),
        });
        watch.see(&AgentMessage::ToolResult {
            tool_use_id: id,
            output: "clean".into(),
            is_error: false,
            parent: Some("task".into()),
        });
    }
    assert_eq!(watch.hint(), None);
    // Three repeats that slid out of the window of recent calls.
    for n in 0..3 {
        run(&mut watch, n, "make", "same", false);
    }
    assert!(watch.hint().is_some());
    for n in 10..(10 + WINDOW as u32) {
        run(&mut watch, n, &format!("step {n}"), "ok", false);
    }
    assert_eq!(watch.hint(), None);
}

#[tokio::test(start_paused = true)]
async fn silence_while_working_until_the_agent_shows_something() {
    let mut watch = Watch::default();
    watch.status(&AgentStatus::Working);
    let now = Instant::now();
    assert_eq!(watch.silence(now), Some(now + SILENT));
    assert_eq!(watch.silence(now + SILENT), None);
    assert_eq!(watch.hint(), Some(Stuck::Silent { minutes: 10 }));
    watch.active();
    assert_eq!(watch.hint(), None);
    // A turn that ends clears what it repeated, too.
    for n in 0..3 {
        run(&mut watch, n, "make", "same", false);
    }
    watch.status(&AgentStatus::Idle);
    assert_eq!(watch.hint(), None);
}

fn edit(id: &str) -> AgentMessage {
    AgentMessage::ToolUse {
        id: id.into(),
        name: "Edit".into(),
        input: json!({"file_path": "a.rs"}),
        call: ToolCall {
            kind: ToolKind::Edit,
            paths: vec!["a.rs".into()],
            ..ToolCall::default()
        },
        parent: None,
    }
}

fn turn_end(tokens: u64) -> AgentMessage {
    AgentMessage::TurnEnd {
        usage: crate::protocol::agents::TurnUsage {
            input_tokens: tokens,
            ..Default::default()
        },
        point: None,
    }
}

#[tokio::test]
async fn repeated_steps_and_tokens_with_files_as_they_were_look_like_circles() {
    let mut watch = Watch::default();
    watch.changes_files(true);
    // Reads of ever new files are progress, however many (owner,
    // 2026-12-11: a part that reads a long history is no loop).
    for n in 0..QUIET_STEPS * 3 {
        run(&mut watch, n, &format!("cat f{n}"), &format!("{n}"), false);
    }
    assert_eq!(watch.hint(), None);
    // The same reads again, each its own result: no repeat in a row,
    // only no progress.
    for n in 0..QUIET_STEPS - 1 {
        run(&mut watch, n, &format!("cat f{n}"), "changed", false);
    }
    assert_eq!(watch.hint(), None);
    run(&mut watch, 999, "cat f0", "x", false);
    assert_eq!(
        watch.hint(),
        Some(Stuck::Spinning {
            steps: QUIET_STEPS,
            tokens: 0
        })
    );
    // A file it changed moves the work on; a failed edit does not.
    watch.see(&edit("e1"));
    watch.see(&result("e1", "no match", true));
    assert!(watch.hint().is_some());
    watch.see(&edit("e2"));
    watch.see(&result("e2", "ok", false));
    assert_eq!(watch.hint(), None);
    // Across turns, by tokens: a worker sent back again and again that
    // does the same again. A turn that made a new call does not count.
    run(&mut watch, 1, "cargo test", "1 failed", false);
    watch.see(&turn_end(QUIET_TOKENS));
    watch.status(&AgentStatus::Idle);
    assert_eq!(watch.hint(), None);
    run(&mut watch, 2, "cargo test", "1 failed", false);
    watch.see(&turn_end(QUIET_TOKENS / 2));
    run(&mut watch, 3, "cargo test", "1 failed", false);
    watch.see(&turn_end(QUIET_TOKENS / 2));
    assert!(matches!(watch.hint(), Some(Stuck::Spinning { tokens, .. }) if tokens == QUIET_TOKENS));
    // A command changed its files (the copy's watch saw it).
    watch.files_changed();
    assert_eq!(watch.hint(), None);
}

#[tokio::test]
async fn the_lead_hears_each_hint_once_not_each_new_count() {
    let mut watch = Watch::default();
    watch.changes_files(true);
    let mut lead = Vec::new();
    fn seen(watch: &mut Watch, lead: &mut Vec<bool>) {
        if let Some(change) = watch.changed() {
            lead.push(change.lead);
        }
    }
    // Failing 5, 6, 7 times: clients hear each count, the lead the first.
    for n in 0..7 {
        run(&mut watch, n, &format!("try {n}"), "not found", true);
        seen(&mut watch, &mut lead);
    }
    assert_eq!(lead, [true, false, false]);
    lead.clear();
    // Spinning on every step from 30: the lead hears at 30, then again
    // only when the count doubled.
    run(&mut watch, 100, "ls", "a", false);
    seen(&mut watch, &mut lead);
    for n in 0..QUIET_STEPS * 2 {
        run(&mut watch, 200 + n, "ls", &format!("{n}"), false);
        seen(&mut watch, &mut lead);
    }
    let heard: Vec<usize> = lead
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.then_some(i))
        .collect();
    assert_eq!(heard.len(), 2, "{lead:?}");
    // Its files changed: a new episode, heard again.
    watch.files_changed();
    seen(&mut watch, &mut lead);
    for n in 0..=QUIET_STEPS {
        run(&mut watch, 900 + n, "ls", &format!("{n}"), false);
        seen(&mut watch, &mut lead);
    }
    assert_eq!(lead.iter().filter(|l| **l).count(), 3);
}

#[tokio::test]
async fn a_lead_or_a_research_session_never_spins_for_files_it_leaves_alone() {
    let mut watch = Watch::default();
    for n in 0..QUIET_STEPS * 2 {
        run(&mut watch, n, &format!("cat f{n}"), &format!("{n}"), false);
    }
    watch.see(&turn_end(QUIET_TOKENS * 2));
    assert_eq!(watch.hint(), None);
}
