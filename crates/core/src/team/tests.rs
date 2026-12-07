use std::path::Path;
use std::sync::Arc;

use crate::fakes::{MemoryFs, MemoryProjects, ScriptedAgent};
use crate::protocol::agents::{AgentKind, AgentModel, ConfigItem, ConfigKind, ProjectAgentConfig};
use crate::protocol::levels::AgentEffort;
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::{ProjectId, ProjectsRequest, ProjectsResponse};
use crate::protocol::team::{
    Computer, Does, Exception, Pace, Place, Setup, Steps, TeamRequest, TeamResponse, Template,
};
use crate::protocol::{ErrorCode, Request, Response};
use crate::{Core, test_path};

use super::file;

const ROOT: &str = test_path!("/work/a");

async fn fixture(files: &[(&str, &str)]) -> (Core, ProjectId, Arc<MemoryFs>) {
    fixture_with(files, Arc::new(ScriptedAgent::new(Vec::new()))).await
}

/// With `agent` answering what the project's settings are now.
async fn fixture_with(
    files: &[(&str, &str)],
    agent: Arc<ScriptedAgent>,
) -> (Core, ProjectId, Arc<MemoryFs>) {
    let fs = Arc::new(MemoryFs::default());
    for (path, text) in files {
        fs.put(Path::new(ROOT), path, text);
    }
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(agent)
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = added else {
        panic!("{added:?}");
    };
    (core, project.id, fs)
}

fn trust(core: &Core, project: &ProjectId) {
    core.project_store()
        .set_trusted(project, Some(ProjectAgentConfig::default()))
        .expect("ok");
}

async fn get(core: &Core, project: &ProjectId) -> Setup {
    match core
        .handle(Request::Team(TeamRequest::Get {
            project: project.clone(),
        }))
        .await
    {
        Ok(Response::Team(TeamResponse::Setup(setup))) => setup,
        other => panic!("{other:?}"),
    }
}

async fn send(core: &Core, request: TeamRequest) -> Result<(), ErrorCode> {
    core.handle(Request::Team(request))
        .await
        .map(drop)
        .map_err(|e| e.code)
}

/// The template `name` as `project`'s tasks use it.
async fn find(core: &Core, project: &ProjectId, name: &str) -> Result<Option<Template>, ()> {
    Ok(get(core, project)
        .await
        .templates
        .into_iter()
        .find(|t| t.problem.is_none() && t.template.name == name)
        .map(|t| t.template))
}

fn template(name: &str) -> Template {
    Template {
        name: name.into(),
        ..file::empty()
    }
}

const BUILDER: &str = "---\nagent: codex\ndoes: builds\nwhen: Code changes with tests\nfallback: claude\n---\n\nWrite a failing test first.\n";

#[test]
fn a_file_reads_back_as_written() {
    let written = Template {
        name: "planner".into(),
        agent: AgentKind::Claude,
        model: Some(AgentModel::Opus),
        effort: Some(AgentEffort::High),
        does: Does::Plans,
        access: Some(AccessLevel::EditFiles),
        when: "- Big: changes, \"quoted\"".into(),
        instructions: "Plan first.\n\n- then split".into(),
        skills: vec!["review".into(), "tests".into()],
        fallback: Some("claude".into()),
    };
    let text = file::render(&written);
    assert_eq!(file::parse("planner", &text).expect("ok"), written);
    insta::assert_snapshot!(text);
}

#[test]
fn a_claude_subagent_file_reads_as_a_template() {
    let text = "---\nname: reviewer\ndescription: Reviews a diff\ntools: Read, Grep\nmodel: sonnet\n---\nBe strict.\n";
    let read = file::parse("reviewer", text).expect("ok");
    assert_eq!(read.when, "Reviews a diff");
    assert_eq!(read.model, Some(AgentModel::Sonnet));
    assert_eq!(read.instructions, "Be strict.");
    assert!(file::parse("x", "---\nagent: copilot\n---\n").is_err());
}

#[test]
fn templates_are_checked() {
    let ok = super::checked;
    assert!(ok(template("Builder")).is_err(), "upper case");
    assert!(ok(template("-x")).is_err());
    assert!(ok(template(&"a".repeat(41))).is_err());
    let codex_opus = Template {
        agent: AgentKind::Codex,
        model: Some(AgentModel::Opus),
        ..template("x")
    };
    assert!(ok(codex_opus).is_err(), "only Claude picks a model");
    let gemini_plans = Template {
        agent: AgentKind::Gemini,
        does: Does::Plans,
        ..template("x")
    };
    assert!(ok(gemini_plans).is_err(), "only Claude plans for now");
    let own_fallback = Template {
        fallback: Some("x".into()),
        ..template("x")
    };
    assert!(ok(own_fallback).is_err());
    let two_lines = Template {
        when: "a\nb".into(),
        ..template("x")
    };
    assert!(ok(two_lines).is_err());
    let hidden = Template {
        when: "fix\u{202e}tests".into(),
        ..template("x")
    };
    assert_eq!(ok(hidden).expect("ok").when, "fixtests");
}

#[tokio::test]
async fn an_untrusted_projects_templates_are_listed_but_not_used() {
    let (core, project, _) = fixture(&[
        (".ovra/agents/builder.md", BUILDER),
        (".ovra/agents/Bad Name.md", "x"),
        (".ovra/agents/broken.md", "---\ndoes: dances\n---\n"),
        (".ovra/agents/notes.txt", "not a template"),
    ])
    .await;
    let setup = get(&core, &project).await;
    let names: Vec<_> = setup
        .templates
        .iter()
        .map(|t| t.template.name.as_str())
        .collect();
    assert_eq!(names, ["Bad Name", "broken", "builder"]);
    assert!(setup.templates.iter().all(|t| t.problem.is_some()));
    assert!(
        find(&core, &project, "builder")
            .await
            .expect("ok")
            .is_none()
    );

    trust(&core, &project);
    let setup = get(&core, &project).await;
    let builder = setup
        .templates
        .iter()
        .find(|t| t.template.name == "builder")
        .expect("ok");
    assert_eq!(builder.problem, None);
    assert_eq!(builder.place, Place::Project);
    assert_eq!(builder.template.agent, AgentKind::Codex);
    assert_eq!(builder.template.instructions, "Write a failing test first.");
    let broken = setup
        .templates
        .iter()
        .find(|t| t.template.name == "broken")
        .expect("ok");
    assert!(broken.problem.as_deref().expect("ok").contains("dances"));
}

#[tokio::test]
async fn the_projects_template_wins_over_the_persons() {
    let (core, project, fs) = fixture(&[(".ovra/agents/builder.md", BUILDER)]).await;
    trust(&core, &project);
    let mine = Template {
        when: "Mine".into(),
        ..template("builder")
    };
    for (place, template) in [
        (Place::Personal, mine),
        (Place::Personal, template("checker")),
    ] {
        send(
            &core,
            TeamRequest::SaveTemplate {
                project: project.clone(),
                place,
                template,
            },
        )
        .await
        .expect("ok");
    }
    let found = find(&core, &project, "builder")
        .await
        .expect("ok")
        .expect("ok");
    assert_eq!(found.agent, AgentKind::Codex);
    assert!(
        find(&core, &project, "checker")
            .await
            .expect("ok")
            .is_some()
    );
    let setup = get(&core, &project).await;
    let shadowed = setup
        .templates
        .iter()
        .find(|t| t.place == Place::Personal && t.template.name == "builder")
        .expect("ok");
    assert!(shadowed.problem.is_some());

    // Removing the project's file brings the person's back.
    send(
        &core,
        TeamRequest::RemoveTemplate {
            project: project.clone(),
            place: Place::Project,
            name: "builder".into(),
        },
    )
    .await
    .expect("ok");
    assert_eq!(fs.trashed.lock().expect("ok").len(), 1);
    let found = find(&core, &project, "builder")
        .await
        .expect("ok")
        .expect("ok");
    assert_eq!(found.when, "Mine");
}

#[tokio::test]
async fn a_project_template_is_written_to_its_file() {
    let (core, project, _) = fixture(&[]).await;
    trust(&core, &project);
    let builder = Template {
        agent: AgentKind::Codex,
        when: "Code".into(),
        ..template("builder")
    };
    for _ in 0..2 {
        send(
            &core,
            TeamRequest::SaveTemplate {
                project: project.clone(),
                place: Place::Project,
                template: builder.clone(),
            },
        )
        .await
        .expect("ok");
    }
    let rel = crate::path::RelPath::parse(".ovra/agents/builder.md").expect("ok");
    let read = core
        .fs_service()
        .read_file(ROOT.into(), rel)
        .await
        .expect("ok");
    let crate::protocol::fs::FileBody::Text { text } = read.body else {
        panic!()
    };
    assert!(text.starts_with("---\nagent: codex\n"), "{text}");
    assert_eq!(
        find(&core, &project, "builder").await.expect("ok"),
        Some(builder)
    );
}

#[tokio::test]
async fn steps_pace_and_computer_are_kept() {
    let (core, project, _) = fixture(&[]).await;
    let steps = Steps {
        plans: Some("planner".into()),
        parts: Some("builder".into()),
        exceptions: vec![Exception {
            when: " UI work ".into(),
            template: "designer".into(),
        }],
        checks: None,
    };
    send(
        &core,
        TeamRequest::SetSteps {
            project: project.clone(),
            steps: steps.clone(),
        },
    )
    .await
    .expect("ok");
    send(
        &core,
        TeamRequest::SetPace {
            project: project.clone(),
            pace: Pace::Max,
        },
    )
    .await
    .expect("ok");
    send(
        &core,
        TeamRequest::SetComputer {
            computer: Computer::Light,
        },
    )
    .await
    .expect("ok");
    let setup = get(&core, &project).await;
    assert_eq!(setup.steps.exceptions[0].when, "UI work");
    assert_eq!(setup.pace, Pace::Max);
    assert_eq!(setup.computer, Computer::Light);

    send(
        &core,
        TeamRequest::SetSteps {
            project: project.clone(),
            steps: Steps::default(),
        },
    )
    .await
    .expect("ok");
    send(
        &core,
        TeamRequest::SetPace {
            project: project.clone(),
            pace: Pace::Standard,
        },
    )
    .await
    .expect("ok");
    let settings = core.project_store().agent_settings().expect("ok");
    assert!(settings.team.is_empty() && settings.pace.is_empty());

    let too_many = Steps {
        exceptions: vec![
            Exception {
                when: "x".into(),
                template: "y".into()
            };
            9
        ],
        ..Steps::default()
    };
    assert_eq!(
        send(
            &core,
            TeamRequest::SetSteps {
                project: project.clone(),
                steps: too_many
            }
        )
        .await,
        Err(ErrorCode::BadRequest)
    );
    assert_eq!(
        send(
            &core,
            TeamRequest::SetPace {
                project: ProjectId("nope".into()),
                pace: Pace::Max
            }
        )
        .await,
        Err(ErrorCode::NotFound)
    );
}

#[tokio::test]
async fn a_template_changed_since_the_person_trusted_the_project_is_not_used() {
    let agent = Arc::new(ScriptedAgent::new(Vec::new()));
    let (core, project, _) =
        fixture_with(&[(".ovra/agents/builder.md", BUILDER)], agent.clone()).await;
    trust(&core, &project);
    assert!(
        find(&core, &project, "builder")
            .await
            .expect("ok")
            .is_some()
    );
    // A pulled commit changes the folder: its settings no longer match.
    agent.config.lock().expect("ok").fingerprint = "changed".into();
    let setup = get(&core, &project).await;
    let builder = &setup.templates[0];
    assert_eq!(builder.template.name, "builder");
    assert!(builder.problem.as_deref().expect("ok").contains("changed"));
    assert!(
        find(&core, &project, "builder")
            .await
            .expect("ok")
            .is_none()
    );
}

#[tokio::test]
async fn the_persons_own_template_edit_keeps_the_project_trusted() {
    let (core, project, _) = fixture(&[]).await;
    // Trusted as the runtime sees it now (same fingerprint); the item
    // marks the record the person made then.
    let then = ProjectAgentConfig {
        items: vec![ConfigItem {
            path: ".ovra/agents".into(),
            kind: ConfigKind::Agents,
            entries: Vec::new(),
        }],
        ..ProjectAgentConfig::default()
    };
    core.project_store()
        .set_trusted(&project, Some(then))
        .expect("ok");
    send(
        &core,
        TeamRequest::SaveTemplate {
            project: project.clone(),
            place: Place::Project,
            template: template("builder"),
        },
    )
    .await
    .expect("ok");
    // Trust now records what the folder holds after the person's edit.
    let trusted = core.project_store().trusted_config(&project).expect("ok");
    assert_eq!(trusted, Some(ProjectAgentConfig::default()));
    assert!(
        find(&core, &project, "builder")
            .await
            .expect("ok")
            .is_some()
    );
}

#[test]
fn a_template_that_plans_has_no_access_of_its_own() {
    let planner = Template {
        does: Does::Plans,
        access: Some(AccessLevel::EditFiles),
        ..template("planner")
    };
    let err = super::checked(planner).expect_err("refused");
    assert!(err.message.contains("access"), "{}", err.message);
}

#[tokio::test]
async fn saving_a_template_never_trusts_a_project_that_was_not() {
    let agent = Arc::new(ScriptedAgent::new(Vec::new()));
    let (core, project, _) = fixture_with(&[], agent.clone()).await;
    let save = |project: ProjectId| TeamRequest::SaveTemplate {
        project,
        place: Place::Project,
        template: template("builder"),
    };
    // Untrusted: it stays so.
    send(&core, save(project.clone())).await.expect("ok");
    assert_eq!(
        core.project_store().trusted_config(&project).expect("ok"),
        None
    );
    // Trusted, then changed by a pull: the old record stands.
    trust(&core, &project);
    agent.config.lock().expect("ok").fingerprint = "pulled".into();
    send(&core, save(project.clone())).await.expect("ok");
    send(
        &core,
        TeamRequest::RemoveTemplate {
            project: project.clone(),
            place: Place::Project,
            name: "builder".into(),
        },
    )
    .await
    .expect("ok");
    assert_eq!(
        core.project_store().trusted_config(&project).expect("ok"),
        Some(ProjectAgentConfig::default())
    );
}

#[tokio::test]
async fn parts_in_the_cloud_are_on_only_for_a_project_on_github() {
    let forge = Arc::new(crate::fakes::MemoryForge::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .forge(forge.clone())
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = added else {
        panic!("{added:?}");
    };
    let project = project.id;
    let set = |on| TeamRequest::SetCloud {
        project: project.clone(),
        on,
    };
    assert!(!get(&core, &project).await.cloud, "off by default");
    send(&core, set(true)).await.expect("ok");
    assert!(get(&core, &project).await.cloud);
    send(&core, set(false)).await.expect("ok");
    assert!(!get(&core, &project).await.cloud);

    forge.gh.lock().expect("lock").host = Some("gitlab.com".into());
    assert_eq!(send(&core, set(true)).await, Err(ErrorCode::Conflict));
    assert!(!get(&core, &project).await.cloud);
    // Turning it off never asks where the project lives.
    send(&core, set(false)).await.expect("ok");
}

#[test]
fn a_cloud_template_only_builds() {
    let cloud = |does| Template {
        agent: AgentKind::ClaudeCloud,
        does,
        ..template("x")
    };
    assert!(super::checked(cloud(Does::Builds)).is_ok());
    for does in [Does::Plans, Does::Checks, Does::Researches] {
        assert!(super::checked(cloud(does)).is_err(), "{does:?}");
    }
}

#[tokio::test]
async fn more_settings_are_kept_per_project_and_checked() {
    use crate::protocol::team::{AfterKeep, More, QuietHours};
    let (core, project, _) = fixture(&[]).await;
    let more = More {
        leave_for_me: Some(20),
        check_in_after: Some(2),
        done_means: vec!["  The tests pass ".into(), String::new()],
        after_keep: AfterKeep::Commit,
        model: Some(AgentModel::Opus),
        at_limit: Some("builder".into()),
        ..More::default()
    };
    let set = |more: More| TeamRequest::SetMore {
        project: project.clone(),
        more,
    };
    assert_eq!(send(&core, set(more.clone())).await, Ok(()));
    let kept = get(&core, &project).await.more;
    // Lines are trimmed and empty ones dropped.
    assert_eq!(kept.done_means, vec!["The tests pass".to_owned()]);
    assert_eq!(kept.after_keep, AfterKeep::Commit);
    assert_eq!(kept.model, Some(AgentModel::Opus));

    for wrong in [
        More {
            leave_for_me: Some(50),
            ..More::default()
        },
        More {
            check_in_after: Some(3),
            ..More::default()
        },
        More {
            done_means: vec!["a\nb".into()],
            ..More::default()
        },
        More {
            model: Some(AgentModel::Haiku),
            ..More::default()
        },
        More {
            at_limit: Some("../x".into()),
            ..More::default()
        },
        More {
            time_zone: Some("Mars/Base".into()),
            ..More::default()
        },
        // Quiet hours need a time zone, and two times apart.
        More {
            quiet: Some(QuietHours {
                from: "22:00".into(),
                to: "08:00".into(),
            }),
            ..More::default()
        },
        More {
            quiet: Some(QuietHours {
                from: "22:00".into(),
                to: "22:00".into(),
            }),
            time_zone: Some("Europe/Kyiv".into()),
            ..More::default()
        },
        More {
            quiet: Some(QuietHours {
                from: "9pm".into(),
                to: "08:00".into(),
            }),
            time_zone: Some("Europe/Kyiv".into()),
            ..More::default()
        },
    ] {
        assert_eq!(send(&core, set(wrong)).await, Err(ErrorCode::BadRequest));
    }
    // The defaults are not kept at all.
    assert_eq!(send(&core, set(More::default())).await, Ok(()));
    assert!(get(&core, &project).await.more.is_default());
    let settings = core.project_store().agent_settings().expect("settings");
    assert!(settings.more.is_empty());
}
