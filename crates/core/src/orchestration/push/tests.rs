use crate::fakes::wait;
use serde_json::json;
use tokio::sync::broadcast;

use super::super::publish::tests::{Fx, call, dir, files_of, fx_in, lock, ok, opened};
use crate::fakes::Step;
use crate::protocol::agents::{SandboxNetwork, SandboxReport, SessionId};
use crate::protocol::audit::AuditEvent;
use crate::protocol::orchestration::PushPlan;
use crate::protocol::permissions::{PermissionRequest, PermissionsEvent};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, Event, ProtocolError};
use crate::services::{AuditLog, ToolCaller, ToolRole};
use crate::{PushArgs, Pushed};

fn caller(role: ToolRole) -> ToolCaller {
    let session = if role == ToolRole::Worker { "s2" } else { "s1" };
    ToolCaller {
        session: SessionId(session.into()),
        project: ProjectId("p1".into()),
        role,
    }
}

fn args(branch: Option<&str>) -> PushArgs {
    PushArgs {
        message: "Add b\n\nThe second file.".into(),
        branch: branch.map(str::to_owned),
        remote: None,
        base: None,
    }
}

/// A worker `w` (session `s2`) that added `b.rs`, sandboxed without a
/// network, so `auto` rules count.
async fn fx() -> Fx {
    fx_on(SandboxNetwork::Blocked).await
}

async fn fx_on(network: SandboxNetwork) -> Fx {
    let sandbox = SandboxReport {
        name: "test".into(),
        network,
        gaps: Vec::new(),
    };
    fx_in(vec![vec![Step::Say("done")]], Some(sandbox)).await
}

fn allow_ovra_branches() -> serde_json::Value {
    json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "auto"}]}}})
}

fn allow_exactly(branch: &str) -> serde_json::Value {
    json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": format!("origin {branch}"), "action": "auto"}]}}})
}

/// The next push the person is asked about.
async fn asked(rx: &mut broadcast::Receiver<Event>) -> PermissionRequest {
    loop {
        match crate::Core::next_event(rx).await {
            Some(Event::Permissions(PermissionsEvent::Requested(request))) => return *request,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

/// Starts the worker's push, answers its card with `answer` (allow,
/// always or deny) and returns what the card showed and the push's result.
async fn answered(
    f: &Fx,
    branch: Option<&str>,
    answer: &str,
) -> (PermissionRequest, Result<Pushed, ProtocolError>) {
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let branch = branch.map(str::to_owned);
    let push = tokio::spawn(async move {
        let args = args(branch.as_deref());
        core.push_work(&caller(ToolRole::Worker), args).await
    });
    let request = asked(&mut rx).await;
    let params = match answer {
        "always" => json!({"id": request.id, "decision": "allow", "always": true}),
        "deny" => json!({"id": request.id, "decision": "deny", "message": "not yet"}),
        _ => json!({"id": request.id, "decision": "allow"}),
    };
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer", "params": params}),
    )
    .await;
    assert!(sent.is_ok(), "{sent:?}");
    let result = push.await.unwrap_or_else(|e| panic!("{e}"));
    (request, result)
}

fn plan(request: &PermissionRequest) -> PushPlan {
    serde_json::from_value(request.input.clone()).unwrap_or_else(|e| panic!("{e}"))
}

#[tokio::test]
async fn a_worker_pushes_one_commit_of_its_changes_once_the_person_allows() {
    let f = fx().await;
    let main = lock(&f.forge.branches)
        .get(&("origin".to_owned(), "main".to_owned()))
        .cloned()
        .unwrap_or_default();
    let (request, pushed) = answered(&f, None, "allow").await;
    assert_eq!(request.tool, "Push");
    assert_eq!(request.title.as_deref(), Some("Push to origin/ovra/t1/w"));
    let shown = plan(&request);
    assert_eq!(
        (
            shown.remote.as_str(),
            shown.host.as_deref(),
            shown.branch.as_str()
        ),
        ("origin", Some("github.com"), "ovra/t1/w")
    );
    assert!(shown.new_branch && !shown.protected_branch);
    assert_eq!(
        (shown.base.as_deref(), shown.onto.as_str()),
        (Some("main"), main.as_str())
    );
    let files: Vec<_> = shown.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(files, ["b.rs"]);
    assert_eq!(shown.message, "Add b\n\nThe second file.");
    assert_eq!(
        request.always.as_ref().map(crate::policy::text).as_deref(),
        Some("Push(origin ovra/*)")
    );

    let pushed = pushed.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(pushed.commit, shown.commit);
    assert_eq!(pushed.base.as_deref(), Some("main"));
    assert_eq!(
        *lock(&f.forge.pushed),
        [(
            "origin".to_owned(),
            shown.commit.clone(),
            "ovra/t1/w".to_owned()
        )]
    );
    // What went out is the main checkout plus the worker's file.
    let mut files = files_of(&f.wt, &shown.commit).await;
    files.sort();
    let files: Vec<_> = files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(files, ["a.rs", "b.rs"]);
    let range = crate::protocol::audit::AuditRange::default();
    let events = f.audit.list(&ProjectId("p1".into()), range, 100);
    let events = events.unwrap_or_default();
    assert!(events.iter().any(|e| matches!(
        &e.event,
        AuditEvent::BranchPushed { branch, .. } if branch == "ovra/t1/w"
    )));
    assert!(events.iter().any(|e| matches!(
        &e.event,
        AuditEvent::ToolDecided { tool, allowed: true, .. } if tool == "Push"
    )));
}

#[tokio::test]
async fn always_allow_adds_a_rule_and_the_next_push_builds_on_the_last() {
    let f = fx().await;
    let (_, first) = answered(&f, None, "always").await;
    let first = first.unwrap_or_else(|e| panic!("{e}"));
    let policy = f.core.project_store().policy(&ProjectId("p1".into()));
    let rules: Vec<_> = policy
        .unwrap_or_default()
        .rules
        .iter()
        .map(crate::policy::text)
        .collect();
    assert_eq!(rules, ["Push(origin ovra/*)"]);

    f.wt.put(dir(), "c.rs", "three\n");
    let again = f
        .core
        .push_work(&caller(ToolRole::Worker), args(None))
        .await;
    let again = again.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.base, None);
    let pushed = lock(&f.forge.pushed).clone();
    assert_eq!(pushed.len(), 2);
    let mut files = files_of(&f.wt, &again.commit).await;
    files.sort();
    let files: Vec<_> = files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(files, ["a.rs", "b.rs", "c.rs"]);
    assert_ne!(again.commit, first.commit);

    // Nothing new: refused, nothing pushed.
    let same = f
        .core
        .push_work(&caller(ToolRole::Worker), args(None))
        .await;
    assert_eq!(same.err().map(|e| e.code), Some(ErrorCode::Conflict));
    assert_eq!(lock(&f.forge.pushed).len(), 2);
}

#[tokio::test]
async fn a_shared_branch_asks_until_its_own_switch_is_on() {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    let wide = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "action": "auto"}]}}});
    ok(&f.core, wide).await;
    let (request, pushed) = answered(&f, Some("main"), "always").await;
    let shown = plan(&request);
    assert!(shown.protected_branch && !shown.new_branch);
    // The switch names main alone, without a sandbox too.
    assert_eq!(
        request.always.as_ref().map(crate::policy::text).as_deref(),
        Some("Push(origin main)")
    );
    assert!(!request.always_needs_saved_answers);
    assert!(pushed.is_ok(), "{pushed:?}");
    // A fast-forward of main.
    assert_eq!(lock(&f.forge.pushed)[0].2, "main");
    f.wt.put(dir(), "c.rs", "three\n");
    let again = f
        .core
        .push_work(&caller(ToolRole::Worker), args(Some("main")))
        .await;
    assert!(again.is_ok(), "{again:?}");
    assert_eq!(lock(&f.forge.pushed).len(), 2);
}

#[tokio::test]
async fn a_denied_push_sends_nothing_and_says_why() {
    let f = fx().await;
    let (_, pushed) = answered(&f, None, "deny").await;
    let refused = pushed.err().unwrap_or_else(|| panic!("pushed"));
    assert_eq!(refused.code, ErrorCode::Forbidden);
    assert!(refused.message.contains("not yet"), "{}", refused.message);
    assert!(lock(&f.forge.pushed).is_empty());

    let deny = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "deny"}]}}});
    ok(&f.core, deny).await;
    let pushed = f
        .core
        .push_work(&caller(ToolRole::Worker), args(None))
        .await;
    assert_eq!(pushed.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(lock(&f.forge.pushed).is_empty());
}

#[tokio::test]
async fn protected_files_coordinators_and_bad_names_are_refused_before_asking() {
    let f = fx().await;
    let worker = caller(ToolRole::Worker);
    let boss = caller(ToolRole::Coordinator);
    let coordinator = f.core.push_work(&boss, args(None)).await;
    assert_eq!(
        coordinator.err().map(|e| e.code),
        Some(ErrorCode::Forbidden)
    );
    for branch in ["--force", "a..b", "x:refs/heads/main"] {
        let bad = f.core.push_work(&worker, args(Some(branch))).await;
        assert_eq!(
            bad.err().map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{branch}"
        );
    }
    let url = PushArgs {
        remote: Some("https://x:ghp_SECRET@github.com/o/r".into()),
        ..args(None)
    };
    let bad = f.core.push_work(&worker, url).await.err();
    assert!(bad.is_some_and(|e| !e.message.contains("SECRET")));
    // A title too long is cut (`a_long_title_is_cut_at_a_word_…`), not refused.
    let empty = PushArgs {
        message: String::new(),
        ..args(None)
    };
    let bad = f.core.push_work(&worker, empty).await;
    assert_eq!(bad.err().map(|e| e.code), Some(ErrorCode::BadRequest));

    f.wt.put(dir(), ".github/workflows/ci.yml", "on: push\n");
    let pushed = f.core.push_work(&worker, args(None)).await;
    let refused = pushed.err().unwrap_or_else(|| panic!("pushed"));
    assert_eq!(refused.code, ErrorCode::Forbidden);
    assert!(refused.message.contains(".github/workflows/ci.yml"));
    assert!(lock(&f.forge.pushed).is_empty());
}

#[tokio::test]
async fn a_rule_pushes_only_to_the_workers_own_branch_with_or_without_a_sandbox() {
    let f = fx().await;
    ok(&f.core, allow_ovra_branches()).await;
    // Another branch under ovra/ asks, and offers no rule.
    let (request, pushed) = answered(&f, Some("ovra/t1/other"), "allow").await;
    assert!(!plan(&request).own_branch);
    assert_eq!(request.always, None);
    assert!(pushed.is_ok(), "{pushed:?}");

    for open in [
        fx_on(SandboxNetwork::Open).await,
        fx_in(vec![vec![Step::Say("done")]], None).await,
    ] {
        ok(&open.core, allow_ovra_branches()).await;
        let pushed = open
            .core
            .push_work(&caller(ToolRole::Worker), args(None))
            .await;
        assert!(pushed.is_ok(), "{pushed:?}");
        assert_eq!(lock(&open.forge.pushed).len(), 1);
    }
}

#[tokio::test]
async fn from_auto_up_the_task_s_own_branch_goes_out_unasked() {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    // Below Auto, the card as before, with its Always allow.
    let (request, _) = answered(&f, None, "deny").await;
    assert_eq!(
        request.always.as_ref().map(crate::policy::text).as_deref(),
        Some("Push(origin ovra/*)")
    );
    for level in ["auto", "full_access"] {
        let set = json!({"method": "agents.set_access",
            "params": {"session": "s2", "level": level}});
        ok(&f.core, set).await;
        f.wt.put(dir(), "c.rs", &format!("{level}\n"));
        let pushed = f
            .core
            .push_work(&caller(ToolRole::Worker), args(None))
            .await;
        assert!(pushed.is_ok(), "{level}: {pushed:?}");
    }
    assert_eq!(lock(&f.forge.pushed).len(), 2);
    let range = crate::protocol::audit::AuditRange::default();
    let events = f.audit.list(&ProjectId("p1".into()), range, 100);
    assert!(events.unwrap_or_default().iter().any(|e| matches!(
        &e.event,
        AuditEvent::ToolDecided { tool, allowed: true, by: crate::protocol::audit::DecidedBy::Policy { rule }, .. }
            if tool == "Push" && rule == super::OWN_BRANCH_RULE
    )));
    // At Auto main, another branch of the repository, goes out unasked
    // too, as Claude Code's auto mode pushes them.
    let up = json!({"method": "agents.set_access",
        "params": {"session": "s2", "level": "auto"}});
    ok(&f.core, up).await;
    // A branch named as a deploy target still asks.
    let (request, deploy) = answered(&f, Some("production"), "deny").await;
    assert!(plan(&request).protected_branch);
    assert!(deploy.is_err());
    // And a project's ask rule wins over the level.
    let ask = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "ask"}]}}});
    ok(&f.core, ask).await;
    let up = json!({"method": "agents.set_access",
        "params": {"session": "s2", "level": "auto"}});
    ok(&f.core, up).await;
    f.wt.put(dir(), "d.rs", "four\n");
    let (request, _) = answered(&f, None, "deny").await;
    assert_eq!(request.title.as_deref(), Some("Push to origin/ovra/t1/w"));
    // main, which no rule names, asks of an agent without Claude's auto
    // mode and goes out at Auto in it.
    f.wt.put(dir(), "c.rs", "m\n");
    let (request, _) = answered(&f, Some("main"), "deny").await;
    assert_eq!(request.title.as_deref(), Some("Push to origin/main"));
    let part = crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s2".into()),
        ProjectId("p1".into()),
        f.core.inner_sessions(),
        f.core.sink(),
    );
    part.auto_mode(true);
    let worker = caller(ToolRole::Worker);
    let pushed = f.core.push_work(&worker, args(Some("main"))).await;
    assert!(pushed.is_ok(), "{pushed:?}");
    let range = crate::protocol::audit::AuditRange::default();
    let events = f.audit.list(&ProjectId("p1".into()), range, 100);
    assert!(events.unwrap_or_default().iter().any(|e| matches!(
        &e.event,
        AuditEvent::ToolDecided { tool, allowed: true, by: crate::protocol::audit::DecidedBy::Policy { rule }, .. }
            if tool == "Push" && rule == super::AUTO_BRANCH_RULE
    )));
}

#[tokio::test]
async fn another_workers_branch_is_not_the_workers_to_take() {
    let f = fx().await;
    let boss = caller(ToolRole::Coordinator);
    let other = f.core.spawn_agent(&boss, "v", "add v", false).await;
    let other = other.unwrap_or_else(|e| panic!("{e}"));
    let worker = caller(ToolRole::Worker);
    let taken = f.core.push_work(&worker, args(Some(&other.branch))).await;
    let taken = taken.err().unwrap_or_else(|| panic!("pushed"));
    assert_eq!(taken.code, ErrorCode::Forbidden);
    assert!(taken.message.contains("worker v"), "{}", taken.message);
    assert!(lock(&f.forge.pushed).is_empty());
}

#[tokio::test]
async fn a_push_to_the_items_pull_request_moves_its_lease_but_not_what_was_reviewed() {
    let f = fx().await;
    let (id, pr) = opened(&f).await;
    let reviewed = |core: &crate::Core| {
        let state = core.orchestration_state().lock();
        let entry = state.reviews.iter().find(|r| r.id.0 == id);
        entry.map(|e| {
            (
                e.published_from.clone(),
                e.pull_request.clone().map(|p| p.pushed),
            )
        })
    };
    let (before, _) = reviewed(&f.core).unwrap_or_default();
    f.wt.put(dir(), "c.rs", "three\n");
    ok(&f.core, allow_exactly(&pr.branch)).await;
    let pushed = f
        .core
        .push_work(&caller(ToolRole::Worker), args(Some(&pr.branch)))
        .await;
    let pushed = pushed.unwrap_or_else(|e| panic!("{e}"));
    let (after, lease) = reviewed(&f.core).unwrap_or_default();
    assert_eq!(after, before);
    assert_eq!(lease, Some(pushed.commit));
}

#[tokio::test]
async fn a_pull_request_branch_someone_else_pushed_to_takes_no_push_on_top() {
    let f = fx().await;
    let (_, pr) = opened(&f).await;
    let theirs = ("origin".to_owned(), pr.branch.clone());
    lock(&f.forge.branches).insert(theirs, "theirs".into());
    f.wt.put(dir(), "c.rs", "three\n");
    ok(&f.core, allow_exactly(&pr.branch)).await;
    let before = lock(&f.forge.pushed).len();
    let refused = f
        .core
        .push_work(&caller(ToolRole::Worker), args(Some(&pr.branch)))
        .await
        .err()
        .unwrap_or_else(|| panic!("pushed on top of someone else's commit"));
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert!(
        refused.message.contains("someone pushed"),
        "{}",
        refused.message
    );
    assert_eq!(lock(&f.forge.pushed).len(), before);
}

#[tokio::test]
async fn a_branch_that_moved_while_the_person_looked_is_not_overwritten() {
    let f = fx().await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let push = tokio::spawn(async move {
        core.push_work(&caller(ToolRole::Worker), args(Some("main")))
            .await
    });
    let request = asked(&mut rx).await;
    lock(&f.forge.branches).insert(("origin".into(), "main".into()), "someone-else".into());
    let params = json!({"id": request.id, "decision": "allow"});
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer", "params": params}),
    )
    .await;
    assert!(sent.is_ok());
    let refused = push.await.unwrap_or_else(|e| panic!("{e}")).err();
    let refused = refused.unwrap_or_else(|| panic!("pushed"));
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert!(
        refused.message.contains("Call push again"),
        "{}",
        refused.message
    );
}

#[tokio::test]
async fn review_trailers_hidden_text_and_remotes_without_a_host_are_refused() {
    let f = fx().await;
    let worker = caller(ToolRole::Worker);
    for message in [
        "Add b\n\nReviewed-by: someone <a@b>",
        "Add b\n\nSigned-off-by: someone <a@b>",
        "Add b\n\nReviewed-by : someone <a@b>",
        "Add b\n\nreviewed-BY\t: someone <a@b>",
        "Add b\n\nOvra-Task: s9",
        "Add \u{202e}b",
        "Add \u{2028}b",
        "Add \u{feff}b",
        "Add \u{1b}[31mb",
    ] {
        let bad = PushArgs {
            message: message.to_owned(),
            ..args(None)
        };
        let bad = f.core.push_work(&worker, bad).await;
        assert_eq!(
            bad.err().map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{message:?}"
        );
    }
    lock(&f.forge.gh).host = None;
    let local = f.core.push_work(&worker, args(None)).await;
    assert_eq!(local.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(lock(&f.forge.pushed).is_empty());
}

#[tokio::test]
async fn a_file_changed_again_after_a_push_goes_out_in_the_next_push_and_update() {
    let f = fx().await;
    let (_, pr) = opened(&f).await;
    ok(&f.core, allow_exactly(&pr.branch)).await;
    let worker = caller(ToolRole::Worker);
    for text in ["two v2\n", "two v3\n"] {
        f.wt.put(dir(), "b.rs", text);
        let pushed = f.core.push_work(&worker, args(Some(&pr.branch))).await;
        let pushed = pushed.unwrap_or_else(|e| panic!("{e}"));
        let files = files_of(&f.wt, &pushed.commit).await;
        assert!(
            files.contains(&("b.rs".to_owned(), text.to_owned())),
            "{files:?}"
        );
    }
    let id = {
        let state = f.core.orchestration_state().lock();
        state
            .reviews
            .iter()
            .find(|r| r.session.0 == "s2")
            .map(|r| r.id.0.clone())
    };
    let id = id.unwrap_or_default();
    f.wt.put(dir(), "b.rs", "two v4\n");
    let item = super::super::publish::tests::item(&f.core).await;
    let update =
        json!({"method": "pr.update", "params": {"id": id, "fingerprint": item.fingerprint}});
    let updated = call(&f.core, update).await;
    let Ok(crate::protocol::Response::Pr(crate::protocol::pr::PrResponse::PullRequest(pr))) =
        updated
    else {
        panic!("not updated: {updated:?}");
    };
    let files = files_of(&f.wt, &pr.pushed).await;
    assert!(
        files.contains(&("b.rs".to_owned(), "two v4\n".to_owned())),
        "{files:?}"
    );
}

#[tokio::test]
async fn a_wide_rule_does_not_push_into_the_items_pull_request() {
    let f = fx().await;
    let (_, pr) = opened(&f).await;
    ok(&f.core, allow_ovra_branches()).await;
    f.wt.put(dir(), "c.rs", "three\n");
    let before = lock(&f.forge.pushed).len();
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let branch = pr.branch.clone();
    let push = tokio::spawn(async move {
        core.push_work(&caller(ToolRole::Worker), args(Some(&branch)))
            .await
    });
    let request = asked(&mut rx).await;
    assert_eq!(request.input["protected_branch"], json!(true));
    push.abort();
    assert_eq!(lock(&f.forge.pushed).len(), before);
}

#[tokio::test]
async fn work_decided_on_while_the_card_waited_is_not_pushed() {
    let f = fx().await;
    let before = lock(&f.forge.pushed).len();
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let push =
        tokio::spawn(async move { core.push_work(&caller(ToolRole::Worker), args(None)).await });
    let request = asked(&mut rx).await;
    for entry in f.core.orchestration_state().lock().reviews.iter_mut() {
        entry.state = crate::protocol::review::ReviewState::Rejected;
    }
    let params = json!({"id": request.id, "decision": "allow"});
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer", "params": params}),
    )
    .await;
    assert!(sent.is_ok());
    let refused = push.await.unwrap_or_else(|e| panic!("{e}")).err();
    assert_eq!(refused.map(|e| e.code), Some(ErrorCode::Conflict));
    assert_eq!(lock(&f.forge.pushed).len(), before);
}

#[tokio::test]
async fn at_bypass_a_push_goes_unasked_unless_a_deny_rule_names_it() {
    let f = fx().await;
    // A stricter project lowers the task: the person raises it after each change.
    let bypass = json!({"method": "agents.set_access",
        "params": {"session": "s2", "level": "bypass"}});
    let deny = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "deny"}]}}});
    ok(&f.core, deny).await;
    ok(&f.core, bypass.clone()).await;
    let pushed = f
        .core
        .push_work(&caller(ToolRole::Worker), args(None))
        .await;
    assert_eq!(pushed.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(lock(&f.forge.pushed).is_empty());

    let none = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": []}}});
    ok(&f.core, none).await;
    ok(&f.core, bypass).await;
    let pushed = f
        .core
        .push_work(&caller(ToolRole::Worker), args(None))
        .await;
    assert!(pushed.is_ok(), "{pushed:?}");
    assert_eq!(lock(&f.forge.pushed).len(), 1);
}

#[tokio::test]
async fn an_agreed_push_to_the_part_s_own_branch_asks_no_one() {
    let f = fx_on(SandboxNetwork::Proxy).await;
    let agree = json!({"method": "agents.agree", "params": {
        "session": "s2", "item": {"key": "push_branch"}}});
    ok(&f.core, agree).await;
    let pushed = f
        .core
        .push_work(&caller(ToolRole::Worker), args(None))
        .await;
    assert!(pushed.is_ok(), "{pushed:?}");
    assert_eq!(lock(&f.forge.pushed)[0].2, "ovra/t1/w");
    let range = crate::protocol::audit::AuditRange::default();
    let events = f.audit.list(&ProjectId("p1".into()), range, 100);
    assert!(events.unwrap_or_default().iter().any(|e| matches!(
        &e.event,
        AuditEvent::ToolDecided { tool, allowed: true, by: crate::protocol::audit::DecidedBy::Policy { rule }, .. }
            if tool == "Push" && rule == crate::policy::AGREED_RULE
    )));
    // A shared branch still asks.
    let (request, shared) = answered(&f, Some("main"), "deny").await;
    assert_eq!(request.tool, "Push");
    assert!(shared.is_err());
    // And a project's ask rule wins over the agreement.
    let ask = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "ask"}]}}});
    ok(&f.core, ask).await;
    f.wt.put(dir(), "c.rs", "three\n");
    let (request, _) = answered(&f, None, "deny").await;
    assert_eq!(request.title.as_deref(), Some("Push to origin/ovra/t1/w"));
}

#[tokio::test]
async fn an_agreed_push_from_an_open_network_asks_no_one_either() {
    let f = fx_on(SandboxNetwork::Open).await;
    let agree = json!({"method": "agents.agree", "params": {
        "session": "s2", "item": {"key": "push_branch"}}});
    ok(&f.core, agree).await;
    let pushed = f
        .core
        .push_work(&caller(ToolRole::Worker), args(None))
        .await;
    assert!(pushed.is_ok(), "{pushed:?}");
}

/// The worker's `commit` tool: the Keep commits with its message, then
/// Ovra pushes the folder's branch, asking for `main` on the push card.
#[tokio::test]
async fn a_kept_commit_the_person_asked_for_goes_out_on_the_folders_branch() {
    use crate::fakes::MemoryGit;
    use crate::protocol::git::RepoStatus;
    let git = std::sync::Arc::new(MemoryGit::default());
    let f = super::super::publish::tests::fx_git(
        vec![vec![Step::Say("done")]],
        None,
        Some(git.clone()),
    )
    .await;
    let worker = caller(ToolRole::Worker);
    let wants = crate::ReviewGit {
        commit: "Add b\n\nThe second file.".into(),
        push: true,
    };
    let item = f
        .core
        .request_review_with(&worker, None, "Done: b", Some(wants))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        (item.commit.as_deref(), item.push),
        (Some("Add b\n\nThe second file."), true)
    );
    let mut rx = f.core.subscribe();
    let keep = json!({"method": "review.approve", "params": {
        "id": item.id, "commit": null, "fingerprint": item.fingerprint}});
    ok(&f.core, keep).await;
    let committed = lock(&f.wt.committed).clone();
    assert_eq!(
        committed
            .iter()
            .map(|(_, _, m)| m.as_str())
            .collect::<Vec<_>>(),
        ["Add b\n\nThe second file.\n\nOvra-Task: s1"],
        "the agent's message, naming its task"
    );
    // The folder after the Keep's commit: main, upstream origin/main. The
    // push looks at it only once this test yields.
    let entry = super::super::review::find(&f.core, &item.id).unwrap_or_else(|e| panic!("{e}"));
    let head = entry.wants.as_ref().and_then(|w| w.committed.clone());
    let head = head.unwrap_or_else(|| panic!("the Keep made no commit"));
    let status = |head: &str| RepoStatus {
        branch: Some("main".into()),
        head: Some(head.into()),
        upstream: Some("origin/main".into()),
        ..RepoStatus::default()
    };
    *lock(&git.status) = Some(status(&head));
    let request = asked(&mut rx).await;
    assert_eq!(request.title.as_deref(), Some("Push to origin/main"));
    let shown = plan(&request);
    assert!(shown.protected_branch && !shown.own_branch);
    assert_eq!(shown.commit, head);
    let files: Vec<_> = shown.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(files, ["b.rs"]);
    let allow = json!({"method": "permissions.answer",
        "params": {"id": request.id, "decision": "allow"}});
    assert!(call(&f.core, allow).await.is_ok());
    // Waits on the push itself, not a count of yields: a loaded machine
    // runs the steps before it slower (the test's time limit bounds it).
    wait::until("the push", || !lock(&f.forge.pushed).is_empty()).await;
    assert_eq!(
        *lock(&f.forge.pushed),
        [("origin".to_owned(), head.clone(), "main".to_owned())]
    );
    // The person committed again since the Keep: nothing of theirs goes out.
    *lock(&git.status) = Some(status("theirs"));
    let moved = super::folder_push(&f.core, &entry)
        .await
        .map_err(|e| e.message);
    assert!(
        matches!(&moved, Err(m) if m.contains("moved on")),
        "{moved:?}"
    );
    // A Keep that committed nothing pushes nothing.
    *lock(&git.status) = Some(status(&head));
    let mut bare = entry.clone();
    bare.wants = bare.wants.map(|w| crate::orchestration::review::Wants {
        committed: None,
        ..w
    });
    let none = super::folder_push(&f.core, &bare)
        .await
        .map_err(|e| e.message);
    assert!(
        matches!(&none, Err(m) if m.contains("committed nothing")),
        "{none:?}"
    );
    // A branch without an upstream tracks where it went: nobody connects
    // the two by hand.
    *lock(&git.status) = Some(RepoStatus {
        upstream: None,
        publish_to: Some("origin".into()),
        ..status(&head)
    });
    let rule = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin main", "action": "auto"}]}}});
    ok(&f.core, rule).await;
    let said = super::folder_push(&f.core, &entry).await;
    assert!(
        matches!(&said, Ok(m) if m.ends_with("main now tracks origin/main.")),
        "{said:?}"
    );
    let now = lock(&git.status).clone().and_then(|s| s.upstream);
    assert_eq!(now.as_deref(), Some("origin/main"));
    ok(
        &f.core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": []}}}),
    )
    .await;
    // The branch moved while the card waited (the Keep was undone): the
    // allowed push sends nothing.
    let root = std::path::PathBuf::from(super::super::publish::tests::ROOT);
    f.wt.put(root.clone(), "c.rs", "three\n");
    let next = crate::services::Worktrees::snapshot(&*f.wt, root.clone()).await;
    let next = next.unwrap_or_default();
    f.wt.delete(root, "c.rs");
    *lock(&git.status) = Some(status(&next));
    let mut later = entry.clone();
    later.wants = later.wants.map(|w| crate::orchestration::review::Wants {
        committed: Some(next.clone()),
        ..w
    });
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let pushing = tokio::spawn(async move { super::folder_push(&core, &later).await });
    let request = asked(&mut rx).await;
    *lock(&git.status) = Some(status("undone"));
    let allow = json!({"method": "permissions.answer",
        "params": {"id": request.id, "decision": "allow"}});
    assert!(call(&f.core, allow).await.is_ok());
    let moved = pushing
        .await
        .unwrap_or_else(|e| panic!("{e}"))
        .map_err(|e| e.message);
    assert!(
        matches!(&moved, Err(m) if m.contains("while the card waited")),
        "{moved:?}"
    );
    // A name that could fake a row on the card is refused before it.
    let root = std::path::PathBuf::from(super::super::publish::tests::ROOT);
    f.wt.put(root.clone(), "x\u{202e}sr.b", "\n");
    let hidden = crate::services::Worktrees::snapshot(&*f.wt, root).await;
    let hidden = hidden.unwrap_or_default();
    *lock(&git.status) = Some(status(&hidden));
    let mut named = entry.clone();
    named.wants = named.wants.map(|w| crate::orchestration::review::Wants {
        committed: Some(hidden),
        ..w
    });
    let refused = super::folder_push(&f.core, &named)
        .await
        .map_err(|e| e.code);
    assert_eq!(refused, Err(ErrorCode::Forbidden));
    assert_eq!(lock(&f.forge.pushed).len(), 1);
}

#[tokio::test]
async fn at_auto_a_deny_rule_and_the_items_pull_request_still_hold() {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    let (_, pr) = opened(&f).await;
    let auto = json!({"method": "agents.set_access",
        "params": {"session": "s2", "level": "auto"}});
    ok(&f.core, auto.clone()).await;
    // The item's pull request: asks, and offers no rule.
    f.wt.put(dir(), "c.rs", "three\n");
    let before = lock(&f.forge.pushed).len();
    let (request, _) = answered(&f, Some(&pr.branch), "deny").await;
    assert_eq!(request.input["protected_branch"], json!(true));
    assert_eq!(request.always, None);
    assert_eq!(lock(&f.forge.pushed).len(), before);

    let deny = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "deny"}]}}});
    ok(&f.core, deny).await;
    ok(&f.core, auto).await;
    let pushed = f
        .core
        .push_work(&caller(ToolRole::Worker), args(None))
        .await;
    assert_eq!(pushed.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    assert_eq!(lock(&f.forge.pushed).len(), before);
}

#[tokio::test]
async fn on_a_remote_machine_the_task_s_own_branch_still_asks() {
    let f =
        super::super::publish::tests::fx_mode("remote", vec![vec![Step::Say("done")]], None, None)
            .await;
    let agree = json!({"method": "agents.agree", "params": {
        "session": "s2", "item": {"key": "push_branch"}}});
    ok(&f.core, agree).await;
    // Auto is given there since 2026-12-07 (ADR 0016 amendment); the
    // push's own guard still asks.
    let auto = json!({"method": "agents.set_access",
        "params": {"session": "s2", "level": "auto"}});
    ok(&f.core, auto).await;
    let (request, pushed) = answered(&f, None, "deny").await;
    assert_eq!(request.tool, "Push");
    assert!(pushed.is_err());
    assert!(lock(&f.forge.pushed).is_empty());
}

#[test]
fn a_long_title_is_cut_at_a_word_and_kept_whole_in_the_body() {
    let title = "Fix the totals row so the competitor amount no longer jumps when typing quickly";
    let message = super::commit_message(&format!("{title}\n\nThe body.")).unwrap_or_default();
    assert_eq!(
        message,
        format!(
            "Fix the totals row so the competitor amount no longer jumps when…\n\n{title}\n\nThe body."
        )
    );
    assert!(
        message
            .lines()
            .next()
            .is_some_and(|l| l.chars().count() <= 72)
    );
    let alone = super::commit_message(title).unwrap_or_default();
    assert!(alone.ends_with(&format!("\n\n{title}")), "{alone}");
    assert_eq!(
        super::commit_message("Add b").ok().as_deref(),
        Some("Add b")
    );
}

#[test]
fn the_task_trailer_joins_a_trailer_block_or_starts_one() {
    let task = SessionId("s1".into());
    let signed = |message: &str| super::with_task_trailer(message, &task);
    assert_eq!(signed("Add b"), "Add b\n\nOvra-Task: s1");
    assert_eq!(
        signed("Add b\n\nWhy: it was missing.\nMore words here\n"),
        "Add b\n\nWhy: it was missing.\nMore words here\n\nOvra-Task: s1"
    );
    assert_eq!(
        signed("Add b\n\nCo-Authored-By: A <a@b>"),
        "Add b\n\nCo-Authored-By: A <a@b>\nOvra-Task: s1"
    );
}
