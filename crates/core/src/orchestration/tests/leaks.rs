//! Keys in a worker's added lines: the review warns, the lead hears it,
//! and the person can call a line fine.

use super::*;
use crate::protocol::review::{ReviewWarning, ReviewWarningKind};

/// An AWS key id, built at run time so the repository holds none.
fn aws() -> String {
    format!("{}{}", "AK", "IA") + "A7KQ2ZR9XW4LM8PT"
}

async fn warnings(core: &Core, id: &str) -> Vec<ReviewWarning> {
    let asked = json!({"method": "review.warnings", "params": {"id": id}});
    match ok(core, asked).await {
        Response::Review(ReviewResponse::Warnings { warnings }) => warnings,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_key_in_a_workers_lines_reaches_its_lead_and_the_review_until_called_fine() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    let mut rx = f.core.subscribe();
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let text = format!("const id = \"{}\";\nconst port = 8080;\n", aws());
    f.wt.put(&worker.worktree, "config.ts", &text);
    let item = f
        .core
        .request_review(&caller("s2", ToolRole::Worker), None, "done")
        .await;
    let id = item.unwrap_or_else(|e| panic!("{e}")).id.0;

    let found = warnings(&f.core, &id).await;
    let keys: Vec<_> = found
        .iter()
        .filter(|w| w.kind == ReviewWarningKind::Key)
        .map(|w| (w.path.as_str(), w.line, w.text.as_deref()))
        .collect();
    assert_eq!(keys, [("config.ts", Some(1), Some("an AWS key"))]);

    let notes: Vec<String> = transcript(&f.core, "s1")
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText { text, .. } if text.contains("asked for review") => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("Lines it added look like keys or passwords")
            && notes[0].contains("config.ts:1 (an AWS key)"),
        "{notes:?}"
    );
    assert!(!notes[0].contains(&aws()), "never the key itself");

    // A line that holds no key cannot be called fine.
    let plain = json!({"method": "review.key_fine",
        "params": {"id": id, "path": "config.ts", "line": 2}});
    assert_eq!(code(call(&f.core, plain).await), ErrorCode::NotFound);
    let fine = json!({"method": "review.key_fine",
        "params": {"id": id, "path": "config.ts", "line": 1}});
    ok(&f.core, fine).await;
    assert!(
        warnings(&f.core, &id)
            .await
            .iter()
            .all(|w| w.kind != ReviewWarningKind::Key)
    );
    // The same text on another line of the file is still that line.
    f.wt.put(&worker.worktree, "config.ts", &format!("// id\n{text}"));
    assert!(
        warnings(&f.core, &id)
            .await
            .iter()
            .all(|w| w.kind != ReviewWarningKind::Key)
    );
}

/// What the lead was told after "asked for review" in `s1`'s transcript.
async fn review_notes(core: &Core) -> Vec<String> {
    transcript(core, "s1")
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText { text, .. } if text.contains("asked for review") => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_line_called_fine_stays_fine_in_the_tasks_next_item() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    let mut rx = f.core.subscribe();
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let line = format!("const id = \"{}\";", aws());
    f.wt.put(&worker.worktree, "config.ts", &format!("{line}\n"));
    let me = caller("s2", ToolRole::Worker);
    let first = f.core.request_review(&me, None, "done").await;
    let first = first.unwrap_or_else(|e| panic!("{e}"));
    let fine = json!({"method": "review.key_fine",
        "params": {"id": first.id.0, "path": "config.ts", "line": 1}});
    ok(&f.core, fine).await;
    let item = reviews(&f.core)
        .await
        .into_iter()
        .find(|i| i.id == first.id);
    let item = item.unwrap_or_else(|| panic!("no item"));
    ok(&f.core, approve_seen(&item, false)).await;

    // The worker writes the same line again: the task's next item.
    let text = format!("{line}\n// again\n{line}\n");
    f.wt.put(&worker.worktree, "config.ts", &text);
    let next = f.core.request_review(&me, None, "more").await;
    let next = next.unwrap_or_else(|e| panic!("{e}")).id.0;
    assert_ne!(next, first.id.0);
    let found = warnings(&f.core, &next).await;
    assert!(
        found.iter().all(|w| w.kind != ReviewWarningKind::Key),
        "{found:?}"
    );
    let notes = review_notes(&f.core).await;
    assert!(
        notes.iter().skip(1).all(|n| !n.contains("look like keys")),
        "{notes:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_busy_worker_s_lead_hears_of_the_key_once_its_turn_ends() {
    let agent = ScriptedAgent::new(Vec::new())
        .for_role(
            ToolRole::Coordinator,
            vec![vec![Step::Say("on it")], vec![Step::Say("I look.")]],
        )
        .for_role(ToolRole::Worker, vec![vec![Step::Partial("writing")]]);
    let f = fx_of(agent, None).await;
    start_task(&f.core, 3).await;
    let mut rx = f.core.subscribe();
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Working).await;
    f.wt.put(
        &worker.worktree,
        "config.ts",
        &format!("const id = \"{}\";\n", aws()),
    );
    let asked = f
        .core
        .request_review(&caller("s2", ToolRole::Worker), None, "done")
        .await;
    assert!(asked.is_ok(), "{asked:?}");
    assert!(review_notes(&f.core).await.is_empty(), "not mid-turn");

    ok(
        &f.core,
        json!({"method": "agents.interrupt", "params": {"session": "s2"}}),
    )
    .await;
    while review_notes(&f.core).await.is_empty() {
        if Core::next_event(&mut rx).await.is_none() {
            panic!("core closed");
        }
    }
    let notes = review_notes(&f.core).await;
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("asked for review and ended its turn. Lines it added look like keys")
            && notes[0].contains("config.ts:1 (an AWS key)"),
        "{notes:?}"
    );
    // Said once: the next "asked for review" does not repeat it.
    assert_eq!(crate::orchestration::leaks::said(&f.core, &sid("s2")), "");
}

#[tokio::test]
async fn it_s_fine_sticks_for_a_path_with_a_hidden_character() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    let mut rx = f.core.subscribe();
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let text = format!("const id = \"{}\";\n", aws());
    f.wt.put(&worker.worktree, "con\u{200b}fig.ts", &text);
    let item = f
        .core
        .request_review(&caller("s2", ToolRole::Worker), None, "done")
        .await;
    let id = item.unwrap_or_else(|e| panic!("{e}")).id.0;
    let found = warnings(&f.core, &id).await;
    let named: Vec<_> = found
        .iter()
        .filter(|w| w.kind == ReviewWarningKind::Key)
        .map(|w| w.path.as_str())
        .collect();
    assert_eq!(named, ["config.ts"], "the warning names it cleaned");
    // The person answers the warning as it names the file.
    let fine = json!({"method": "review.key_fine",
        "params": {"id": id, "path": "config.ts", "line": 1}});
    ok(&f.core, fine).await;
    let found = warnings(&f.core, &id).await;
    assert!(
        found.iter().all(|w| w.kind != ReviewWarningKind::Key),
        "{found:?}"
    );
}
