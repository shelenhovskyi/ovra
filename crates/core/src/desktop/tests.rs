//! Desktop apps agents launch (`docs/specs/desktop-apps.md`).

use crate::fakes::wait;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::DESKTOP_APPS;
use crate::fakes::{FakeDesktopApps, MemoryAudit, MemoryFs, MemoryProjects, ScriptedAgent, Step};
use crate::protocol::agents::{AgentsResponse, SessionId};
use crate::protocol::audit::{AuditEvent, AuditRange};
use crate::protocol::desktop::DesktopResponse;
use crate::protocol::permissions::PermissionsEvent;
use crate::protocol::policy::{PolicyAction, PolicyRule};
use crate::protocol::projects::{ProjectId, ProjectsRequest};
use crate::protocol::{ErrorCode, Event, Request, Response};
use crate::services::{AuditLog, DesktopAction, ToolCaller, ToolRole};
use crate::{Core, test_path};

const ROOT: &str = test_path!("/work/app");

struct Fx {
    core: Core,
    apps: Arc<FakeDesktopApps>,
    audit: Arc<MemoryAudit>,
}

async fn fx() -> Fx {
    let apps = Arc::new(FakeDesktopApps::default());
    let audit = Arc::new(MemoryAudit::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .audit(audit.clone())
        .agents(Arc::new(ScriptedAgent::new(vec![
            vec![Step::Say("on it")];
            6
        ])))
        .desktop(apps.clone())
        .data_dir(test_path!("/data").into())
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    assert!(added.is_ok(), "{added:?}");
    Fx { core, apps, audit }
}

async fn call(core: &Core, value: serde_json::Value) -> Result<Response, ErrorCode> {
    let request: Request = serde_json::from_value(value).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await.map_err(|e| e.code)
}

fn code<T: std::fmt::Debug>(result: Result<T, crate::protocol::ProtocolError>) -> ErrorCode {
    match result {
        Err(e) => e.code,
        Ok(v) => panic!("expected an error, got {v:?}"),
    }
}

/// A direct session of `p1`, as its IDE tools call.
async fn agent(f: &Fx, extra: serde_json::Value) -> ToolCaller {
    let mut params =
        json!({"project": "p1", "agent": "claude", "mode": "direct", "prompt": "look"});
    if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
        p.extend(e.clone());
    }
    let started = call(&f.core, json!({"method": "agents.start", "params": params})).await;
    let Ok(Response::Agents(AgentsResponse::Session(info))) = started else {
        panic!("{started:?}");
    };
    ToolCaller {
        session: SessionId(info.id.0),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

async fn stop(f: &Fx, me: &ToolCaller) {
    let run = f.core.sessions().find(&me.session, |s| s.run());
    let mut rx = f.core.subscribe();
    let stopped = call(
        &f.core,
        json!({"method": "agents.stop", "params": {"session": me.session}}),
    )
    .await;
    assert!(stopped.is_ok(), "{stopped:?}");
    while f
        .core
        .sessions()
        .find(&me.session, |s| s.status().is_ended())
        != Ok(true)
    {
        let _ = rx.recv().await;
    }
    crate::servers::session_ended(&f.core, &me.session, run.unwrap_or_default());
}

/// Answers the next desktop card.
async fn answer(
    f: &Fx,
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    decision: &str,
    always: bool,
) {
    loop {
        let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await else {
            continue;
        };
        assert_eq!(r.tool, DESKTOP_APPS);
        assert_eq!(r.title.as_deref(), Some("Let the agent run and use App?"));
        let answered = call(
            &f.core,
            json!({"method": "permissions.answer", "params": {
            "id": r.id, "decision": decision, "always": always}}),
        )
        .await;
        assert!(answered.is_ok(), "{answered:?}");
        return;
    }
}

fn rule(f: &Fx, action: PolicyAction) {
    let p1 = ProjectId("p1".into());
    let mut policy = f.core.project_store().policy(&p1).unwrap_or_default();
    policy.rules.push(PolicyRule {
        tool: DESKTOP_APPS.to_owned(),
        pattern: None,
        action,
        exact: false,
        from_approval: false,
        added_ms: None,
    });
    assert!(f.core.project_store().set_policy(&p1, &policy).is_ok());
}

async fn listed(f: &Fx) -> Vec<String> {
    match call(
        &f.core,
        json!({"method": "desktop.list", "params": {"project": "p1"}}),
    )
    .await
    {
        Ok(Response::Desktop(DesktopResponse::List(apps))) => {
            apps.into_iter().map(|a| a.name).collect()
        }
        other => panic!("{other:?}"),
    }
}

fn audit(f: &Fx) -> Vec<String> {
    f.audit
        .list(&ProjectId("p1".into()), AuditRange::default(), 1000)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e.event {
            AuditEvent::DesktopAppLaunched { name, .. } => Some(format!("launched {name}")),
            AuditEvent::DesktopAppClosed { name, why, .. } => Some(format!("closed {name} {why}")),
            _ => None,
        })
        .collect()
}

fn app() -> Vec<String> {
    vec!["dist/App".into(), "--flag".into()]
}

#[tokio::test]
async fn an_app_runs_after_the_persons_yes_and_always_allow_is_the_switch() {
    let f = fx().await;
    let me = agent(&f, json!({})).await;
    let mut rx = f.core.subscribe();
    let command = app();
    let (refused, ()) = tokio::join!(
        f.core.desktop_launch(&me, &command, None),
        answer(&f, &mut rx, "deny", false)
    );
    assert_eq!(code(refused), ErrorCode::Forbidden);
    assert!(f.apps.running.lock().is_ok_and(|r| r.is_empty()));

    let (first, ()) = tokio::join!(
        f.core.desktop_launch(&me, &command, Some("ui")),
        answer(&f, &mut rx, "allow", true)
    );
    let first = first.unwrap_or_else(|e| panic!("{e}"));
    // A relative program is the work dir's; the folder is inside it.
    let running = f
        .apps
        .running
        .lock()
        .map(|r| r.get(&first.id).cloned())
        .ok()
        .flatten();
    assert_eq!(
        running,
        Some((
            vec![
                PathBuf::from(ROOT)
                    .join("dist")
                    .join("App")
                    .to_string_lossy()
                    .into_owned(),
                "--flag".into()
            ],
            PathBuf::from(ROOT).join("ui")
        ))
    );
    let seen = f.core.desktop_snapshot(&me, &first.id.0).await;
    assert!(seen.is_ok_and(|s| s.contains("[ref=e1]")));
    let click = DesktopAction::Click {
        target: "e1".into(),
    };
    assert!(
        f.core
            .desktop_act(&me, &first.id.0, click.clone())
            .await
            .is_ok()
    );
    assert!(f.core.desktop_screenshot(&me, &first.id.0).await.is_ok());
    assert!(f.core.desktop_close(&me, &first.id.0).is_ok());
    assert!(listed(&f).await.is_empty());

    // The switch is on: no card. It quits by itself; the person stops one.
    let second = f.core.desktop_launch(&me, &app(), None).await;
    let second = second.unwrap_or_else(|e| panic!("{e}"));
    f.apps.end(&second.id);
    let third = f.core.desktop_launch(&me, &app(), None).await;
    let third = third.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(listed(&f).await, ["App"]);
    let close = json!({"method": "desktop.close", "params": {"project": "p1", "id": third.id}});
    assert!(call(&f.core, close).await.is_ok());
    // A session's apps end with it.
    assert!(f.core.desktop_launch(&me, &app(), None).await.is_ok());
    stop(&f, &me).await;
    assert!(listed(&f).await.is_empty());
    assert_eq!(
        audit(&f),
        [
            "launched App",
            "closed App agent",
            "launched App",
            "closed App quit",
            "launched App",
            "closed App person",
            "launched App",
            "closed App session",
        ]
    );
    assert_eq!(
        f.apps.actions.lock().map(|a| a.len()).unwrap_or_default(),
        1
    );
}

#[tokio::test]
async fn only_the_launching_session_reaches_its_app_and_paths_stay_inside() {
    let f = fx().await;
    rule(&f, PolicyAction::Auto);
    let me = agent(&f, json!({})).await;
    let launched = f.core.desktop_launch(&me, &app(), None).await;
    let launched = launched.unwrap_or_else(|e| panic!("{e}"));
    let other = ToolCaller {
        session: SessionId("someone".into()),
        ..me.clone()
    };
    assert_eq!(
        code(f.core.desktop_snapshot(&other, &launched.id.0).await),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(f.core.desktop_close(&other, &launched.id.0)),
        ErrorCode::NotFound
    );
    let escape = vec!["../outside/App".to_owned()];
    assert_eq!(
        code(f.core.desktop_launch(&me, &escape, None).await),
        ErrorCode::Forbidden
    );
    assert_eq!(
        code(f.core.desktop_launch(&me, &app(), Some("../up")).await),
        ErrorCode::Forbidden
    );
    assert_eq!(
        code(f.core.desktop_launch(&me, &[], None).await),
        ErrorCode::BadRequest
    );
    // Three at once at most.
    for _ in 0..2 {
        assert!(f.core.desktop_launch(&me, &app(), None).await.is_ok());
    }
    assert_eq!(
        code(f.core.desktop_launch(&me, &app(), None).await),
        ErrorCode::Conflict
    );
}

#[tokio::test]
async fn deny_wins_even_under_bypass_and_research_or_planning_never_launch() {
    let f = fx().await;
    let bypass = agent(&f, json!({"access": "bypass"})).await;
    assert!(f.core.desktop_launch(&bypass, &app(), None).await.is_ok());
    rule(&f, PolicyAction::Deny);
    assert_eq!(
        code(f.core.desktop_launch(&bypass, &app(), None).await),
        ErrorCode::Forbidden
    );
    stop(&f, &bypass).await;
    for extra in [json!({"mode": "research"}), json!({"plan_first": true})] {
        let me = agent(&f, extra).await;
        assert_eq!(
            code(f.core.desktop_launch(&me, &app(), None).await),
            ErrorCode::Forbidden
        );
        stop(&f, &me).await;
    }
    let with_match = PolicyRule {
        tool: DESKTOP_APPS.to_owned(),
        pattern: Some("App".into()),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: false,
        added_ms: None,
    };
    assert!(crate::policy::check(&with_match).is_err());
}

#[tokio::test]
async fn without_desktop_support_nothing_is_asked() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]])))
        .data_dir(test_path!("/data").into())
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    assert!(added.is_ok(), "{added:?}");
    let f = Fx {
        core,
        apps: Arc::new(FakeDesktopApps::default()),
        audit: Arc::new(MemoryAudit::default()),
    };
    let me = agent(&f, json!({})).await;
    // No card waits: the call answers at once.
    assert_eq!(
        code(f.core.desktop_launch(&me, &app(), None).await),
        ErrorCode::Unavailable
    );
}

#[tokio::test]
async fn an_app_whose_session_ends_while_it_starts_is_closed() {
    let f = fx().await;
    rule(&f, PolicyAction::Auto);
    let me = agent(&f, json!({})).await;
    let hold = Arc::new(tokio::sync::Notify::new());
    if let Ok(mut h) = f.apps.hold.lock() {
        *h = Some(hold.clone());
    }
    let command = app();
    let end_meanwhile = async {
        wait::until("the app running", || {
            !f.apps.running.lock().is_ok_and(|r| r.is_empty())
        })
        .await;
        stop(&f, &me).await;
        hold.notify_one();
    };
    let (launched, ()) = tokio::join!(f.core.desktop_launch(&me, &command, None), end_meanwhile);
    assert_eq!(code(launched), ErrorCode::Conflict);
    assert!(f.apps.running.lock().is_ok_and(|r| r.is_empty()));
    assert!(listed(&f).await.is_empty());
}

#[tokio::test]
async fn shells_and_drive_relative_programs_are_refused() {
    let f = fx().await;
    rule(&f, PolicyAction::Auto);
    let me = agent(&f, json!({})).await;
    for program in [
        "sh",
        "/bin/bash",
        "PowerShell.exe",
        "C:App",
        "/usr/bin/python3.12",
        "cmd. ",
        "run.bat",
        "node",
    ] {
        let command = vec![program.to_owned(), "-c".to_owned()];
        assert_eq!(
            code(f.core.desktop_launch(&me, &command, None).await),
            ErrorCode::Forbidden,
            "{program}"
        );
    }
    assert!(f.apps.running.lock().is_ok_and(|r| r.is_empty()));
}

#[tokio::test]
async fn a_dropped_launch_closes_what_it_started() {
    let f = fx().await;
    rule(&f, PolicyAction::Auto);
    let me = agent(&f, json!({})).await;
    if let Ok(mut h) = f.apps.hold.lock() {
        *h = Some(Arc::new(tokio::sync::Notify::new()));
    }
    let command = app();
    let mut launch = Box::pin(f.core.desktop_launch(&me, &command, None));
    wait::until_async("the app running", async || {
        tokio::select! {
            biased;
            _ = &mut launch => panic!("the launch finished while held"),
            () = wait::a_turn() => {}
        }
        f.apps.running.lock().is_ok_and(|r| !r.is_empty())
    })
    .await;
    drop(launch);
    assert!(f.apps.running.lock().is_ok_and(|r| r.is_empty()));
    assert_eq!(f.apps.closed.lock().map(|c| c.len()).unwrap_or_default(), 1);
    assert!(listed(&f).await.is_empty());
}
