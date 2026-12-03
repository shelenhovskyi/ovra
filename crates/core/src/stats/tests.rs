use std::collections::HashMap;
use std::sync::Arc;

use serde_json::json;

use super::{DAY_MS, look_back, week};
use crate::Core;
use crate::fakes::{MemoryAudit, MemoryGit, MemoryProjects};
use crate::protocol::agents::{SandboxNetwork, SandboxReport, SessionId, SessionMode};
use crate::protocol::audit::{AuditEntry, AuditEvent, AuditInput, DecidedBy, ReviewAction};
use crate::protocol::git::CommitFile;
use crate::protocol::policy::{PolicyAction, PolicyRule};
use crate::protocol::projects::ProjectId;
use crate::protocol::review::ReviewId;
use crate::protocol::stats::{NoteKind, StatsResponse};
use crate::protocol::{ErrorCode, Request, Response};
use crate::services::{AuditLog, CommitStat, GitActivity};

/// Noon (UTC) of day 20_000 since 1970-01-01.
const NOW: i64 = 20_000 * DAY_MS + DAY_MS / 2;

fn p1() -> ProjectId {
    ProjectId("p1".into())
}

fn entry(at_ms: i64, session: Option<&str>, event: AuditEvent) -> AuditEntry {
    AuditEntry {
        seq: 0,
        at_ms: u64::try_from(at_ms).unwrap_or_default(),
        project: p1(),
        session: session.map(|s| SessionId(s.into())),
        event,
    }
}

fn review(id: &str, action: ReviewAction) -> AuditEvent {
    AuditEvent::ReviewDecided {
        review: ReviewId(id.into()),
        action,
        files: vec!["src/a.rs".into(), "src/b.rs".into()],
        more_files: 0,
        note: None,
    }
}

fn shell(command: &str, allowed: bool, note: Option<&str>) -> AuditEvent {
    AuditEvent::ToolDecided {
        tool: "Bash".into(),
        input: AuditInput::Json {
            text: json!({"command": command, "description": "x"}).to_string(),
        },
        allowed,
        by: DecidedBy::Person,
        level: None,
        note: note.map(Into::into),
    }
}

fn commit(day: i64, files: &[(&str, u32, u32)]) -> CommitStat {
    CommitStat {
        time: (day * DAY_MS + 1000) / 1000,
        files: files
            .iter()
            .map(|(path, added, removed)| CommitFile {
                path: (*path).into(),
                added: Some(*added),
                removed: Some(*removed),
            })
            .collect(),
    }
}

#[test]
fn the_week_counts_commits_files_lines_and_each_reviews_last_decision() {
    let git = GitActivity {
        commits: vec![
            commit(20_000, &[("src/a.rs", 10, 2), ("src/b.rs", 1, 0)]),
            commit(19_999, &[("src/a.rs", 5, 5)]),
            commit(19_994, &[("src/c.rs", 3, 0)]),
            // Out of the week, in the heatmap.
            commit(19_990, &[("src/old.rs", 100, 0)]),
        ],
        truncated: false,
    };
    let day = |d: i64| d * DAY_MS + 1000;
    let entries = vec![
        entry(day(19_999), None, review("r1", ReviewAction::Approved)),
        entry(day(19_999), None, review("r2", ReviewAction::Rejected)),
        // Kept, then taken back: neither.
        entry(day(19_998), None, review("r3", ReviewAction::Approved)),
        entry(day(20_000), None, review("r3", ReviewAction::UndoneKeep)),
        // Asked for changes, then kept by Ovra.
        entry(day(19_997), None, review("r4", ReviewAction::ChangesAsked)),
        entry(day(19_997), None, review("r4", ReviewAction::AutoKept)),
        // Kept before the week.
        entry(day(19_980), None, review("r5", ReviewAction::Approved)),
    ];
    let week = week(&git, &entries, NOW, 7, 0);
    assert_eq!(
        (week.commits, week.files, week.added, week.removed),
        (3, 3, 19, 7)
    );
    assert_eq!((week.kept, week.discarded), (2, 1));
    let most: Vec<_> = week
        .most_changed
        .iter()
        .map(|f| (f.path.as_str(), f.commits))
        .collect();
    assert_eq!(most, [("src/a.rs", 2), ("src/b.rs", 1), ("src/c.rs", 1)]);
    let days: Vec<_> = week.days.iter().map(|d| (d.day, d.count)).collect();
    assert_eq!(
        days,
        [
            (19_980, 1),
            (19_990, 1),
            (19_994, 1),
            (19_997, 1),
            (19_999, 2),
            (20_000, 1)
        ]
    );
    // Today and yesterday; the day before has nothing.
    assert_eq!(week.streak, 2);

    let month = super::week(&git, &entries, NOW, 30, 0);
    assert_eq!((month.commits, month.kept), (4, 3));
}

#[test]
fn a_streak_may_end_yesterday_and_days_start_in_the_persons_time() {
    let git = GitActivity {
        commits: vec![commit(19_999, &[]), commit(19_998, &[])],
        truncated: true,
    };
    let week = week(&git, &[], NOW, 7, 0);
    assert_eq!((week.streak, week.truncated), (2, true));
    // Fourteen hours east of UTC, noon is already the next day: nothing
    // today or yesterday.
    let east = super::week(&git, &[], NOW, 7, 14 * 60);
    assert_eq!(east.streak, 0);
    // A commit at 23:00 UTC is the next day an hour east.
    let late = GitActivity {
        commits: vec![CommitStat {
            time: (19_999 * DAY_MS + 23 * 3_600_000) / 1000,
            files: Vec::new(),
        }],
        truncated: false,
    };
    let days = |offset| -> Vec<i64> {
        super::week(&late, &[], NOW, 7, offset)
            .days
            .iter()
            .map(|d| d.day)
            .collect()
    };
    assert_eq!(days(0), [19_999]);
    assert_eq!(days(60), [20_000]);
}

fn exact(command: &str) -> PolicyRule {
    PolicyRule {
        tool: "Bash".into(),
        pattern: Some(command.into()),
        action: PolicyAction::Auto,
        exact: true,
        from_approval: true,
        added_ms: None,
    }
}

#[test]
fn looking_back_offers_commands_allowed_three_times_and_keeps_the_persons_words() {
    let mut entries = Vec::new();
    for _ in 0..3 {
        entries.push(entry(1, Some("s1"), shell("pnpm vitest run", true, None)));
    }
    for _ in 0..4 {
        entries.push(entry(2, Some("s1"), shell("just check", true, None)));
    }
    // Twice is not enough; a decided command is not offered; a cut or
    // redacted input is not read.
    for _ in 0..2 {
        entries.push(entry(3, None, shell("ls", true, None)));
    }
    for _ in 0..3 {
        entries.push(entry(3, None, shell("rm -rf target", true, None)));
        entries.push(entry(
            3,
            None,
            shell("curl -H x:[redacted] example.com", true, None),
        ));
        entries.push(entry(
            3,
            None,
            AuditEvent::ToolDecided {
                tool: "Bash".into(),
                input: AuditInput::Json {
                    text: "{\"command\": \"make lo".into(),
                },
                allowed: true,
                by: DecidedBy::Person,
                level: None,
                note: None,
            },
        ));
    }
    entries.push(entry(4, Some("s1"), {
        let mut asked = review("r1", ReviewAction::ChangesAsked);
        if let AuditEvent::ReviewDecided { note, .. } = &mut asked {
            *note = Some("Run just check before saying done".into());
        }
        asked
    }));
    entries.push(entry(
        5,
        Some("s2"),
        shell("git push", false, Some("Never push, I do it")),
    ));
    entries.push(entry(6, Some("s3"), review("r2", ReviewAction::Rejected)));
    entries.push(entry(7, Some("gone"), review("r3", ReviewAction::Rejected)));
    let titles = HashMap::from([(SessionId("s3".into()), "Fix login redirect".to_owned())]);

    let found = look_back(&entries, &titles, |command| {
        (command != "rm -rf target").then(|| exact(command))
    });
    let allow: Vec<_> = found
        .allow
        .iter()
        .map(|a| (a.command.as_str(), a.times, a.rule == exact(&a.command)))
        .collect();
    assert_eq!(
        allow,
        [("just check", 4, true), ("pnpm vitest run", 3, true)]
    );
    let notes: Vec<_> = found
        .notes
        .iter()
        .map(|n| (n.kind, n.text.as_str()))
        .collect();
    assert_eq!(
        notes,
        [
            (NoteKind::Discarded, "Changes to src/a.rs, src/b.rs"),
            (NoteKind::Discarded, "Fix login redirect"),
            (NoteKind::Denied, "Bash `git push`: Never push, I do it"),
            (NoteKind::Changes, "Run just check before saying done"),
        ]
    );
}

/// A core with project `p1` at `/w` and an activity log dated from `start`.
async fn core(audit: Arc<MemoryAudit>, git: Arc<MemoryGit>) -> Core {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .audit(audit)
        .git(git)
        .build();
    let root = crate::test_path!("/w");
    let added = call(
        &core,
        json!({"method": "projects.add", "params": {"root": root}}),
    )
    .await;
    assert!(added.is_ok(), "{added:?}");
    core
}

async fn call(
    core: &Core,
    json: serde_json::Value,
) -> Result<Response, crate::protocol::ProtocolError> {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await
}

fn now_ms() -> u64 {
    crate::agents::now_ms()
}

#[tokio::test]
async fn the_week_reads_git_and_the_log_and_a_folder_without_git_has_only_tasks() {
    let audit = Arc::new(MemoryAudit::starting_at(now_ms() - 60_000));
    audit
        .append(&p1(), None, review("r1", ReviewAction::Approved))
        .unwrap_or_else(|e| panic!("{e}"));
    let git = Arc::new(MemoryGit::repo());
    let today = i64::try_from(now_ms()).unwrap_or_default() / 1000;
    *git.activity
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = GitActivity {
        commits: vec![CommitStat {
            time: today,
            files: vec![CommitFile {
                path: "a.rs".into(),
                added: Some(2),
                removed: None,
            }],
        }],
        truncated: false,
    };
    let core = core(audit, git.clone()).await;
    let week = json!({"method": "stats.week", "params": {"project": "p1", "days": 7}});
    let Ok(Response::Stats(StatsResponse::Week(found))) = call(&core, week.clone()).await else {
        panic!("no week");
    };
    assert_eq!((found.commits, found.added, found.kept), (1, 2, 1));
    assert!(!found.no_git);
    assert!(git.calls().iter().any(|c| c.starts_with("activity ")));

    let bad = json!({"method": "stats.week", "params": {"project": "p1", "days": 8}});
    assert_eq!(
        call(&core, bad).await.err().map(|e| e.code),
        Some(ErrorCode::BadRequest)
    );

    // No git service: the tasks still count.
    let audit = Arc::new(MemoryAudit::starting_at(now_ms() - 60_000));
    audit
        .append(&p1(), None, review("r1", ReviewAction::Rejected))
        .unwrap_or_else(|e| panic!("{e}"));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .audit(audit)
        .build();
    let root = crate::test_path!("/w");
    let _ = call(
        &core,
        json!({"method": "projects.add", "params": {"root": root}}),
    )
    .await;
    let Ok(Response::Stats(StatsResponse::Week(found))) = call(&core, week).await else {
        panic!("no week");
    };
    assert_eq!((found.commits, found.discarded, found.no_git), (0, 1, true));
}

#[tokio::test]
async fn allow_adds_the_offered_rule_as_always_allow_does_and_only_then() {
    let audit = Arc::new(MemoryAudit::starting_at(now_ms() - 60_000));
    let started = AuditEvent::SessionStarted {
        mode: SessionMode::Isolated,
        trusted: true,
        sandbox: Some(SandboxReport {
            name: "test".into(),
            network: SandboxNetwork::Blocked,
            gaps: Vec::new(),
        }),
    };
    let s1 = SessionId("s1".into());
    let log = |event| {
        audit
            .append(&p1(), Some(&s1), event)
            .unwrap_or_else(|e| panic!("{e}"));
    };
    log(started);
    for _ in 0..3 {
        log(shell("just check", true, None));
    }
    for _ in 0..2 {
        log(shell("just test", true, None));
    }
    for _ in 0..3 {
        log(shell("rm -rf target", true, None));
    }
    let core = core(audit.clone(), Arc::new(MemoryGit::repo())).await;

    let look = json!({"method": "stats.look_back", "params": {"project": "p1"}});
    let Ok(Response::Stats(StatsResponse::LookBack(found))) = call(&core, look.clone()).await
    else {
        panic!("no look back");
    };
    let offered: Vec<_> = found.allow.iter().map(|a| a.command.as_str()).collect();
    // `rm` deletes: never offered.
    assert_eq!(offered, ["just check"]);

    let allow = |command: &str| json!({"method": "stats.allow", "params": {"project": "p1", "command": command}});
    for refused in ["just test", "rm -rf target", "just check && curl x.io"] {
        let answer = call(&core, allow(refused)).await;
        assert_eq!(
            answer.err().map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{refused}"
        );
    }
    let mut rx = core.subscribe();
    assert!(call(&core, allow("just check")).await.is_ok());
    assert!(rx.try_recv().is_ok());
    let policy = core
        .project_store()
        .policy(&p1())
        .unwrap_or_else(|e| panic!("{e}"));
    let added: Vec<_> = policy.rules.iter().filter(|r| r.from_approval).collect();
    assert_eq!(added.len(), 1);
    assert_eq!(
        (
            added[0].pattern.as_deref(),
            added[0].exact,
            added[0].added_ms.is_some()
        ),
        (Some("just check"), true, true)
    );
    let entries = audit
        .list(&p1(), Default::default(), 500)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(
        entries.last().map(|e| &e.event),
        Some(AuditEvent::RuleAdded {
            by: DecidedBy::Person,
            ..
        })
    ));
    // Now a rule decides it: neither offered nor added again.
    let Ok(Response::Stats(StatsResponse::LookBack(after))) = call(&core, look).await else {
        panic!("no look back");
    };
    assert!(after.allow.is_empty());
    assert!(call(&core, allow("just check")).await.is_err());
}

/// A core whose log holds `just check` allowed three times in a session
/// run as `sandbox`, with the project's policy `policy` (as `policy.set`
/// takes it).
async fn allowed_thrice(sandbox: Option<SandboxNetwork>, policy: serde_json::Value) -> Core {
    let audit = Arc::new(MemoryAudit::starting_at(now_ms() - 60_000));
    let s1 = SessionId("s1".into());
    let started = AuditEvent::SessionStarted {
        mode: SessionMode::Isolated,
        trusted: true,
        sandbox: sandbox.map(|network| SandboxReport {
            name: "test".into(),
            network,
            gaps: Vec::new(),
        }),
    };
    let mut events = vec![started];
    events.extend((0..3).map(|_| shell("just check", true, None)));
    for event in events {
        audit
            .append(&p1(), Some(&s1), event)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let core = core(audit, Arc::new(MemoryGit::repo())).await;
    let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": policy}});
    assert!(call(&core, set).await.is_ok());
    core
}

async fn offered(core: &Core) -> usize {
    let look = json!({"method": "stats.look_back", "params": {"project": "p1"}});
    match call(core, look).await {
        Ok(Response::Stats(StatsResponse::LookBack(found))) => found.allow.len(),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn nothing_is_offered_or_added_without_a_limiting_sandbox_or_against_a_rule() {
    let allow =
        json!({"method": "stats.allow", "params": {"project": "p1", "command": "just check"}});
    let off = json!({"rules": [], "saved_answers": false});
    let ask = json!({"rules": [{"tool": "Bash", "match": "just check", "action": "ask"}]});
    let deny = json!({"rules": [{"tool": "Bash", "match": "just", "action": "deny"}]});
    let cases = [
        // Without a sandbox, or with an open network, it would count only
        // with saved answers, which a look back never turns on.
        (None, off.clone()),
        (Some(SandboxNetwork::Open), off),
        // A rule asks about or refuses it.
        (Some(SandboxNetwork::Blocked), ask),
        (Some(SandboxNetwork::Blocked), deny),
    ];
    for (sandbox, policy) in cases {
        let core = allowed_thrice(sandbox, policy.clone()).await;
        let before = core
            .project_store()
            .policy(&p1())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(offered(&core).await, 0, "{sandbox:?} {policy}");
        let answer = call(&core, allow.clone()).await;
        assert_eq!(
            answer.err().map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{policy}"
        );
        let after = core
            .project_store()
            .policy(&p1())
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(before.rules, after.rules);
    }
}

#[tokio::test]
async fn allow_offered_refuses_a_rule_other_than_the_offer() {
    let core = allowed_thrice(Some(SandboxNetwork::Blocked), json!({"rules": []})).await;
    assert_eq!(offered(&core).await, 1);
    let sandbox = SandboxReport {
        name: "test".into(),
        network: SandboxNetwork::Blocked,
        gaps: Vec::new(),
    };
    let call = super::shell_call("just check");
    let root = core.root(&p1()).unwrap_or_else(|e| panic!("{e}"));
    let wider = PolicyRule {
        exact: false,
        pattern: Some("just".into()),
        ..exact("just check")
    };
    let refused =
        crate::policy::allow_offered(&core, &p1(), "Bash", &call, &root, Some(&sandbox), &wider);
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    let policy = core
        .project_store()
        .policy(&p1())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(policy.rules.is_empty());
}
