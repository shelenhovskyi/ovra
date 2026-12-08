use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use crate::AgentInput;
use crate::fakes::{FakeSimulators, MemoryFs, MemoryProjects, MemorySecrets, ScriptedAgent, Step};
use crate::protocol::agents::{SandboxNetwork, SandboxReport, SessionId};
use crate::protocol::permissions::PermissionsEvent;
use crate::protocol::projects::{ProjectId, ProjectsRequest, ProjectsResponse};
use crate::protocol::simulator::DeviceId;
use crate::protocol::simulator::{SimHeld, SimInput, SimUse, SimulatorResponse, SimulatorStatus};
use crate::protocol::{ErrorCode, Event, OkResponse, Request, Response};
use crate::services::{ToolCaller, ToolRole};
use crate::{Core, test_path};

const ROOT: &str = test_path!("/work/app");
/// A second project, `p2`, with the same files.
const OTHER: &str = test_path!("/work/other");
const IPHONE: &str = "A1B2C3D4-0000-4000-8000-000000000001";

async fn fixture(files: &[&str], sims: FakeSimulators) -> (Core, ProjectId, Arc<FakeSimulators>) {
    built(files, sims, None, None).await
}

/// With `network`, every agent runs in a sandbox with that network; with
/// `data`, Ovra's data folder is there.
async fn built(
    files: &[&str],
    sims: FakeSimulators,
    network: Option<SandboxNetwork>,
    data: Option<&Path>,
) -> (Core, ProjectId, Arc<FakeSimulators>) {
    let fs = Arc::new(MemoryFs::default());
    for path in files {
        fs.put(Path::new(ROOT), path, "");
        fs.put(Path::new(OTHER), path, "");
    }
    let sims = Arc::new(sims);
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs)
        .agents({
            let agent = ScriptedAgent::new(vec![vec![Step::Say("on it")]; 4]);
            *agent.sandbox.lock().unwrap_or_else(|e| e.into_inner()) =
                network.map(|network| SandboxReport {
                    name: "test".into(),
                    network,
                    gaps: Vec::new(),
                });
            Arc::new(agent)
        })
        .simulators(sims.clone())
        .secrets(Arc::new(MemorySecrets::default()));
    let core = match data {
        Some(dir) => core.data_dir(dir.to_path_buf()),
        None => core,
    }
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
    (core, project.id, sims)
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
    let screen = json!({"method": "simulator.frame", "params": {"device": IPHONE}});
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
        Ok(Response::Simulator(SimulatorResponse::Frame(s))) if s.width == 9 && s.seq == 0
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
    let screen = json!({"method": "simulator.frame", "params": {"device": IPHONE}});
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
    started(
        core,
        json!({"project": project, "agent": "claude", "mode": mode, "prompt": "look"}),
    )
    .await
}

async fn started(core: &Core, params: serde_json::Value) -> ToolCaller {
    let project = params["project"].as_str().unwrap_or_default().to_owned();
    let started = call(core, json!({"method": "agents.start", "params": params})).await;
    let Ok(Response::Agents(crate::protocol::agents::AgentsResponse::Session(info))) = started
    else {
        panic!("{started:?}");
    };
    ToolCaller {
        session: SessionId(info.id.0),
        project: ProjectId(project),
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
    let tap = |x, y| AgentInput::Tap { x, y, expect: None };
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
async fn agents_start_their_own_and_ask_before_using_a_running_one() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let ipad =
        DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000002").unwrap_or_else(|e| panic!("{e}"));
    if let Ok(mut found) = sims.found.lock() {
        let mut second = found.devices[0].clone();
        second.id = ipad.clone();
        second.name = "iPad".into();
        found.devices.push(second);
    }
    // The person starts the iPhone in p1's tab: p1's agents get it.
    let boot = json!({"method": "simulator.boot", "params": {"device": IPHONE, "project": "p1"}});
    assert_eq!(call(&core, boot).await, Ok(Response::Ok(OkResponse::Ok)));
    let (mine, theirs) = (
        agent(&core, false).await,
        agent_in(&core, false, "p2").await,
    );
    assert!(core.simulator_screenshot(&mine, &iphone()).await.is_ok());
    // p2's agent asks the person for the running iPhone; refused, it is not
    // asked again.
    let phone = iphone();
    let mut rx = core.subscribe();
    let (shot, asked) = tokio::join!(
        core.simulator_screenshot(&theirs, &phone),
        answer(&core, &mut rx, "UseSimulator", "deny", 1),
    );
    assert_eq!((code(shot), asked), (Err(ErrorCode::Forbidden), 1));
    assert_eq!(
        code(core.simulator_boot(&theirs, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
    // While the iPhone runs, p1's agent starts the iPad of its own.
    assert_eq!(code(core.simulator_boot(&mine, &ipad).await), Ok(()));
    let owners = |caller| {
        let core = core.clone();
        async move {
            let list = core.simulator_list(&caller).await;
            list.map(|l| {
                l.devices
                    .iter()
                    .map(|(_, o)| o.as_str())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|e| panic!("{e}"))
        }
    };
    assert_eq!(
        owners(mine.clone()).await,
        ["this_project", "this_projects_agents"]
    );
    assert_eq!(
        owners(theirs.clone()).await,
        ["someone_else", "someone_else"]
    );
    // p2 asks for the iPad, allowed: it is p2's now, and p1's agent asks
    // before it uses it again.
    let (shot, asked) = tokio::join!(
        core.simulator_screenshot(&theirs, &ipad),
        answer(&core, &mut rx, "UseSimulator", "allow", 1),
    );
    assert_eq!((code(shot), asked), (Ok(()), 1));
    // Only the agents' project that booted one shuts it down, and never the
    // person's.
    assert_eq!(
        code(core.simulator_shutdown(&theirs, &ipad).await),
        Err(ErrorCode::Forbidden)
    );
    assert_eq!(
        code(core.simulator_shutdown(&mine, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
    // Given to p2, the iPad is no longer p1's agents' to stop either.
    assert_eq!(
        code(core.simulator_shutdown(&mine, &ipad).await),
        Err(ErrorCode::Forbidden)
    );
    // A research session neither stops nor boots one.
    let reader = agent_in(&core, true, "p2").await;
    assert_eq!(
        code(core.simulator_shutdown(&reader, &ipad).await),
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
        Err(ErrorCode::Conflict)
    );
}

#[tokio::test]
async fn two_calls_wanting_one_running_simulator_ask_once() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    if let Ok(mut found) = sims.found.lock() {
        found.devices[0].booted = true;
    }
    let a = agent(&core, false).await;
    let phone = iphone();
    let mut rx = core.subscribe();
    let (one, two, asked) = tokio::join!(
        core.simulator_boot(&a, &phone),
        core.simulator_screenshot(&a, &phone),
        answer(&core, &mut rx, "UseSimulator", "allow", 1),
    );
    assert_eq!((code(one), code(two), asked), (Ok(()), Ok(()), 1));
    let more = std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|e| matches!(e, Event::Permissions(PermissionsEvent::Requested(_))))
        .count();
    assert_eq!(more, 0);
    // Let use, not booted by agents: none of them shuts it down.
    assert_eq!(
        code(core.simulator_shutdown(&a, &iphone()).await),
        Err(ErrorCode::Forbidden)
    );
}

#[tokio::test]
async fn at_auto_an_agent_uses_a_running_simulator_without_asking() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let ipad =
        DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000002").unwrap_or_else(|e| panic!("{e}"));
    if let Ok(mut found) = sims.found.lock() {
        let mut second = found.devices[0].clone();
        second.id = ipad.clone();
        second.name = "iPad".into();
        // Started outside Ovra: nobody's.
        second.booted = true;
        found.devices.push(second);
    }
    // The person started the iPhone in p1's tab.
    let boot = json!({"method": "simulator.boot", "params": {"device": IPHONE, "project": "p1"}});
    assert_eq!(call(&core, boot).await, Ok(Response::Ok(OkResponse::Ok)));
    let auto = started(
        &core,
        json!({"project": "p2", "agent": "claude", "mode": "direct", "prompt": "look",
            "access": "auto"}),
    )
    .await;
    let mut rx = core.subscribe();
    assert_eq!(
        code(core.simulator_screenshot(&auto, &iphone()).await),
        Ok(())
    );
    assert_eq!(code(core.simulator_screenshot(&auto, &ipad).await), Ok(()));
    let asked = std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|e| matches!(e, Event::Permissions(PermissionsEvent::Requested(_))))
        .count();
    assert_eq!(asked, 0);
    // The iPhone stays p1's: its agents use it unasked as before. The
    // iPad, nobody's, became p2's.
    let mine = agent(&core, false).await;
    assert_eq!(
        code(core.simulator_screenshot(&mine, &iphone()).await),
        Ok(())
    );
    let owners = core
        .simulator_list(&auto)
        .await
        .map(|l| {
            l.devices
                .iter()
                .map(|(_, o)| o.as_str())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(owners, ["someone_else", "this_project"]);
    // Below Auto it still asks (a research session: p2's folder session
    // may still run).
    let edits = started(
        &core,
        json!({"project": "p2", "agent": "claude", "mode": "research", "prompt": "look",
            "access": "edit_files"}),
    )
    .await;
    let phone = iphone();
    let (shot, asked) = tokio::join!(
        core.simulator_screenshot(&edits, &phone),
        answer(&core, &mut rx, "UseSimulator", "deny", 1),
    );
    assert_eq!((code(shot), asked), (Err(ErrorCode::Forbidden), 1));
}

#[tokio::test]
async fn status_says_which_session_used_a_simulator_and_whose_the_others_are() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let ipad =
        DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000002").unwrap_or_else(|e| panic!("{e}"));
    if let Ok(mut found) = sims.found.lock() {
        let mut second = found.devices[0].clone();
        second.id = ipad.clone();
        second.name = "iPad".into();
        second.booted = true;
        found.devices.push(second);
    }
    // p2's tab started the iPhone; a p1 agent at Auto uses the iPad.
    let boot = json!({"method": "simulator.boot", "params": {"device": IPHONE, "project": "p2"}});
    assert_eq!(call(&core, boot).await, Ok(Response::Ok(OkResponse::Ok)));
    let me = started(
        &core,
        json!({"project": "p1", "agent": "claude", "mode": "direct", "prompt": "look",
            "access": "auto"}),
    )
    .await;
    assert_eq!(code(core.simulator_screenshot(&me, &ipad).await), Ok(()));
    let p1 = status(&core, &ProjectId("p1".into())).await;
    assert_eq!(
        p1.uses,
        [SimUse {
            device: ipad.clone(),
            session: Some(me.session.clone()),
        }]
    );
    assert_eq!(
        p1.elsewhere,
        [SimHeld {
            device: iphone(),
            project: ProjectId("p2".into()),
        }]
    );
    let p2 = status(&core, &ProjectId("p2".into())).await;
    assert_eq!(
        p2.uses,
        [SimUse {
            device: iphone(),
            session: None,
        }]
    );
    assert_eq!(p2.elsewhere.len(), 1);
    // A stopped simulator is nobody's use any more.
    if let Ok(mut found) = sims.found.lock() {
        found.devices[1].booted = false;
    }
    assert!(status(&core, &ProjectId("p1".into())).await.uses.is_empty());
}

#[tokio::test]
async fn the_persons_deny_stays_final_after_a_raise_to_auto() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    if let Ok(mut found) = sims.found.lock() {
        found.devices[0].booted = true;
    }
    let me = started(
        &core,
        json!({"project": "p1", "agent": "claude", "mode": "direct", "prompt": "look",
            "access": "edit_files"}),
    )
    .await;
    let mut rx = core.subscribe();
    let phone = iphone();
    let (shot, asked) = tokio::join!(
        core.simulator_screenshot(&me, &phone),
        answer(&core, &mut rx, "UseSimulator", "deny", 1),
    );
    assert_eq!((code(shot), asked), (Err(ErrorCode::Forbidden), 1));
    let raise = json!({"method": "agents.set_access", "params": {
        "session": me.session.0, "level": "auto"}});
    assert!(call(&core, raise).await.is_ok());
    assert_eq!(
        code(core.simulator_screenshot(&me, &phone).await),
        Err(ErrorCode::Forbidden)
    );
    let again = std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|e| matches!(e, Event::Permissions(PermissionsEvent::Requested(_))))
        .count();
    assert_eq!(again, 0);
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
        Err(ErrorCode::Conflict)
    );
    flip(true);
    let phone = iphone();
    let mut rx = core.subscribe();
    let (shot, asked) = tokio::join!(
        core.simulator_screenshot(&me, &phone),
        answer(&core, &mut rx, "UseSimulator", "deny", 1),
    );
    assert_eq!((code(shot), asked), (Err(ErrorCode::Forbidden), 1));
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

/// Install AXe answers once AXe works: the next status says taps work.
#[tokio::test]
async fn install_axe_answers_when_taps_work() {
    let sims = FakeSimulators::mac();
    if let Ok(mut found) = sims.found.lock() {
        found.touch = false;
    }
    let (core, project, _) = fixture(&[], sims).await;
    assert!(!status(&core, &project).await.found.touch);
    let installed = call(
        &core,
        json!({"method": "simulator.install_axe", "params": {}}),
    )
    .await;
    assert_eq!(installed, Ok(Response::Ok(OkResponse::Ok)));
    assert!(status(&core, &project).await.found.touch);
}

#[tokio::test]
async fn an_agent_installs_and_launches_only_a_build_from_its_own_work_dir() {
    let files = ["App.xcodeproj/x", "build/App.app/Info.plist"];
    let (core, _, sims) = fixture(&files, FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    // Not before its project's simulator runs.
    let early = core
        .simulator_install(&me, &iphone(), "build/App.app")
        .await;
    assert_eq!(code(early), Err(ErrorCode::Conflict));
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    core.simulator_install(&me, &iphone(), "build/App.app")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    for (app, refused) in [
        ("../other/build/App.app", ErrorCode::Forbidden),
        ("/Applications/Safari.app", ErrorCode::Forbidden),
        ("build/App.app/Info.plist", ErrorCode::BadRequest),
        ("build/Missing.app", ErrorCode::NotFound),
    ] {
        let tried = core.simulator_install(&me, &iphone(), app).await;
        assert_eq!(code(tried), Err(refused), "{app}");
    }
    core.simulator_launch(&me, &iphone(), "com.example.app")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    for bundle in ["", "-x", "com.example app", "com.example;rm"] {
        let tried = core.simulator_launch(&me, &iphone(), bundle).await;
        assert_eq!(code(tried), Err(ErrorCode::BadRequest), "{bundle}");
    }
    let apps: Vec<String> = sims
        .apps
        .lock()
        .map(|a| a.iter().map(|(_, a)| a.clone()).collect())
        .unwrap_or_default();
    let path = Path::new(ROOT).join("build/App.app");
    assert_eq!(
        apps,
        [
            format!("install {}", path.display()),
            "launch com.example.app".to_owned()
        ]
    );
    // A research session only looks.
    let reader = agent(&core, true).await;
    let looked = core
        .simulator_launch(&reader, &iphone(), "com.example.app")
        .await;
    assert_eq!(code(looked), Err(ErrorCode::Forbidden));
}

async fn password(core: &Core, name: &str, value: &str) {
    let set = call(
        core,
        json!({"method": "secrets.set", "params": {"project": "p1", "secret": {
            "name": name, "host": "", "header": "", "simulator": true}, "value": value}}),
    )
    .await;
    assert!(set.is_ok(), "{set:?}");
}

async fn key_rule(core: &Core, action: &str) {
    let rules = if action == "ask" {
        json!([])
    } else {
        json!([{"tool": "UseKey", "match": "tester", "action": action}])
    };
    let set = call(
        core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": rules}}}),
    )
    .await;
    assert!(set.is_ok(), "{set:?}");
}

#[tokio::test]
async fn ovra_types_a_kept_password_only_into_a_password_field_once_allowed() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    core.simulator_screenshot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let phone = iphone();
    let typed = |name| core.simulator_type_password(&me, &phone, name, (9, 19));
    // None kept yet: the error says where the person adds one.
    let none = typed(None).await;
    assert!(
        none.as_ref().is_err_and(|e| e.message.contains("Settings")),
        "{none:?}"
    );
    password(&core, "tester", "hunter2").await;
    password(&core, "admin", "s3cret").await;
    // Two kept: the agent names one, and the error names them, never values.
    let which = typed(None).await.map_err(|e| e.message);
    assert_eq!(
        which,
        Err("name one of this project's simulator passwords: admin, tester".into())
    );
    key_rule(&core, "deny").await;
    assert_eq!(code(typed(Some("tester")).await), Err(ErrorCode::Forbidden));
    key_rule(&core, "ask").await;
    *sims
        .no_password_field
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = true;
    // The person is asked once for the task; no password field, nothing typed.
    let mut rx = core.subscribe();
    let person = async {
        let request = loop {
            if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await {
                break *r;
            }
        };
        assert_eq!(
            request.title.as_deref(),
            Some("Type your tester password into the simulator")
        );
        let answered = call(
            &core,
            json!({"method": "permissions.answer", "params": {
                "id": request.id, "decision": "allow", "always": false}}),
        )
        .await;
        assert!(answered.is_ok(), "{answered:?}");
    };
    let (tried, ()) = tokio::join!(typed(Some("tester")), person);
    assert_eq!(code(tried), Err(ErrorCode::Conflict));
    *sims
        .no_password_field
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = false;
    typed(Some("tester"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let passwords = sims
        .passwords
        .lock()
        .map(|p| {
            p.iter()
                .map(|(_, at, v)| (*at, v.clone()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    assert_eq!(passwords, [((10_000, 10_000), "hunter2".to_owned())]);
    // Off the screenshot, or from a research session: refused.
    let off = core
        .simulator_type_password(&me, &iphone(), Some("tester"), (10, 19))
        .await;
    assert_eq!(code(off), Err(ErrorCode::BadRequest));
    let reader = agent(&core, true).await;
    let looked = core
        .simulator_type_password(&reader, &iphone(), Some("tester"), (1, 1))
        .await;
    assert_eq!(code(looked), Err(ErrorCode::Forbidden));
}

#[tokio::test]
async fn a_sandboxed_agent_runs_its_build_only_once_the_person_allows_it() {
    let files = ["App.xcodeproj/x", "build/App.app/Info.plist"];
    let (core, _, sims) = built(
        &files,
        FakeSimulators::mac(),
        Some(SandboxNetwork::Proxy),
        None,
    )
    .await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let rx = core.subscribe();
    let person = |decision: &'static str| {
        let core = core.clone();
        let mut rx = rx.resubscribe();
        async move {
            let request = loop {
                if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await {
                    break *r;
                }
            };
            assert_eq!(request.tool, "RunBuild");
            let answered = call(
                &core,
                json!({"method": "permissions.answer", "params": {
                    "id": request.id, "decision": decision, "always": false}}),
            )
            .await;
            assert!(answered.is_ok(), "{answered:?}");
        }
    };
    let phone = iphone();
    let install = || core.simulator_install(&me, &phone, "build/App.app");
    let (denied, ()) = tokio::join!(install(), person("deny"));
    assert_eq!(code(denied), Err(ErrorCode::Forbidden));
    let (allowed, ()) = tokio::join!(install(), person("allow"));
    assert_eq!(code(allowed), Ok(()));
    // Once allowed, the session asks no more.
    assert_eq!(code(install().await), Ok(()));
    assert_eq!(
        code(core.simulator_launch(&me, &phone, "com.example.app").await),
        Ok(())
    );
    let apps = sims.apps.lock().map(|a| a.len()).unwrap_or_default();
    assert_eq!(apps, 3);
}

#[tokio::test]
async fn a_sandbox_with_an_open_network_asks_too_and_launch_asks_first() {
    let files = ["App.xcodeproj/x"];
    let (core, _, _) = built(
        &files,
        FakeSimulators::mac(),
        Some(SandboxNetwork::Open),
        None,
    )
    .await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let mut rx = core.subscribe();
    let person = async {
        let request = loop {
            if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await {
                break *r;
            }
        };
        assert_eq!(request.tool, "RunBuild");
        let answered = call(
            &core,
            json!({"method": "permissions.answer", "params": {
                "id": request.id, "decision": "deny", "always": false}}),
        )
        .await;
        assert!(answered.is_ok(), "{answered:?}");
    };
    let phone = iphone();
    let (launched, ()) = tokio::join!(
        core.simulator_launch(&me, &phone, "com.example.app"),
        person
    );
    assert_eq!(code(launched), Err(ErrorCode::Forbidden));
}

#[tokio::test]
async fn an_agreed_launch_runs_without_asking_and_install_still_asks() {
    let files = ["App.xcodeproj/x", "build/App.app/Info.plist"];
    let (core, _, _) = built(
        &files,
        FakeSimulators::mac(),
        Some(SandboxNetwork::Proxy),
        None,
    )
    .await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let agree = call(
        &core,
        json!({"method": "agents.agree", "params": {"session": me.session.0,
            "item": {"key": "ovra_tool", "name": "simulator_launch"}}}),
    )
    .await;
    assert!(agree.is_ok(), "{agree:?}");
    let phone = iphone();
    assert_eq!(
        code(core.simulator_launch(&me, &phone, "com.example.app").await),
        Ok(())
    );
    // Only the tool agreed on: installing still asks.
    let mut rx = core.subscribe();
    let (installed, asked) = tokio::join!(
        core.simulator_install(&me, &phone, "build/App.app"),
        answer_runs(&core, &mut rx, "deny", 1)
    );
    assert_eq!((code(installed), asked), (Err(ErrorCode::Forbidden), 1));
}

/// Answers every `RunBuild` question with `decision`; how many came.
async fn answer_runs(
    core: &Core,
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    decision: &str,
    until: usize,
) -> usize {
    answer(core, rx, "RunBuild", decision, until).await
}

/// Answers every `tool` question with `decision`; how many came.
async fn answer(
    core: &Core,
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    tool: &str,
    decision: &str,
    until: usize,
) -> usize {
    let mut asked = 0;
    while asked < until {
        let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await else {
            continue;
        };
        assert_eq!(r.tool, tool);
        asked += 1;
        let answered = call(
            core,
            json!({"method": "permissions.answer", "params": {
                "id": r.id, "decision": decision, "always": false}}),
        )
        .await;
        assert!(answered.is_ok(), "{answered:?}");
    }
    asked
}

#[tokio::test]
async fn two_first_launches_at_once_ask_once() {
    let files = ["App.xcodeproj/x"];
    let (core, _, sims) = built(
        &files,
        FakeSimulators::mac(),
        Some(SandboxNetwork::Proxy),
        None,
    )
    .await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let mut rx = core.subscribe();
    let phone = iphone();
    let (a, b, asked) = tokio::join!(
        core.simulator_launch(&me, &phone, "com.example.app"),
        core.simulator_launch(&me, &phone, "com.example.app"),
        answer_runs(&core, &mut rx, "allow", 1),
    );
    assert_eq!((code(a), code(b), asked), (Ok(()), Ok(()), 1));
    let more = std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|e| matches!(e, Event::Permissions(PermissionsEvent::Requested(_))))
        .count();
    assert_eq!(more, 0);
    assert_eq!(sims.apps.lock().map(|a| a.len()).unwrap_or_default(), 2);
}

#[tokio::test]
async fn a_session_whose_sandbox_is_not_reported_yet_asks() {
    let (core, _, _) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // A new run: its process has not said how it runs yet.
    core.sessions()
        .find(&me.session, |s| s.restart())
        .unwrap_or_else(|e| panic!("{e}"));
    let mut rx = core.subscribe();
    let phone = iphone();
    let (launched, asked) = tokio::join!(
        core.simulator_launch(&me, &phone, "com.example.app"),
        answer_runs(&core, &mut rx, "deny", 1),
    );
    assert_eq!((code(launched), asked), (Err(ErrorCode::Forbidden), 1));
}

mod follow;
mod guards;
mod look;
mod profile;
mod xcode;
