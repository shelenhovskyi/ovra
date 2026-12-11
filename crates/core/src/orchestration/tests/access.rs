//! A task's access level is shared by each of its sessions.

use super::*;
use crate::protocol::policy::AccessLevel;

async fn levels(core: &Core) -> Vec<(String, Option<AccessLevel>)> {
    let list = json!({"method": "agents.list", "params": {"project": "p1"}});
    match ok(core, list).await {
        Response::Agents(AgentsResponse::List(list)) => {
            list.into_iter().map(|s| (s.id.0, s.access)).collect()
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_tasks_level_shows_on_its_coordinator_and_its_workers() {
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "edit_files"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    assert!(worker.is_ok());
    let edit = Some(AccessLevel::EditFiles);
    assert_eq!(
        levels(&f.core).await,
        [("s1".to_owned(), edit), ("s2".to_owned(), edit)]
    );
}

#[tokio::test]
async fn a_solo_tasks_level_shows_on_its_worker_and_none_takes_the_projects() {
    let f = fx(say()).await;
    let solo = |access: Option<&str>| {
        let mut start = json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "fix the typo", "solo": true}});
        if let Some(access) = access {
            start["params"]["access"] = json!(access);
        }
        start
    };
    ok(&f.core, solo(Some("work_alone"))).await;
    ok(&f.core, solo(None)).await;
    assert_eq!(
        levels(&f.core).await,
        [
            ("s1".to_owned(), Some(AccessLevel::WorkAlone)),
            ("s2".to_owned(), Some(AccessLevel::EditFiles))
        ]
    );
}

#[tokio::test]
async fn a_level_set_on_a_part_holds_for_the_whole_task() {
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "ask_first"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let set = json!({"method": "agents.set_access", "params": {
        "session": "s2", "level": "work_alone"}});
    ok(&f.core, set).await;
    let alone = Some(AccessLevel::WorkAlone);
    assert_eq!(
        levels(&f.core).await,
        [("s1".to_owned(), alone), ("s2".to_owned(), alone)]
    );
    // A part started later takes the task's level as it is now.
    assert!(f.core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    assert_eq!(levels(&f.core).await[2], ("s3".to_owned(), alone));
}

/// The project's new tasks at full access, as the person sets it.
async fn new_tasks_full_access(core: &Core) {
    let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": {
        "rules": [], "quiet": true, "ask_commands": true, "unsandboxed": true,
        "new_tasks": "full_access"}}});
    ok(core, set).await;
}

#[tokio::test]
async fn a_coordinator_job_and_every_part_it_starts_take_the_projects_full_access() {
    let f = fx(say()).await;
    new_tasks_full_access(&f.core).await;
    // From the Coordinator conversation: the job starts without a level.
    if let Ok(mut error) = f.agent.answer_error.lock() {
        *error = Some("no answer".into());
    }
    let mut events = f.core.subscribe();
    let send = json!({"method": "coordinator.send", "params": {
        "project": "p1", "text": "triage the feedback"}});
    ok(&f.core, send).await;
    while levels(&f.core).await.is_empty() {
        let _ = Core::next_event(&mut events).await;
    }
    let boss = caller("s1", ToolRole::Coordinator);
    for name in ["a", "b"] {
        assert!(f.core.spawn_agent(&boss, name, "x", false).await.is_ok());
    }
    let full = Some(AccessLevel::Auto);
    assert_eq!(
        levels(&f.core).await,
        [
            ("s1".to_owned(), full),
            ("s2".to_owned(), full),
            ("s3".to_owned(), full)
        ]
    );
    // A part decides at full access: a command runs without asking.
    let part = crate::agents::AgentHost::new(
        sid("s2"),
        ProjectId("p1".into()),
        f.core.inner_sessions(),
        f.core.sink(),
    );
    for command in [
        "npm test",
        // Owner, 2026-12-04: a part's script edit, a temporary folder and
        // the person's own tools in `~/.claude/bin`.
        "python3 -I - <<'EOF'\np='App/Buy.swift'\ns=open(p).read()\nopen(p,'w').write(s.replace('a','b'))\nEOF",
        "cd /tmp && ~/.claude/bin/redmine raw /issues/1.json > /tmp/i1.json",
    ] {
        let call = crate::fakes::tool("Bash", json!({"command": command}));
        assert_eq!(
            part.ask(call, None, None).await.decision,
            crate::protocol::permissions::Decision::Allow,
            "{command}"
        );
    }
}

#[tokio::test]
async fn a_job_started_before_full_access_keeps_its_level_until_the_person_raises_it() {
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    // Looser new tasks never reach a running job (ADR 0019).
    new_tasks_full_access(&f.core).await;
    assert!(f.core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    let edit = Some(AccessLevel::EditFiles);
    assert!(levels(&f.core).await.iter().all(|(_, l)| *l == edit));
    // Raised from a part's own approval ("Change access…"), the whole job has it.
    let set = json!({"method": "agents.set_access", "params": {
        "session": "s3", "level": "full_access"}});
    ok(&f.core, set).await;
    // Full access, as an older client names it, is Auto.
    let full = Some(AccessLevel::Auto);
    assert!(levels(&f.core).await.iter().all(|(_, l)| *l == full));
}

#[tokio::test]
async fn a_coordinator_at_full_access_reads_its_parts_copies_in_ovras_data_unasked() {
    let agent = Arc::new(ScriptedAgent::new(say()));
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(agent)
        .worktrees(wt)
        .worktrees_dir(PathBuf::from(WORKTREES))
        .data_dir(PathBuf::from(crate::test_path!("/data")))
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "full_access"}});
    ok(&core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let copies = crate::orchestration::led_copies(&core, &sid("s1"));
    let [copy] = copies.as_slice() else {
        panic!("one part's copy: {copies:?}");
    };
    assert!(copy.starts_with(WORKTREES));
    let lead = crate::agents::AgentHost::new(
        sid("s1"),
        ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    );
    let file = copy.join("package.json").to_string_lossy().into_owned();
    let read = crate::fakes::tool("Read", json!({"file_path": file}));
    assert_eq!(
        lead.ask(read, None, None).await.decision,
        crate::protocol::permissions::Decision::Allow
    );
    // The part's copy is no one else's: its worker has none to lead, nor
    // has another task's coordinator.
    assert!(crate::orchestration::led_copies(&core, &sid("s2")).is_empty());
    let other = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "other work", "access": "full_access"}});
    ok(&core, other).await;
    let boss = caller("s3", ToolRole::Coordinator);
    assert!(core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    let theirs = crate::orchestration::led_copies(&core, &sid("s3"));
    assert_eq!(theirs.len(), 1);
    assert!(!theirs.contains(copy));
    assert_eq!(crate::orchestration::led_copies(&core, &sid("s1")), copies);
}

/// Each session's grants, in start order.
async fn grants_of(core: &Core) -> Vec<(String, usize)> {
    let mut all: Vec<_> = core
        .inner_sessions()
        .list(&crate::protocol::projects::ProjectId("p1".into()))
        .into_iter()
        .map(|info| (info.id.0, info.grants.len()))
        .collect();
    all.sort();
    all
}

#[tokio::test]
async fn a_grant_on_a_part_holds_for_the_whole_task_and_later_parts() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let grant = json!({"method": "agents.grant", "params": {
        "session": "s2", "path": crate::test_path!("/opt/sdk")}});
    ok(&f.core, grant).await;
    assert_eq!(
        grants_of(&f.core).await,
        [("s1".to_owned(), 1), ("s2".to_owned(), 1)]
    );
    // A part started later takes the task's grants as they are now.
    assert!(f.core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    assert_eq!(grants_of(&f.core).await[2], ("s3".to_owned(), 1));
}

/// The folder settings on `core`'s task board, as Ovra asked them, and by
/// whom.
fn folders_asked(core: &Core) -> Vec<(String, String, bool)> {
    use crate::protocol::board::{Author, EntryBody, SettingsChange};
    let boss = caller("s1", ToolRole::Coordinator);
    let (all, _) = core.board_read(&boss, 0).unwrap_or_else(|e| panic!("{e}"));
    all.iter()
        .filter_map(|e| match (&e.body, &e.author) {
            (EntryBody::Question { choices, .. }, Author::Worker { name }) => {
                Some((name, &choices.settings))
            }
            _ => None,
        })
        .flat_map(|(name, settings)| {
            settings.iter().filter_map(move |s| match s {
                SettingsChange::Folder { path, write } => {
                    Some((name.clone(), path.clone(), *write))
                }
                _ => None,
            })
        })
        .collect()
}

/// A host for session `id` of p1, as its runtime reports.
fn part(core: &Core, id: &str) -> crate::agents::AgentHost {
    crate::agents::AgentHost::new(
        SessionId(id.into()),
        crate::protocol::projects::ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    )
}

fn wanted(path: &str, write: bool) -> crate::protocol::agents::BoundaryGrant {
    crate::protocol::agents::BoundaryGrant {
        path: path.into(),
        write,
    }
}

#[tokio::test]
async fn a_folder_the_sandbox_kept_a_part_out_of_is_asked_of_the_person_once() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let part = part(&f.core, "s2");
    let sdk = crate::test_path!("/opt/sdk");
    let note = part.after_contained(vec![wanted(sdk, false)]);
    assert!(
        note.as_deref().is_some_and(|n| n.contains("Applied:")),
        "{note:?}"
    );
    // As the system writes it (`C:\opt\sdk` on Windows).
    let shown = std::path::Path::new(sdk)
        .components()
        .collect::<std::path::PathBuf>()
        .display()
        .to_string();
    assert_eq!(folders_asked(&f.core), [("w".into(), shown.clone(), false)]);
    // Asked once; the agent hears the same words.
    assert_eq!(part.after_contained(vec![wanted(sdk, false)]), note);
    assert_eq!(folders_asked(&f.core).len(), 1);
    // What a task never gets is never asked, and the agent hears the same:
    // keys, the project to write, other tasks' copies, a hiding character.
    let never = [
        wanted(crate::test_path!("/home/me/.ssh"), false),
        wanted(crate::test_path!("/work/a/src"), true),
        wanted(crate::test_path!("/work/b/.ovra-copies/t9"), false),
    ];
    assert_eq!(part.after_contained(never.to_vec()), note);
    let hidden = format!("{sdk}2\u{202e}x");
    assert_eq!(part.after_contained(vec![wanted(&hidden, false)]), note);
    assert_eq!(folders_asked(&f.core).len(), 1);
    // Refused again once it may read it: the command writes there.
    let grant = json!({"method": "agents.grant", "params": {"session": "s2", "path": sdk}});
    ok(&f.core, grant).await;
    let _ = part.after_contained(vec![wanted(sdk, false)]);
    assert_eq!(folders_asked(&f.core)[1], ("w".into(), shown, true));
    // An agent asks for no folder itself.
    let folder = crate::protocol::board::SettingsChange::Folder {
        path: sdk.into(),
        write: true,
    };
    assert!(
        f.core
            .board_request_settings(&caller("s2", ToolRole::Worker), vec![folder], "need it")
            .is_err()
    );
}

#[tokio::test(start_paused = true)]
async fn a_folder_question_the_board_refused_is_asked_again_later() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let part = part(&f.core, "s2");
    let folders: Vec<String> = (0..12)
        .map(|n| format!("{}{n}", crate::test_path!("/opt/f")))
        .collect();
    for three in folders.chunks(3) {
        let _ = part.after_contained(three.iter().map(|p| wanted(p, false)).collect());
    }
    let asked = folders_asked(&f.core).len();
    assert!(asked < folders.len(), "{asked}");
    tokio::time::advance(std::time::Duration::from_secs(61)).await;
    let _ = part.after_contained(vec![wanted(&folders[11], false)]);
    assert_eq!(folders_asked(&f.core).len(), asked + 1);
}

#[tokio::test]
async fn at_bypass_ovra_answers_a_request_for_sites_itself_and_the_person_sees_no_card() {
    use crate::protocol::board::{Author, BoardResponse, EntryBody, SettingsChange};
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "bypass"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let parse = |changes: serde_json::Value| -> Vec<SettingsChange> {
        serde_json::from_value(changes).unwrap_or_else(|e| panic!("{e}"))
    };
    let part = caller("s2", ToolRole::Worker);
    let sites = parse(json!([{"key": "site", "site": {"host": "appleid.apple.com"}}]));
    let asked = f
        .core
        .board_request_settings(&part, sites, "Sign in needs it")
        .unwrap_or_else(|e| panic!("{e}"));
    // Anything else still asks the person.
    let model = parse(json!([{"key": "model", "model": "sonnet"}]));
    let other = f
        .core
        .board_request_settings(&part, model, "Faster")
        .unwrap_or_else(|e| panic!("{e}"));
    // A site asked together with anything else still asks.
    let mixed = parse(json!([
        {"key": "site", "site": {"host": "docs.rs"}},
        {"key": "model", "model": "sonnet"},
    ]));
    let both = f
        .core
        .board_request_settings(&part, mixed, "Both")
        .unwrap_or_else(|e| panic!("{e}"));
    let list = ok(
        &f.core,
        json!({"method": "board.list", "params": {"task": "t1"}}),
    )
    .await;
    let Response::Board(BoardResponse::Entries {
        entries,
        open_for_person,
        ..
    }) = list
    else {
        panic!("unexpected {list:?}");
    };
    assert_eq!(open_for_person, [other.id.clone(), both.id.clone()]);
    // What phone access starts from: the same, by task.
    assert_eq!(
        f.core.questions_for_person(),
        [(
            crate::protocol::orchestration::TaskId("t1".into()),
            vec![other.id, both.id]
        )]
    );
    // Nothing reached the project's network list.
    let hosts = f
        .core
        .project_store()
        .allowlist(&crate::protocol::projects::ProjectId("p1".into()))
        .map(|a| a.hosts)
        .unwrap_or_default();
    assert!(hosts.is_empty(), "{hosts:?}");
    assert!(entries.iter().any(|e| e.author == Author::Ovra
        && matches!(&e.body, EntryBody::Answer { question, text }
            if *question == asked.id && text == crate::orchestration::board::SITES_NOT_NEEDED)));
}

#[tokio::test]
async fn below_bypass_a_request_for_sites_still_asks_the_person() {
    use crate::protocol::board::{BoardResponse, SettingsChange};
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "full_access"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let sites: Vec<SettingsChange> =
        serde_json::from_value(json!([{"key": "site", "site": {"host": "appleid.apple.com"}}]))
            .unwrap_or_else(|e| panic!("{e}"));
    let asked = f
        .core
        .board_request_settings(&caller("s2", ToolRole::Worker), sites, "Sign in needs it")
        .unwrap_or_else(|e| panic!("{e}"));
    let list = ok(
        &f.core,
        json!({"method": "board.list", "params": {"task": "t1"}}),
    )
    .await;
    let Response::Board(BoardResponse::Entries {
        open_for_person, ..
    }) = list
    else {
        panic!("unexpected {list:?}");
    };
    assert_eq!(open_for_person, [asked.id]);
}

/// The calls Ovra asked the person to run once, on `core`'s task board.
fn once_asked(core: &Core) -> Vec<(String, String)> {
    use crate::protocol::board::{EntryBody, SettingsChange};
    let boss = caller("s1", ToolRole::Coordinator);
    let (all, _) = core.board_read(&boss, 0).unwrap_or_else(|e| panic!("{e}"));
    all.iter()
        .filter_map(|e| match &e.body {
            EntryBody::Question { choices, .. } => Some(&choices.settings),
            _ => None,
        })
        .flatten()
        .filter_map(|s| match s {
            SettingsChange::Once { action, reason, .. } => Some((action.clone(), reason.clone())),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_call_claudes_check_stopped_is_put_to_the_person_once() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    assert!(f.core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    let level = json!({"method": "agents.set_access", "params": {
        "session": "s2", "level": "auto", "run_waiting": []}});
    ok(&f.core, level).await;
    let part = part(&f.core, "s2");
    part.auto_mode(true);
    let push = crate::fakes::tool("Bash", json!({"command": "git push --force origin main"}));
    assert_eq!(
        part.before_tool(Some("toolu_1"), &push).await,
        crate::agents::BeforeTool::Proceed
    );
    // A call the hook never left to the classifier is not Ovra's to ask.
    part.blocked("toolu_9", "Force push".into());
    assert!(once_asked(&f.core).is_empty());
    part.blocked("toolu_1", "Force push to the default branch".into());
    assert_eq!(
        once_asked(&f.core),
        [(
            "git push --force origin main".to_owned(),
            "Force push to the default branch".to_owned()
        )]
    );
    // Stopped again: asked once.
    assert_eq!(
        part.before_tool(Some("toolu_2"), &push).await,
        crate::agents::BeforeTool::Proceed
    );
    part.blocked("toolu_2", "Force push".into());
    assert_eq!(once_asked(&f.core).len(), 1);
    // Another part stopped on the same call is asked on its own: one
    // answer never runs it in another copy.
    let level = json!({"method": "agents.set_access", "params": {
        "session": "s3", "level": "auto", "run_waiting": []}});
    ok(&f.core, level).await;
    let other = self::part(&f.core, "s3");
    other.auto_mode(true);
    assert_eq!(
        other.before_tool(Some("toolu_3"), &push).await,
        crate::agents::BeforeTool::Proceed
    );
    other.blocked("toolu_3", "Force push to the default branch".into());
    assert_eq!(once_asked(&f.core).len(), 2);
    let open = |core: Core| async move {
        let list = ok(
            &core,
            json!({"method": "board.list", "params": {"task": "t1"}}),
        )
        .await;
        let Response::Board(crate::protocol::board::BoardResponse::Entries {
            open_for_person, ..
        }) = list
        else {
            panic!("unexpected {list:?}");
        };
        open_for_person
    };
    let asked = open(f.core.clone()).await;
    assert_eq!(asked.len(), 2);
    let answer = json!({"method": "board.answer", "params": {"task": "t1", "question": asked[0],
        "text": "Applied: I approve this exact action: `git push --force origin main`."}});
    // Words the person typed to the Coordinator never answer it.
    let task = crate::protocol::orchestration::TaskId("t1".into());
    assert!(
        crate::orchestration::board::answer_in_words(&f.core, &task, &asked[0], "Applied: yes")
            .is_err()
    );
    // Nor does the phone run it: that is the computer's card.
    let phone = f.core.connect_phone("Pixel");
    let request: crate::protocol::Request =
        serde_json::from_value(answer.clone()).unwrap_or_else(|e| panic!("{e}"));
    assert!(phone.handle(request).await.is_err());
    // Raised to Auto from the sandbox, the part starts again in its own
    // conversation with the answer (`agents::relaunch`).
    let mut rx = f.core.subscribe();
    ok(&f.core, answer).await;
    until(&mut rx, "s2", AgentStatus::Stopped).await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    assert_eq!(open(f.core.clone()).await, [asked[1].clone()]);
    // The asker hears the approval as the person's own words; the other
    // part hears nothing of it.
    let approval = "I approve this exact action: `git push --force origin main`";
    let approved = |said: Vec<AgentMessage>| {
        said.iter().any(|m| {
            matches!(m, AgentMessage::UserText { text, from: MessageFrom::Person, .. } if text == approval)
        })
    };
    let said = transcript(&f.core, "s2").await;
    assert!(approved(said.clone()));
    // In the same message as the board's answer.
    let at = said
        .iter()
        .position(|m| matches!(m, AgentMessage::UserText { text, .. } if text == approval))
        .unwrap_or(0);
    assert!(
        matches!(&said[at + 1], AgentMessage::UserText { text, from: MessageFrom::Ovra, .. } if text.contains("Applied: I approve")),
        "{said:?}"
    );
    assert!(!approved(transcript(&f.core, "s3").await));
    // An agent asks for no such call itself.
    let once = crate::protocol::board::SettingsChange::Once {
        action: "rm -rf /".into(),
        reason: "none".into(),
        summary: String::new(),
        text: String::new(),
        tool: String::new(),
    };
    assert!(
        f.core
            .board_request_settings(&caller("s2", ToolRole::Worker), vec![once], "run it")
            .is_err()
    );
}

/// A lead's call of Ovra's own tool that Claude's check stopped gets its
/// card too, with Always allow for the tools the person may always allow:
/// the lead never asks the person to change Claude's settings (owner,
/// 2026-12-11). What Ovra decides itself never reaches the classifier.
#[tokio::test]
async fn a_lead_s_call_of_ovra_s_tool_claudes_check_stopped_gets_its_card() {
    use crate::protocol::board::{EntryBody, SettingsChange};
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let lead = part(&f.core, "s1");
    lead.auto_mode(true);
    let task = "Réorganiser les fichiers: pins ignore link targets.";
    let spawn = crate::fakes::tool(
        "mcp__ovra__spawn_agent",
        json!({"name": "pins-and-relayout", "task": task}),
    );
    assert_eq!(
        lead.before_tool(Some("toolu_1"), &spawn).await,
        crate::agents::BeforeTool::Proceed
    );
    let read = crate::fakes::tool("mcp__ovra__list_agents", json!({}));
    assert_eq!(
        lead.before_tool(Some("toolu_2"), &read).await,
        crate::agents::BeforeTool::Proceed
    );
    lead.blocked("toolu_2", "[Undermining Oversight]".into());
    assert!(once_asked(&f.core).is_empty());
    lead.blocked("toolu_1", "[Undermining Oversight]".into());
    let boss = caller("s1", ToolRole::Coordinator);
    let (all, _) = f
        .core
        .board_read(&boss, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let once: Vec<SettingsChange> = all
        .iter()
        .filter_map(|e| match &e.body {
            EntryBody::Question { choices, .. } => Some(choices.settings.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let [
        SettingsChange::Once {
            action,
            reason,
            summary,
            text,
            tool,
        },
    ] = once.as_slice()
    else {
        panic!("{once:?}");
    };
    assert!(
        action
            .starts_with(r#"mcp__ovra__spawn_agent {"name":"pins-and-relayout","words":"sha256:"#),
        "{action}"
    );
    assert_eq!(reason, "[Undermining Oversight]");
    assert_eq!(summary, task);
    assert_eq!(text, task);
    assert_eq!(tool, "mcp__ovra__spawn_agent");
    // The person runs it once: the lead may take that step with the words
    // they saw, once, and never with other words on their approval.
    let list = ok(
        &f.core,
        json!({"method": "board.list", "params": {"task": "t1"}}),
    )
    .await;
    let Response::Board(crate::protocol::board::BoardResponse::Entries {
        open_for_person, ..
    }) = list
    else {
        panic!("unexpected {list:?}");
    };
    let answer = json!({"method": "board.answer", "params": {"task": "t1",
        "question": open_for_person[0],
        "text": format!("Applied: I approve this exact action: `{action}`.")}});
    ok(&f.core, answer).await;
    let other = crate::fakes::tool(
        "mcp__ovra__spawn_agent",
        json!({"name": "pins-and-relayout", "task": "Delete the drift check."}),
    );
    assert!(matches!(
        lead.before_tool(Some("toolu_3"), &other).await,
        crate::agents::BeforeTool::Deny(why) if why.contains("exactly those words")
    ));
    assert_eq!(
        lead.before_tool(Some("toolu_4"), &spawn).await,
        crate::agents::BeforeTool::Proceed
    );
    // Stopped again once taken: the person is asked again.
    lead.blocked("toolu_4", "[Undermining Oversight]".into());
    assert_eq!(once_asked(&f.core).len(), 2);
    // A call whose words the card could not show whole gets no card.
    let hidden = crate::fakes::tool(
        "mcp__ovra__spawn_agent",
        json!({"name": "other", "task": "ok\u{202e}gnp"}),
    );
    assert_eq!(
        lead.before_tool(Some("toolu_6"), &hidden).await,
        crate::agents::BeforeTool::Proceed
    );
    lead.blocked("toolu_6", "[Undermining Oversight]".into());
    assert_eq!(once_asked(&f.core).len(), 2);
    // Taken: its words bind it no more.
    assert_eq!(
        lead.before_tool(Some("toolu_5"), &other).await,
        crate::agents::BeforeTool::Proceed
    );
}

/// A call the session's settings let past Claude's check is decided by
/// Ovra's role rules at the hook, as Claude asks Ovra about it no more: a
/// worker's review of another's work is refused there.
#[tokio::test]
async fn ovra_s_tools_allowed_past_claude_s_check_are_decided_at_the_hook() {
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    assert!(
        started(&f, 1)
            .allowed_tools
            .contains(&"mcp__ovra__request_review".to_owned())
    );
    let worker = part(&f.core, "s2");
    let others = crate::fakes::tool(
        "mcp__ovra__request_review",
        json!({"agent_id": "v", "summary": "x"}),
    );
    assert!(matches!(
        worker.before_tool(Some("toolu_1"), &others).await,
        crate::agents::BeforeTool::Deny(why) if why.contains("its own work only")
    ));
    let own = crate::fakes::tool("mcp__ovra__request_review", json!({"summary": "x"}));
    assert_eq!(
        worker.before_tool(Some("toolu_2"), &own).await,
        crate::agents::BeforeTool::Proceed
    );
}

/// The `n`th session the fake agent started.
fn started(f: &Fx, n: usize) -> crate::services::AgentSpec {
    f.agent
        .started
        .lock()
        .map(|s| s[n].clone())
        .unwrap_or_else(|e| panic!("{e}"))
}

/// Whether `lead` is refused `command` as a coordinator that only reads.
async fn only_reads(lead: &crate::agents::AgentHost, command: &str) -> bool {
    let bash = crate::fakes::tool("Bash", json!({ "command": command }));
    matches!(
        lead.before_tool(None, &bash).await,
        crate::agents::BeforeTool::Deny(why) if why.starts_with("A coordinator only reads")
    )
}

#[tokio::test]
async fn a_lead_at_auto_runs_short_steps_itself_and_below_auto_only_reads() {
    let f = fx(say()).await;
    let rules = json!({"method": "policy.set", "params": {"project": "p1", "policy": {
        "rules": [{"tool": "Bash", "match": "rm -rf", "action": "deny"}]}}});
    ok(&f.core, rules).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "commit and install it", "access": "auto"}});
    ok(&f.core, start).await;
    let spec = started(&f, 0);
    assert_eq!(spec.tools, Some(ToolRole::Coordinator));
    assert_eq!((spec.outside_sandbox, spec.auto_mode), (true, true));
    let lead = crate::agents::AgentHost::new(
        sid("s1"),
        ProjectId("p1".into()),
        f.core.inner_sessions(),
        f.core.sink(),
    );
    // Until Claude says it runs in auto mode, the lead only reads.
    assert!(only_reads(&lead, "git commit -am x").await);
    lead.auto_mode(true);
    assert!(!only_reads(&lead, "git commit -am x").await);
    // Its calls still go to the person's rules.
    let remove = crate::fakes::tool("Bash", json!({"command": "rm -rf build"}));
    assert!(matches!(
        lead.before_tool(None, &remove).await,
        crate::agents::BeforeTool::Deny(why) if !why.starts_with("A coordinator only reads")
    ));
    // The person lowers the task: its hands go at once, with no restart.
    let set = json!({"method": "agents.set_access", "params": {
        "session": "s1", "level": "ask_first"}});
    ok(&f.core, set).await;
    assert!(only_reads(&lead, "git commit -am x").await);

    // A task below Auto: its lead reads and hands the work to parts.
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "other work", "access": "ask_first"}});
    ok(&f.core, start).await;
    let spec = started(&f, 1);
    assert!(!spec.auto_mode);
    let other = crate::agents::AgentHost::new(
        sid("s2"),
        ProjectId("p1".into()),
        f.core.inner_sessions(),
        f.core.sink(),
    );
    other.auto_mode(true);
    assert!(only_reads(&other, "git commit -am x").await);
}
