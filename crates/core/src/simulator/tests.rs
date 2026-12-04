use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use crate::AgentInput;
use crate::fakes::{EchoTerminals, FakeSimulators, MemoryFs, MemoryProjects, ScriptedAgent, Step};
use crate::protocol::agents::SessionId;
use crate::protocol::projects::{ProjectId, ProjectsRequest, ProjectsResponse};
use crate::protocol::simulator::DeviceId;
use crate::protocol::simulator::{SimInput, SimulatorResponse, SimulatorStatus};
use crate::protocol::{ErrorCode, OkResponse, Request, Response};
use crate::services::{ToolCaller, ToolRole};
use crate::{Core, test_path};

const ROOT: &str = test_path!("/work/app");
/// A second project, `p2`, with the same files.
const OTHER: &str = test_path!("/work/other");
const IPHONE: &str = "A1B2C3D4-0000-4000-8000-000000000001";

async fn fixture(files: &[&str], sims: FakeSimulators) -> (Core, ProjectId, Arc<FakeSimulators>) {
    let (core, project, sims, _) = fixture_with_terminals(files, sims).await;
    (core, project, sims)
}

async fn fixture_with_terminals(
    files: &[&str],
    sims: FakeSimulators,
) -> (Core, ProjectId, Arc<FakeSimulators>, Arc<EchoTerminals>) {
    let terminals = Arc::new(EchoTerminals::default());
    let fs = Arc::new(MemoryFs::default());
    for path in files {
        fs.put(Path::new(ROOT), path, "");
        fs.put(Path::new(OTHER), path, "");
    }
    let sims = Arc::new(sims);
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs)
        .agents(Arc::new(ScriptedAgent::new(vec![
            vec![Step::Say("on it")];
            4
        ])))
        .simulators(sims.clone())
        .terminals(terminals.clone())
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    core.handle(Request::Projects(ProjectsRequest::Add {
        root: OTHER.into(),
    }))
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = added else {
        panic!("{added:?}");
    };
    (core, project.id, sims, terminals)
}

async fn call(core: &Core, value: serde_json::Value) -> Result<Response, ErrorCode> {
    let request: Request = serde_json::from_value(value).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await.map_err(|e| e.code)
}

async fn status(core: &Core, project: &ProjectId) -> SimulatorStatus {
    match call(
        core,
        json!({"method": "simulator.status", "params": {"project": project}}),
    )
    .await
    {
        Ok(Response::Simulator(SimulatorResponse::Status(s))) => s,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_mobile_project_on_a_mac_shows_the_tab() {
    for (files, mobile) in [
        (&["App.xcodeproj/project.pbxproj"][..], true),
        (&["App.xcworkspace/contents.xcworkspacedata"][..], true),
        (&["ios/Podfile", "package.json"][..], true),
        (&["pubspec.yaml"][..], true),
        // The app a folder or two below the top.
        (
            &["Equip/Equip.xcodeproj/project.pbxproj", "README.md"][..],
            true,
        ),
        (&["apps/mobile/pubspec.yaml"][..], true),
        (&["a/b/c/App.xcodeproj/x"][..], false),
        (&["node_modules/x/ios/Podfile"][..], false),
        (&[".hidden/App.xcodeproj/x"][..], false),
        (&["package.json", "src/main.ts"][..], false),
        // A file named like a folder is not a project.
        (&["ios"][..], false),
    ] {
        let (core, project, _) = fixture(files, FakeSimulators::mac()).await;
        assert_eq!(status(&core, &project).await.mobile, mobile, "{files:?}");
    }
}

#[tokio::test]
async fn without_xcode_nothing_shows_and_nothing_is_read() {
    let (core, project, _) = fixture(&["App.xcodeproj/x"], FakeSimulators::default()).await;
    let s = status(&core, &project).await;
    assert!(!s.found.available && !s.mobile);
    // A core with no simulator service answers the same, without an error.
    let bare = Core::new("test");
    let answer = call(&bare, json!({"method": "simulator.status", "params": {}})).await;
    assert!(
        matches!(answer, Ok(Response::Simulator(SimulatorResponse::Status(s))) if !s.found.available)
    );
}

#[tokio::test]
async fn boot_then_screen_and_input() {
    let (core, _, sims) = fixture(&[], FakeSimulators::mac()).await;
    let screen = json!({"method": "simulator.screen", "params": {"device": IPHONE}});
    assert_eq!(
        call(&core, screen.clone()).await.err(),
        Some(ErrorCode::Conflict)
    );
    let boot = call(
        &core,
        json!({"method": "simulator.boot", "params": {"device": IPHONE}}),
    )
    .await;
    assert_eq!(boot, Ok(Response::Ok(OkResponse::Ok)));
    assert!(matches!(
        call(&core, screen).await,
        Ok(Response::Simulator(SimulatorResponse::Screen(s))) if s.width == 9
    ));
    let tap = json!({"method": "simulator.input", "params": {"device": IPHONE, "input": {"kind": "tap", "x": 5000, "y": 2500}}});
    assert_eq!(call(&core, tap).await, Ok(Response::Ok(OkResponse::Ok)));
    let off = json!({"method": "simulator.input", "params": {"device": IPHONE, "input": {"kind": "tap", "x": 10001, "y": 0}}});
    assert_eq!(call(&core, off).await.err(), Some(ErrorCode::BadRequest));
    let inputs = sims
        .inputs
        .lock()
        .map(|i| i.iter().map(|(_, i)| i.clone()).collect::<Vec<_>>());
    assert_eq!(inputs.ok(), Some(vec![SimInput::Tap { x: 5000, y: 2500 }]));
    let window = json!({"method": "simulator.window", "params": {"device": IPHONE}});
    assert_eq!(
        call(&core, window.clone()).await,
        Ok(Response::Ok(OkResponse::Ok))
    );
    assert_eq!(sims.windows.lock().map(|w| w.len()).ok(), Some(1));
    let down = json!({"method": "simulator.shutdown", "params": {"device": IPHONE}});
    assert_eq!(call(&core, down).await, Ok(Response::Ok(OkResponse::Ok)));
    let screen = json!({"method": "simulator.screen", "params": {"device": IPHONE}});
    assert_eq!(call(&core, screen).await.err(), Some(ErrorCode::Conflict));
    assert_eq!(call(&core, window).await.err(), Some(ErrorCode::Conflict));
}

#[test]
fn a_device_id_that_is_not_a_uuid_is_refused_on_the_wire() {
    let bad = json!({"method": "simulator.boot", "params": {"device": "booted"}});
    assert!(serde_json::from_value::<Request>(bad).is_err());
}

/// An agent session of the project, `research` or one that may act.
async fn agent(core: &Core, research: bool) -> ToolCaller {
    agent_in(core, research, "p1").await
}

async fn agent_in(core: &Core, research: bool, project: &str) -> ToolCaller {
    let mode = if research { "research" } else { "direct" };
    let started = call(
        core,
        json!({"method": "agents.start", "params": {
        "project": project, "agent": "claude", "mode": mode, "prompt": "look"}}),
    )
    .await;
    let Ok(Response::Agents(crate::protocol::agents::AgentsResponse::Session(info))) = started
    else {
        panic!("{started:?}");
    };
    ToolCaller {
        session: SessionId(info.id.0),
        project: ProjectId(project.into()),
        role: ToolRole::Worker,
    }
}

fn iphone() -> DeviceId {
    DeviceId::parse(IPHONE).unwrap_or_else(|e| panic!("{e}"))
}

#[tokio::test]
async fn an_agent_taps_in_pixels_of_its_latest_screenshot() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    assert_eq!(
        core.simulator_list(&me).await.map(|f| f.devices.len()),
        Ok(1)
    );
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let tap = |x, y| AgentInput::Tap { x, y };
    let before = core.simulator_input(&me, &iphone(), tap(1, 1)).await;
    assert_eq!(before.map_err(|e| e.code), Err(ErrorCode::Conflict));
    let shot = core
        .simulator_screenshot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((shot.width, shot.height), (9, 19));
    core.simulator_input(&me, &iphone(), tap(9, 19))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let swipe = AgentInput::Swipe {
        from: (0, 19),
        to: (0, 0),
    };
    core.simulator_input(&me, &iphone(), swipe)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let off = core.simulator_input(&me, &iphone(), tap(10, 0)).await;
    assert_eq!(off.map_err(|e| e.code), Err(ErrorCode::BadRequest));
    let inputs: Vec<SimInput> = sims
        .inputs
        .lock()
        .map(|i| i.iter().map(|(_, i)| i.clone()).collect())
        .unwrap_or_default();
    assert_eq!(
        inputs,
        [
            SimInput::Tap {
                x: 10_000,
                y: 10_000
            },
            SimInput::Swipe {
                from_x: 0,
                from_y: 10_000,
                to_x: 0,
                to_y: 0
            },
        ]
    );
}

#[tokio::test]
async fn agents_reach_the_simulator_only_from_a_mobile_project() {
    let (core, _, _) = fixture(&["package.json"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    assert_eq!(
        core.simulator_list(&me).await.map_err(|e| e.code),
        Err(ErrorCode::Forbidden)
    );
    let shot = core.simulator_screenshot(&me, &iphone()).await;
    assert_eq!(shot.map_err(|e| e.code), Err(ErrorCode::Forbidden));
}

#[tokio::test]
async fn a_research_session_only_looks() {
    let (core, _, sims) = fixture(&["pubspec.yaml"], FakeSimulators::mac()).await;
    let me = agent(&core, true).await;
    assert!(core.simulator_list(&me).await.is_ok());
    let boot = core.simulator_boot(&me, &iphone()).await;
    assert_eq!(boot.map_err(|e| e.code), Err(ErrorCode::Forbidden));
    let home = core.simulator_input(&me, &iphone(), AgentInput::Home).await;
    assert_eq!(home.map_err(|e| e.code), Err(ErrorCode::Forbidden));
    assert!(sims.inputs.lock().is_ok_and(|i| i.is_empty()));
}

#[tokio::test]
async fn agents_reach_only_their_projects_simulator_one_at_a_time() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let ipad =
        DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000002").unwrap_or_else(|e| panic!("{e}"));
    if let Ok(mut found) = sims.found.lock() {
        let mut second = found.devices[0].clone();
        second.id = ipad.clone();
        second.name = "iPad".into();
        found.devices.push(second);
    }
    // The person starts the iPhone in p1's tab: p1's agents get it, p2's do not.
    let boot = json!({"method": "simulator.boot", "params": {"device": IPHONE, "project": "p1"}});
    assert_eq!(call(&core, boot).await, Ok(Response::Ok(OkResponse::Ok)));
    let (mine, theirs) = (
        agent(&core, false).await,
        agent_in(&core, false, "p2").await,
    );
    assert!(core.simulator_screenshot(&mine, &iphone()).await.is_ok());

    assert_eq!(
        code(core.simulator_screenshot(&theirs, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
    assert_eq!(
        code(core.simulator_boot(&theirs, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
    // p1 runs one simulator at a time; p2 may start its own.
    assert_eq!(
        code(core.simulator_boot(&mine, &ipad).await),
        Err(ErrorCode::Conflict)
    );
    assert_eq!(code(core.simulator_boot(&theirs, &ipad).await), Ok(()));
    assert_eq!(
        code(core.simulator_screenshot(&mine, &ipad).await),
        Err(ErrorCode::Forbidden)
    );
    // Each agent taps in its own screenshot's pixels.
    let other = ToolCaller {
        session: SessionId("someone-else".into()),
        ..mine.clone()
    };
    assert_eq!(
        code(core.on_screen(&other, &iphone(), (1, 1))),
        Err(ErrorCode::Conflict)
    );
    assert_eq!(code(core.on_screen(&mine, &iphone(), (1, 1))), Ok(()));
    // Shut down, it is nobody's.
    let down = json!({"method": "simulator.shutdown", "params": {"device": IPHONE}});
    assert_eq!(call(&core, down).await, Ok(Response::Ok(OkResponse::Ok)));
    assert_eq!(
        code(core.simulator_screenshot(&mine, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
}

fn code<T>(result: Result<T, crate::protocol::ProtocolError>) -> Result<(), ErrorCode> {
    result.map(drop).map_err(|e| e.code)
}

#[tokio::test]
async fn a_simulator_stopped_elsewhere_and_started_again_is_nobodys() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let boot = json!({"method": "simulator.boot", "params": {"device": IPHONE, "project": "p1"}});
    assert_eq!(call(&core, boot).await, Ok(Response::Ok(OkResponse::Ok)));
    let me = agent(&core, false).await;
    assert_eq!(
        code(core.simulator_screenshot(&me, &iphone()).await),
        Ok(())
    );
    // Shut down in Simulator.app and started again from Xcode.
    let flip = |booted| {
        if let Ok(mut found) = sims.found.lock() {
            found.devices[0].booted = booted;
        }
    };
    flip(false);
    assert_eq!(
        code(core.simulator_screenshot(&me, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
    flip(true);
    assert_eq!(
        code(core.simulator_screenshot(&me, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
}

#[tokio::test]
async fn a_planning_session_cannot_act() {
    let (core, _, _) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let started = call(&core, json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "look", "plan_first": true}}))
    .await;
    let Ok(Response::Agents(crate::protocol::agents::AgentsResponse::Session(info))) = started
    else {
        panic!("{started:?}");
    };
    assert!(info.planning, "the session plans");
    let me = ToolCaller {
        session: info.id.clone(),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    assert!(core.simulator_list(&me).await.is_ok());
    assert_eq!(
        code(core.simulator_boot(&me, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
}

/// The tab's Install AXe runs the person's Homebrew in a terminal they see.
#[tokio::test]
async fn install_axe_runs_brew_in_a_terminal_of_the_project() {
    let (core, project, _, terminals) = fixture_with_terminals(&[], FakeSimulators::mac()).await;
    let size = json!({"cols": 80, "rows": 24});
    let opened = call(
        &core,
        json!({"method": "simulator.install_axe", "params": {"project": project, "size": size}}),
    )
    .await;
    assert!(matches!(opened, Ok(Response::Terminals(_))), "{opened:?}");
    let commands = terminals
        .commands
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();
    let [(_, command)] = commands.as_slice() else {
        panic!("{commands:?}");
    };
    assert_eq!(command.args, ["install", "cameroncooke/axe/axe"]);
    assert_eq!(command.cwd, Path::new(ROOT));
    let unknown =
        json!({"method": "simulator.install_axe", "params": {"project": "nope", "size": size}});
    assert_eq!(call(&core, unknown).await.err(), Some(ErrorCode::NotFound));
}
