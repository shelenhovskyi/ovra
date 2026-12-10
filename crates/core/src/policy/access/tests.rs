//! The access level is inert: it is another name for the two switches and
//! nothing that decides a call reads it.

use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use super::{Here, plain, shown};
use crate::Core;
use crate::fakes::{MemoryAudit, MemoryProjects};
use crate::protocol::agents::{SandboxNetwork, SandboxReport, SessionMode};
use crate::protocol::audit::AuditEvent;
use crate::protocol::policy::{AccessLevel, Policy, PolicyAction, PolicyResponse, PolicyRule};
use crate::protocol::{ErrorCode, Request, Response};
use crate::services::{AuditLog, ProjectStore};

const LEVELS: [AccessLevel; 4] = [
    AccessLevel::AskFirst,
    AccessLevel::EditFiles,
    AccessLevel::WorkAlone,
    AccessLevel::Auto,
];

/// The person's own computer with a sandbox that holds agents.
const HERE: Here = Here {
    cap: AccessLevel::Bypass,
    sandboxed: true,
};

fn kept(asked: Policy, stored: &Policy) -> Result<Policy, crate::protocol::ProtocolError> {
    super::kept(asked, stored, HERE)
}
const SWITCHES: [(bool, bool); 4] = [(false, false), (false, true), (true, true), (true, false)];

fn switched((quiet, ask_commands): (bool, bool), new_tasks: Option<AccessLevel>) -> Policy {
    Policy {
        quiet,
        ask_commands,
        new_tasks,
        ..Policy::default()
    }
}

#[test]
fn levels_and_switches_name_each_other() {
    let lines: Vec<String> = SWITCHES
        .iter()
        .map(|&(quiet, ask)| {
            let level = AccessLevel::from_switches(quiet, ask);
            // What a level writes reads back as that level.
            let back = level
                .switches()
                .map(|(q, a)| AccessLevel::from_switches(q, a));
            assert_eq!(back, Some(level));
            format!("quiet {quiet}, ask_commands {ask}: {level:?}")
        })
        .chain(LEVELS.iter().map(|l| format!("{l:?}: {:?}", l.switches())))
        .collect();
    insta::assert_snapshot!(lines.join("\n"), @"
    quiet false, ask_commands false: AskFirst
    quiet false, ask_commands true: AskFirst
    quiet true, ask_commands true: EditFiles
    quiet true, ask_commands false: WorkAlone
    AskFirst: Some((false, false))
    EditFiles: Some((true, true))
    WorkAlone: Some((true, false))
    Auto: None
    ");
    assert_eq!(
        serde_json::to_value(LEVELS).unwrap_or_default(),
        json!(["ask_first", "edit_files", "work_alone", "auto"])
    );
}

#[test]
fn a_level_only_ever_becomes_switches_the_same_request_could_send() {
    for stored in SWITCHES {
        let stored = switched(stored, None);
        let before = AccessLevel::from_switches(stored.quiet, stored.ask_commands);
        for sent in SWITCHES {
            // A client from before levels: exactly what it sent.
            let old = switched(sent, None);
            assert_eq!(kept(old.clone(), &stored).ok(), Some(old.clone()));
            // One that sends back the level it read: the same.
            assert_eq!(kept(switched(sent, Some(before)), &stored).ok(), Some(old));
            for level in LEVELS {
                let Ok(policy) = kept(switched(sent, Some(level)), &stored) else {
                    continue;
                };
                // Never kept, so nothing that decides can see one.
                assert_eq!(policy.new_tasks, None);
                let pair = (policy.quiet, policy.ask_commands);
                // Auto is Work alone's switches plus its own marks.
                let wanted = level.switches().unwrap_or((true, false));
                assert!(pair == sent || pair == wanted);
                assert_eq!(
                    policy.full_access,
                    level == AccessLevel::Auto && level != before
                );
            }
        }
    }
}

#[test]
fn a_new_level_sets_the_switches_and_auto_its_own_mark() {
    let mut lines = Vec::new();
    for stored in SWITCHES {
        for level in LEVELS {
            // The switches as the client read them, with another level.
            let got = kept(switched(stored, Some(level)), &switched(stored, None));
            let got = match got {
                Ok(p) => format!(
                    "quiet {}, ask_commands {}, full {}",
                    p.quiet, p.ask_commands, p.full_access
                ),
                Err(e) => format!("{:?}", e.code),
            };
            lines.push(format!("{stored:?} + {level:?} -> {got}"));
        }
    }
    insta::assert_snapshot!(lines.join("\n"), @"
    (false, false) + AskFirst -> quiet false, ask_commands false, full false
    (false, false) + EditFiles -> quiet true, ask_commands true, full false
    (false, false) + WorkAlone -> quiet true, ask_commands false, full false
    (false, false) + Auto -> quiet true, ask_commands false, full true
    (false, true) + AskFirst -> quiet false, ask_commands true, full false
    (false, true) + EditFiles -> quiet true, ask_commands true, full false
    (false, true) + WorkAlone -> quiet true, ask_commands false, full false
    (false, true) + Auto -> quiet true, ask_commands false, full true
    (true, true) + AskFirst -> quiet false, ask_commands false, full false
    (true, true) + EditFiles -> quiet true, ask_commands true, full false
    (true, true) + WorkAlone -> quiet true, ask_commands false, full false
    (true, true) + Auto -> quiet true, ask_commands false, full true
    (true, false) + AskFirst -> quiet false, ask_commands false, full false
    (true, false) + EditFiles -> quiet true, ask_commands true, full false
    (true, false) + WorkAlone -> quiet true, ask_commands false, full false
    (true, false) + Auto -> quiet true, ask_commands false, full true
    ");
    // Both changed, and to different levels: refused, not guessed.
    let both = switched((true, false), Some(AccessLevel::EditFiles));
    let code = kept(both, &Policy::default()).err().map(|e| e.code);
    assert_eq!(code, Some(ErrorCode::BadRequest));
    // Both changed to the same level: kept.
    let both = switched((true, true), Some(AccessLevel::EditFiles));
    assert_eq!(
        kept(both, &Policy::default()).ok(),
        Some(switched((true, true), None))
    );
}

fn sandboxes() -> [Option<SandboxReport>; 3] {
    let report = |name: &str, network| SandboxReport {
        name: name.into(),
        network,
        gaps: Vec::new(),
    };
    [
        None,
        Some(report("bubblewrap", SandboxNetwork::Proxy)),
        Some(report("other", SandboxNetwork::Open)),
    ]
}

/// Everything the policy code answers about `calls` under `policy`.
fn decisions(policy: &Policy) -> Vec<String> {
    let work = Path::new(crate::test_path!("/w"));
    let calls = [
        ("Read", json!({"file_path": "src/a.rs"})),
        ("Read", json!({"file_path": "/etc/passwd"})),
        ("Grep", json!({"pattern": "x", "path": "src"})),
        ("Edit", json!({"file_path": "src/a.rs"})),
        ("Edit", json!({"file_path": "package.json"})),
        ("Bash", json!({"command": "npm test"})),
        ("Bash", json!({"command": "git status"})),
        ("Bash", json!({"command": "git push"})),
        ("Bash", json!({"command": "rm -rf /"})),
        ("WebFetch", json!({"url": "https://docs.rs/serde"})),
        ("mcp__x__y", json!({})),
    ];
    let modes = [
        SessionMode::Direct,
        SessionMode::Isolated,
        SessionMode::Research,
    ];
    let mut lines = Vec::new();
    for sandbox in sandboxes() {
        let sandbox = sandbox.as_ref();
        lines.push(format!("{:?}", crate::policy::counts_auto(policy, sandbox)));
        for (tool, input) in &calls {
            let call = crate::fakes::tool(tool, input.clone()).call;
            let rule = crate::policy::decide(policy, tool, &call, work, sandbox);
            let always = crate::policy::always_rule(policy, tool, &call, work, sandbox);
            let quiet = modes
                .map(|mode| crate::policy::quiet::allows(policy, tool, &call, work, sandbox, mode));
            lines.push(format!("{tool} {input}: {rule:?} {always:?} {quiet:?}"));
        }
    }
    lines
}

#[test]
fn no_decision_differs_by_the_level() {
    let rule = |pattern: &str, action| PolicyRule {
        tool: "Bash".into(),
        pattern: Some(pattern.into()),
        action,
        exact: false,
        from_approval: false,
        added_ms: None,
    };
    let mut allowed = 0;
    for switches in SWITCHES {
        for unsandboxed in [false, true] {
            let policy = Policy {
                rules: vec![
                    rule("git status", PolicyAction::Auto),
                    rule("git push", PolicyAction::Deny),
                ],
                unsandboxed,
                ..switched(switches, None)
            };
            let plain = decisions(&policy);
            allowed += plain.iter().filter(|l| l.contains("true")).count();
            for level in LEVELS {
                let with = Policy {
                    new_tasks: Some(level),
                    suggested: false,
                    levels: Vec::new(),
                    ..policy.clone()
                };
                assert_eq!(decisions(&with), plain, "{switches:?} {level:?}");
            }
        }
    }
    // The table is not all "ask": the switches do decide.
    assert!(allowed > 50, "{allowed}");
}

#[tokio::test]
async fn the_core_shows_the_level_and_keeps_only_the_switches() {
    let audit = Arc::new(MemoryAudit::default());
    let projects = Arc::new(MemoryProjects::default());
    let core = Core::builder("test")
        .projects(projects.clone())
        .audit(audit.clone())
        .build();
    let call = |json: serde_json::Value| {
        let core = core.clone();
        async move {
            let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
            match core.handle(request).await {
                Ok(Response::Policy(PolicyResponse::Policy(policy))) => Ok(policy),
                Ok(other) => panic!("unexpected {other:?}"),
                Err(e) => Err(e.code),
            }
        }
    };
    let root = crate::test_path!("/w");
    let add = json!({"method": "projects.add", "params": {"root": root}});
    let request: Request = serde_json::from_value(add).unwrap_or_else(|e| panic!("{e}"));
    assert!(core.handle(request).await.is_ok());
    let project = crate::protocol::projects::ProjectId("p1".into());
    // From the policy before levels.
    projects
        .set_policy(&project, &Policy::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let stored = || projects.policy(&project).unwrap_or_else(|e| panic!("{e}"));
    let set = |policy: serde_json::Value, expected: &Policy| {
        json!({"method": "policy.set", "params": {
            "project": "p1", "policy": policy, "expected": expected}})
    };

    let get = json!({"method": "policy.get", "params": {"project": "p1"}});
    let first = call(get).await.unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(first, shown(Policy::default(), HERE));
    assert_eq!(first.new_tasks, Some(AccessLevel::AskFirst));

    // A new client names a level; what it read is what it expects.
    let edit = set(json!({"rules": [], "new_tasks": "edit_files"}), &first);
    let second = call(edit).await.unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(second.new_tasks, Some(AccessLevel::EditFiles));
    assert_eq!(stored(), switched((true, true), None));

    // A newer client copies the old policy, with the level it read, and
    // turns the switches off: the echoed level does not turn them on again.
    let off = set(json!({"rules": [], "new_tasks": "edit_files"}), &second);
    let third = call(off).await.unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(third.new_tasks, Some(AccessLevel::AskFirst));
    assert_eq!(stored(), Policy::default());

    // The audit log records what was kept, as before levels.
    let recorded: Vec<Policy> = audit
        .list(&project, Default::default(), 10)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e.event {
            AuditEvent::PolicyChanged { policy } => Some(policy),
            _ => None,
        })
        .collect();
    // The suggested policy, then the two changes kept.
    assert!(recorded.len() == 3 && recorded.iter().all(|p| *p == plain(p.clone())));
}

#[test]
fn a_new_project_gets_auto_in_the_app_and_elsewhere_works_alone_only_in_a_trusted_sandbox() {
    use crate::services::SandboxStatus;
    let sandbox = |name: &str| SandboxStatus::Available {
        name: name.into(),
        gaps: Vec::new(),
    };
    let none = SandboxStatus::Unavailable {
        reason: "off".into(),
    };
    let lines: Vec<String> = [
        Some(sandbox("bubblewrap, seccomp")),
        Some(sandbox("Seatbelt")),
        Some(none),
        None,
    ]
    .iter()
    .map(|status| {
        let p = super::suggested(status.as_ref(), false);
        format!(
            "{:?}: {:?} unsandboxed={} saved_answers={:?} suggested={}",
            status.as_ref().map(|s| match s {
                SandboxStatus::Available { name, .. } => name.as_str(),
                SandboxStatus::Unavailable { .. } => "unavailable",
            }),
            AccessLevel::from_switches(p.quiet, p.ask_commands),
            p.unsandboxed,
            p.saved_answers,
            p.suggested
        )
    })
    .collect();
    insta::assert_snapshot!(lines.join("\n"), @r#"
    Some("bubblewrap, seccomp"): WorkAlone unsandboxed=false saved_answers=None suggested=true
    Some("Seatbelt"): WorkAlone unsandboxed=false saved_answers=None suggested=true
    Some("unavailable"): EditFiles unsandboxed=true saved_answers=Some(false) suggested=true
    None: EditFiles unsandboxed=true saved_answers=Some(false) suggested=true
    "#);
    // In the person's app, whatever the sandbox: Auto (ADR 0032).
    for sandbox in [Some(sandbox("bubblewrap, seccomp")), None] {
        let p = super::suggested(sandbox.as_ref(), true);
        assert_eq!(super::level(&p), AccessLevel::Auto);
        assert!(p.suggested);
    }
}

#[test]
fn bypass_is_set_and_ended_only_by_naming_a_level() {
    let stored = kept(
        switched((false, false), Some(AccessLevel::Bypass)),
        &Policy::default(),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&stored), AccessLevel::Bypass);
    // A client that does not know the field and sends back what it read keeps it.
    let mut read = super::plain(stored.clone());
    read.bypass = false;
    let back = kept(read, &stored).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&back), AccessLevel::Bypass);
    // Auto named ends it; changed switches end both.
    let auto = kept(switched((true, false), Some(AccessLevel::Auto)), &stored)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&auto), AccessLevel::Auto);
    let ask = kept(switched((false, false), None), &stored).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&ask), AccessLevel::AskFirst);
    // A task at bypass decides on full access's switches and its own mark.
    let task = super::for_task(Policy::default(), Some(AccessLevel::Bypass));
    assert!(task.full_access && task.bypass && task.quiet && !task.ask_commands);
}

#[test]
fn auto_is_set_and_ended_only_by_naming_a_level() {
    let stored = kept(
        switched((false, false), Some(AccessLevel::Auto)),
        &Policy::default(),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&stored), AccessLevel::Auto);
    assert!(stored.full_access && stored.auto && !stored.bypass);
    // A client that does not know the field and sends back what it read keeps it.
    let mut read = super::plain(stored.clone());
    read.auto = false;
    let back = kept(read, &stored).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&back), AccessLevel::Auto);
    // Bypass named ends it; changed switches end both.
    let bypass = kept(switched((true, false), Some(AccessLevel::Bypass)), &stored)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&bypass), AccessLevel::Bypass);
    assert!(!bypass.auto);
    let ask = kept(switched((false, false), None), &stored).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&ask), AccessLevel::AskFirst);
    // A task at Auto runs as the person, on full access's switches and its own mark.
    let task = super::for_task(Policy::default(), Some(AccessLevel::Auto));
    assert!(task.full_access && task.auto && !task.bypass && task.quiet && !task.ask_commands);
    assert!(AccessLevel::Auto.outside_sandbox());
    assert!(AccessLevel::WorkAlone < AccessLevel::Auto && AccessLevel::Auto < AccessLevel::Bypass);
}

#[tokio::test]
async fn a_project_added_in_the_persons_app_starts_at_auto() {
    for (mode, level) in [
        ("headless", AccessLevel::Auto),
        ("tauri", AccessLevel::Auto),
        ("remote", AccessLevel::EditFiles),
    ] {
        let core = Core::builder(mode)
            .projects(Arc::new(MemoryProjects::default()))
            .build();
        let root = crate::test_path!("/w");
        let add = json!({"method": "projects.add", "params": {"root": root}});
        let request: Request = serde_json::from_value(add).unwrap_or_else(|e| panic!("{e}"));
        assert!(core.handle(request).await.is_ok());
        let get = json!({"method": "policy.get", "params": {"project": "p1"}});
        let request: Request = serde_json::from_value(get).unwrap_or_else(|e| panic!("{e}"));
        let Ok(Response::Policy(PolicyResponse::Policy(policy))) = core.handle(request).await
        else {
            panic!("no policy");
        };
        assert_eq!(policy.new_tasks, Some(level), "{mode}");
        assert!(policy.suggested);
    }
}

#[tokio::test]
async fn the_suggestion_holds_until_the_person_changes_the_level_or_opt_in() {
    let projects = Arc::new(MemoryProjects::default());
    let core = Core::builder("test").projects(projects.clone()).build();
    let call = |json: serde_json::Value| {
        let core = core.clone();
        async move {
            let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
            match core.handle(request).await {
                Ok(Response::Policy(PolicyResponse::Policy(policy))) => policy,
                other => panic!("unexpected {other:?}"),
            }
        }
    };
    let root = crate::test_path!("/w");
    let add = json!({"method": "projects.add", "params": {"root": root}});
    let request: Request = serde_json::from_value(add.clone()).unwrap_or_else(|e| panic!("{e}"));
    assert!(core.handle(request).await.is_ok());
    let get = json!({"method": "policy.get", "params": {"project": "p1"}});
    let shown_now = call(get.clone()).await;
    assert!(shown_now.suggested);
    assert_eq!(shown_now.levels.len(), 5);
    // Sending back what it read, with a rule, keeps the suggestion; the
    // levels a client sends are not stored.
    let mut with_rule = shown_now.clone();
    with_rule.rules.push(PolicyRule {
        tool: "Bash".into(),
        pattern: Some("npm test".into()),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: false,
        added_ms: None,
    });
    let set = |policy: &Policy| json!({"method": "policy.set", "params": {"project": "p1", "policy": policy}});
    assert!(call(set(&with_rule)).await.suggested);
    let project = crate::protocol::projects::ProjectId("p1".into());
    let stored = || projects.policy(&project).unwrap_or_else(|e| panic!("{e}"));
    assert!(stored().levels.is_empty());
    // Without a level too.
    let mut bare = call(get.clone()).await;
    bare.new_tasks = None;
    assert!(call(set(&bare)).await.suggested);
    assert!(stored().levels.is_empty());
    // Adding the same folder again keeps the person's policy.
    let request: Request = serde_json::from_value(add).unwrap_or_else(|e| panic!("{e}"));
    assert!(core.handle(request).await.is_ok());
    assert_eq!(stored().rules.len(), 1);
    // Saved answers turned on: the person's choice now.
    let mut saved = call(get.clone()).await;
    saved.saved_answers = Some(true);
    let saved = call(set(&saved)).await;
    assert!(!saved.suggested);
    let mut undo = saved.clone();
    undo.saved_answers = Some(false);
    assert!(!call(set(&undo)).await.suggested);
    // A new level is the person's: no longer suggested, nor set again.
    let mut alone = call(get.clone()).await;
    alone.new_tasks = Some(AccessLevel::WorkAlone);
    assert!(!call(set(&alone)).await.suggested);
    let mut back = call(get).await;
    back.new_tasks = Some(AccessLevel::EditFiles);
    back.suggested = true;
    assert!(!call(set(&back)).await.suggested);
}

#[tokio::test]
async fn a_change_built_from_a_suggested_policy_is_kept_with_or_without_the_mark() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .build();
    let call = |json: serde_json::Value| {
        let core = core.clone();
        async move {
            let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
            core.handle(request).await.map_err(|e| e.code)
        }
    };
    let root = crate::test_path!("/w");
    assert!(
        call(json!({"method": "projects.add", "params": {"root": root}}))
            .await
            .is_ok()
    );
    let get = json!({"method": "policy.get", "params": {"project": "p1"}});
    for keep_mark in [true, false] {
        let Ok(Response::Policy(PolicyResponse::Policy(read))) = call(get.clone()).await else {
            panic!("no policy");
        };
        // A client that drops what it cannot set still expects the same.
        let mut expected = read.clone();
        expected.suggested = keep_mark && read.suggested;
        let mut changed = read.clone();
        changed.rules = vec![PolicyRule {
            tool: "Bash".into(),
            pattern: Some(
                if keep_mark {
                    "npm test"
                } else {
                    "npm run lint"
                }
                .into(),
            ),
            action: PolicyAction::Auto,
            exact: false,
            from_approval: false,
            added_ms: None,
        }];
        let set = json!({"method": "policy.set", "params": {
            "project": "p1", "policy": changed, "expected": expected}});
        assert!(call(set).await.is_ok(), "{keep_mark}");
    }
}

#[test]
fn commands_without_a_sandbox_are_kept_only_with_the_level_opt_in() {
    let stored = Policy {
        quiet: true,
        unsandboxed: true,
        unsandboxed_commands: true,
        ..Policy::default()
    };
    for (unsandboxed, kept_on) in [(true, true), (false, false)] {
        let asked = Policy {
            unsandboxed,
            ..stored.clone()
        };
        let policy = kept(asked, &stored).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(policy.unsandboxed_commands, kept_on, "{unsandboxed}");
    }
}

#[test]
fn three_levels_are_offered_where_no_sandbox_holds_the_agents() {
    let mac = Here {
        cap: AccessLevel::Bypass,
        sandboxed: false,
    };
    let names = |here: Here| shown(Policy::default(), here).levels;
    assert_eq!(
        names(mac),
        [
            AccessLevel::AskFirst,
            AccessLevel::Auto,
            AccessLevel::Bypass
        ]
    );
    assert_eq!(
        names(HERE),
        [
            AccessLevel::AskFirst,
            AccessLevel::EditFiles,
            AccessLevel::WorkAlone,
            AccessLevel::Auto,
            AccessLevel::Bypass
        ]
    );
    let remote = Here {
        cap: AccessLevel::Auto,
        sandboxed: false,
    };
    assert_eq!(names(remote), [AccessLevel::AskFirst, AccessLevel::Auto]);
    // Edit files and Work alone run as Auto there (ADR 0032), so they show
    // as Auto; what is stored stays, and Auto sent back keeps it.
    for level in [AccessLevel::EditFiles, AccessLevel::WorkAlone] {
        let (quiet, ask) = level.switches().unwrap_or_default();
        let stored = switched((quiet, ask), None);
        assert_eq!(
            shown(stored.clone(), mac).new_tasks,
            Some(AccessLevel::Auto)
        );
        assert_eq!(shown(stored.clone(), HERE).new_tasks, Some(level));
        let back = super::kept(
            switched((quiet, ask), Some(AccessLevel::Auto)),
            &stored,
            mac,
        );
        assert_eq!(back.map(|p| super::level(&p)).ok(), Some(level));
        // Auto chosen where a sandbox holds the agents is Auto.
        let auto = super::kept(
            switched((quiet, ask), Some(AccessLevel::Auto)),
            &stored,
            HERE,
        );
        assert_eq!(auto.map(|p| super::level(&p)).ok(), Some(AccessLevel::Auto));
    }
}

#[test]
fn bypass_a_remote_switch_caps_stays_stored_when_auto_comes_back() {
    let capped = Here {
        cap: AccessLevel::Auto,
        sandboxed: true,
    };
    let stored = kept(
        switched((false, false), Some(AccessLevel::Bypass)),
        &Policy::default(),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        shown(stored.clone(), capped).new_tasks,
        Some(AccessLevel::Auto)
    );
    let mut back = plain(stored.clone());
    back.new_tasks = Some(AccessLevel::Auto);
    let back = super::kept(back, &stored, capped).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(super::level(&back), AccessLevel::Bypass);
}

#[test]
fn full_access_as_stored_before_is_auto() {
    // A project's new tasks: the mark without `auto`.
    let old = Policy {
        quiet: true,
        full_access: true,
        ..Policy::default()
    };
    assert_eq!(super::level(&old), AccessLevel::Auto);
    assert_eq!(shown(old, HERE).new_tasks, Some(AccessLevel::Auto));
    // A task's level, a template's or a schedule's, as stored or sent.
    let level: AccessLevel =
        serde_json::from_value(json!("full_access")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(level, AccessLevel::Auto);
    assert_eq!(serde_json::to_value(level).ok(), Some(json!("auto")));
}

#[test]
fn a_cloned_project_never_starts_at_auto() {
    use crate::services::SandboxStatus;
    let seatbelt = SandboxStatus::Available {
        name: "Seatbelt".into(),
        gaps: Vec::new(),
    };
    let off = SandboxStatus::Unavailable {
        reason: "off".into(),
    };
    // Edit files would read as Auto without a sandbox: only Ask first is lower.
    for (status, want) in [
        (Some(seatbelt), AccessLevel::WorkAlone),
        (Some(off.clone()), AccessLevel::AskFirst),
        (None, AccessLevel::AskFirst),
    ] {
        let cloned = super::suggested_cloned(status.as_ref());
        assert_eq!(super::level(&cloned), want, "{status:?}");
        assert!(cloned.suggested && cloned == plain(cloned.clone()));
    }
    // A known project a clone fills with new code keeps its rules, not its Auto.
    let rule = PolicyRule {
        tool: "Bash".into(),
        pattern: Some("npm test".into()),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    };
    let mut auto = Policy {
        suggested: false,
        ..super::suggested(Some(&off), true)
    };
    auto.rules.push(rule.clone());
    let lowered = super::at_most_cloned(auto, super::suggested_cloned(Some(&off)));
    assert_eq!(super::level(&lowered), AccessLevel::AskFirst);
    assert!(lowered.suggested);
    assert_eq!(lowered.rules, [rule]);
    let strict = Policy::default();
    assert_eq!(
        super::at_most_cloned(strict.clone(), super::suggested_cloned(None)),
        strict
    );
}
