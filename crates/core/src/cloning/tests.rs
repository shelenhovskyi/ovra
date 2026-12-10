use std::path::Path;
use std::sync::Arc;

use crate::fakes::{MemoryForge, MemoryProjects};
use crate::protocol::agents::ProjectAgentConfig;
use crate::protocol::projects::{CloneId, ProjectsEvent, ProjectsRequest, ProjectsResponse};
use crate::protocol::{ErrorCode, Event, ProtocolError, Request, Response};
use crate::services::ProjectStore;
use crate::{Core, test_path};

const HOME: &str = test_path!("/home/ada");

fn fixture() -> (Core, Arc<MemoryForge>, Arc<MemoryProjects>) {
    let forge = Arc::new(MemoryForge::default());
    let projects = Arc::new(MemoryProjects::default());
    let core = Core::builder("test")
        .projects(projects.clone())
        .forge(forge.clone())
        .build();
    (core, forge, projects)
}

async fn clone(core: &Core, url: &str, parent: &str, name: &str) -> Result<CloneId, ErrorCode> {
    let request = Request::Projects(ProjectsRequest::Clone {
        url: url.into(),
        parent: parent.into(),
        name: name.into(),
    });
    match core.handle(request).await {
        Ok(Response::Projects(ProjectsResponse::CloneStarted { id })) => Ok(id),
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e.code),
    }
}

/// The clone events of `id` up to its `clone_done`.
async fn events_of(
    events: &mut tokio::sync::broadcast::Receiver<Event>,
    id: CloneId,
) -> Vec<ProjectsEvent> {
    let mut seen = Vec::new();
    while let Some(event) = Core::next_event(events).await {
        let Event::Projects(event) = event else {
            continue;
        };
        let (ProjectsEvent::CloneProgress { id: of, .. } | ProjectsEvent::CloneDone { id: of, .. }) =
            &event
        else {
            continue;
        };
        if *of != id {
            continue;
        }
        let done = matches!(event, ProjectsEvent::CloneDone { .. });
        seen.push(event);
        if done {
            break;
        }
    }
    seen
}

#[tokio::test]
async fn a_clone_reports_progress_then_adds_an_untrusted_project() {
    let (core, forge, projects) = fixture();
    let mut events = core.subscribe();
    let url = "https://github.com/o/r.git";
    let id = clone(&core, url, HOME, " r ").await;
    let Ok(id) = id else { panic!("{id:?}") };
    let seen = events_of(&mut events, id).await;
    let [ProjectsEvent::CloneProgress { percent: 50, .. }, done] = seen.as_slice() else {
        panic!("{seen:?}");
    };
    let ProjectsEvent::CloneDone {
        project: Some(project),
        error: None,
        cancelled: false,
        ..
    } = done
    else {
        panic!("{done:?}");
    };
    let dest = Path::new(HOME).join("r");
    assert_eq!(Path::new(&project.root), dest);
    assert!(!project.trusted);
    let listed = projects.list().unwrap_or_default();
    assert_eq!(listed.len(), 1);
    let cloned = forge.cloned.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(cloned, [(url.to_owned(), dest)]);
}

#[tokio::test]
async fn a_known_project_at_the_clone_folder_loses_its_trust() {
    let (core, _forge, projects) = fixture();
    let dest = Path::new(HOME).join("r");
    let old = projects.add(&dest).unwrap_or_else(|e| panic!("{e:?}"));
    let config = ProjectAgentConfig {
        fingerprint: "9f2c".into(),
        items: Vec::new(),
    };
    let trusted = projects.set_trusted(&old.id, Some(config));
    assert!(trusted.is_ok_and(|p| p.trusted));
    let auto = crate::policy::access::suggested(None, true);
    assert!(projects.set_policy(&old.id, &auto).is_ok());
    let mut events = core.subscribe();
    let id = clone(&core, "git@github.com:o/r.git", HOME, "r").await;
    let Ok(id) = id else { panic!("{id:?}") };
    let seen = events_of(&mut events, id).await;
    let Some(ProjectsEvent::CloneDone {
        project: Some(project),
        ..
    }) = seen.last()
    else {
        panic!("{seen:?}");
    };
    assert_eq!(project.id, old.id);
    assert!(!project.trusted);
    let kept = projects.trusted_config(&old.id);
    assert!(kept.is_ok_and(|c| c.is_none()));
    // Nor does its Auto hold for the new code.
    assert_eq!(
        level_of(&core, &old.id.0).await,
        Some(crate::protocol::policy::AccessLevel::AskFirst)
    );
}

#[tokio::test]
async fn a_cancelled_clone_ends_cancelled_and_adds_nothing() {
    let (core, forge, projects) = fixture();
    if let Ok(mut hold) = forge.hold_clones.lock() {
        *hold = true;
    }
    let mut events = core.subscribe();
    let id = clone(&core, "https://example.com/big.git", HOME, "big").await;
    let Ok(id) = id else { panic!("{id:?}") };
    // Waits until it runs, then cancels it.
    while !matches!(
        Core::next_event(&mut events).await,
        Some(Event::Projects(ProjectsEvent::CloneProgress { .. }))
    ) {}
    let cancel = Request::Projects(ProjectsRequest::CloneCancel { id });
    assert!(core.handle(cancel.clone()).await.is_ok());
    let seen = events_of(&mut events, id).await;
    assert!(
        matches!(
            seen.as_slice(),
            [ProjectsEvent::CloneDone {
                project: None,
                error: None,
                cancelled: true,
                ..
            }]
        ),
        "{seen:?}"
    );
    assert!(projects.list().unwrap_or_default().is_empty());
    // Cancelling one that ended is fine.
    assert!(core.handle(cancel).await.is_ok());
}

#[tokio::test]
async fn a_failed_clone_carries_the_forges_error() {
    let (core, forge, projects) = fixture();
    let refused = ProtocolError::new(ErrorCode::Unavailable, "git could not sign in");
    if let Ok(mut refuse) = forge.refuse_clone.lock() {
        *refuse = Some(refused.clone());
    }
    let mut events = core.subscribe();
    let id = clone(&core, "https://example.com/r.git", HOME, "r").await;
    let Ok(id) = id else { panic!("{id:?}") };
    let seen = events_of(&mut events, id).await;
    let Some(ProjectsEvent::CloneDone { error, .. }) = seen.last() else {
        panic!("{seen:?}");
    };
    assert_eq!(error.as_ref(), Some(&refused));
    assert!(projects.list().unwrap_or_default().is_empty());
}

#[tokio::test]
async fn a_clone_needs_an_address_an_absolute_folder_and_a_plain_name() {
    let (core, _forge, _projects) = fixture();
    let url = "https://github.com/o/r";
    for (url, parent, name) in [
        ("  ", HOME, "r"),
        (url, "relative/dir", "r"),
        (url, HOME, "a/b"),
        (url, HOME, ".."),
        (url, HOME, ""),
    ] {
        let started = clone(&core, url, parent, name).await;
        assert_eq!(started, Err(ErrorCode::BadRequest), "{url} {parent} {name}");
    }
    let long = format!("https://h.example/{}", "a".repeat(2048));
    assert_eq!(
        clone(&core, &long, HOME, "r").await,
        Err(ErrorCode::BadRequest)
    );
}

#[test]
fn a_phone_may_not_clone() {
    let clone = Request::Projects(ProjectsRequest::Clone {
        url: "https://github.com/o/r".into(),
        parent: HOME.into(),
        name: "r".into(),
    });
    let cancel = Request::Projects(ProjectsRequest::CloneCancel { id: CloneId(1) });
    assert!(!crate::companion::allows(&clone));
    assert!(!crate::companion::allows(&cancel));
}

/// The level `project`'s new tasks get, as clients read it.
async fn level_of(core: &Core, project: &str) -> Option<crate::protocol::policy::AccessLevel> {
    let get = serde_json::json!({"method": "policy.get", "params": {"project": project}});
    let request: Request = serde_json::from_value(get).unwrap_or_else(|e| panic!("{e}"));
    match core.handle(request).await {
        Ok(Response::Policy(crate::protocol::policy::PolicyResponse::Policy(p))) => p.new_tasks,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_cloned_project_asks_first_in_the_persons_app_and_trust_keeps_it() {
    use crate::protocol::policy::AccessLevel;
    let agent = Arc::new(crate::fakes::ScriptedAgent::new(Vec::new()));
    if let Ok(mut config) = agent.config.lock() {
        config.fingerprint = "f1".into();
    }
    let core = Core::builder("tauri")
        .projects(Arc::new(MemoryProjects::default()))
        .forge(Arc::new(MemoryForge::default()))
        .agents(agent)
        .build();
    let mut events = core.subscribe();
    let id = clone(&core, "https://github.com/o/r.git", HOME, "r").await;
    let Ok(id) = id else { panic!("{id:?}") };
    let seen = events_of(&mut events, id).await;
    let Some(ProjectsEvent::CloneDone {
        project: Some(project),
        ..
    }) = seen.last()
    else {
        panic!("{seen:?}");
    };
    // Without a sandbox, Ask first: a project the person adds gets Auto.
    assert_eq!(
        level_of(&core, &project.id.0).await,
        Some(AccessLevel::AskFirst)
    );
    // Trusting its Claude settings changes no level: the person picks one.
    let trust = serde_json::json!({"method": "projects.trust",
        "params": {"id": project.id.0, "trusted": true, "fingerprint": "f1"}});
    let request: Request = serde_json::from_value(trust).unwrap_or_else(|e| panic!("{e}"));
    assert!(core.handle(request).await.is_ok());
    assert_eq!(
        level_of(&core, &project.id.0).await,
        Some(AccessLevel::AskFirst)
    );
}
