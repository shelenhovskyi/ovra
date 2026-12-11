//! Logs, crash reports, the screen's elements and settings for agents and
//! the Simulator tab.

use serde_json::json;

use super::{agent, call, code, fixture, iphone};
use crate::fakes::FakeSimulators;
use crate::protocol::simulator::{
    SimCrash, SimLogLine, SimLogQuery, SimPrivacyAction, SimPrivacyService, SimSetting,
    SimulatorResponse,
};
use crate::protocol::{ErrorCode, Response};

fn line(message: &str) -> SimLogLine {
    SimLogLine {
        time: "18:00:00.000".into(),
        level: "default".into(),
        process: "Demo".into(),
        message: message.into(),
    }
}

#[tokio::test]
async fn logs_keep_the_latest_lines_matching_grep() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, true).await;
    core.simulator_list(&me)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // Not running: nothing to read.
    let early = core
        .simulator_logs(&me, &iphone(), &SimLogQuery::default())
        .await;
    assert_eq!(code(early), Err(ErrorCode::Conflict));
    call(
        &core,
        json!({"method": "simulator.boot", "params": {"device": super::IPHONE, "project": "p1"}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    {
        let mut logs = sims.logs.lock().unwrap_or_else(|e| e.into_inner());
        *logs = (0..400).map(|i| line(&format!("tick {i}"))).collect();
        logs.push(line(&format!("LOGIN failed {}", "x".repeat(600))));
    }
    // A research session reads logs.
    let all = core
        .simulator_logs(&me, &iphone(), &SimLogQuery::default())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((all.lines.len(), all.dropped), (300, 101));
    assert_eq!(all.lines[0].message, "tick 101");
    let login = all.lines.last().map(|l| l.message.chars().count());
    assert_eq!(login, Some(501), "a long message is cut");
    let query = SimLogQuery {
        grep: Some("login".into()),
        ..SimLogQuery::default()
    };
    let found = core
        .simulator_logs(&me, &iphone(), &query)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((found.lines.len(), found.dropped), (1, 0));
    let bad = SimLogQuery {
        bundle: Some("--all".into()),
        ..SimLogQuery::default()
    };
    assert_eq!(
        code(core.simulator_logs(&me, &iphone(), &bad).await),
        Err(ErrorCode::BadRequest)
    );
    // The app and the processes asked for reach the service as asked.
    let one = SimLogQuery {
        bundle: Some("com.example.demo".into()),
        all_processes: true,
        ..SimLogQuery::default()
    };
    core.simulator_logs(&me, &iphone(), &one)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let asked = sims.log_queries.lock().ok().and_then(|q| q.last().cloned());
    assert_eq!(asked, Some(one));
}

#[tokio::test]
async fn crashes_keep_the_latest_five_with_short_stacks() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let crash = |n: usize| SimCrash {
        id: format!("Demo-{n}.ips"),
        time: "2026-12-06 18:00:01.00 +0000".into(),
        app: "Demo".into(),
        bundle: Some("com.example.demo".into()),
        exception: "EXC_BREAKPOINT (SIGTRAP)".into(),
        reason: Some("Fatal error: Index out of range".into()),
        frames: (0..40).map(|f| format!("Demo frame {f}")).collect(),
    };
    *sims.crashes.lock().unwrap_or_else(|e| e.into_inner()) = (0..8).map(crash).collect();
    let tab = call(
        &core,
        json!({"method": "simulator.crashes", "params": {"device": super::IPHONE}}),
    )
    .await;
    let Ok(Response::Simulator(SimulatorResponse::Crashes(found))) = tab else {
        panic!("{tab:?}");
    };
    assert_eq!(found.crashes.len(), 5);
    assert!(found.crashes.iter().all(|c| c.frames.len() == 20));
    let wide = call(
        &core,
        json!({"method": "simulator.crashes", "params": {"device": super::IPHONE, "seconds": 0}}),
    )
    .await;
    assert_eq!(wide.err(), Some(ErrorCode::BadRequest));
    let me = agent(&core, true).await;
    core.simulator_boot(&agent(&core, false).await, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let read = core.simulator_crashes(&me, &iphone(), 3600).await;
    assert_eq!(read.map(|c| c.crashes.len()), Ok(5));
}

#[tokio::test]
async fn elements_are_in_pixels_of_the_latest_screenshot_with_an_audit() {
    let (core, _, _) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // No screenshot yet: one is taken, 9 by 19 pixels of a 300 by 600 point
    // screen; then a tap at an element's middle lands.
    let tree = core
        .simulator_ui(&me, &iphone(), Some("sign"), false, None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(tree.elements.len(), 1);
    assert_eq!(tree.left_out, 3);
    let sign_in = &tree.elements[0];
    assert_eq!(
        (sign_in.element.label.as_str(), sign_in.x, sign_in.y),
        ("Sign in", 5, 17)
    );
    assert!(tree.findings.is_none());
    let tap = crate::AgentInput::Tap {
        x: sign_in.x,
        y: sign_in.y,
        expect: None,
    };
    core.simulator_input(&me, &iphone(), tap)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let audit = core
        .simulator_ui(&me, &iphone(), None, true, None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let problems: Vec<String> = audit
        .findings
        .unwrap_or_default()
        .iter()
        .map(|f| format!("{} {:?}: {}", f.kind, f.label, f.problem))
        .collect();
    assert_eq!(
        problems,
        [
            "Button \"\": no label",
            "Button \"\": smaller than 44 pt (20 x 20)",
            "StaticText \"Welcome back to the…\": text may be cut off",
        ]
    );
}

#[tokio::test]
async fn settings_change_only_for_a_session_that_acts() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let dark = SimSetting::Appearance { dark: true };
    core.simulator_set(&me, &iphone(), &dark)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let file = SimSetting::OpenUrl {
        url: "file:///etc/hosts".into(),
    };
    assert_eq!(
        code(core.simulator_set(&me, &iphone(), &file).await),
        Err(ErrorCode::BadRequest)
    );
    let research = agent(&core, true).await;
    let grant = SimSetting::Privacy {
        action: SimPrivacyAction::Grant,
        service: SimPrivacyService::Photos,
        bundle: "com.example.demo".into(),
    };
    assert_eq!(
        code(core.simulator_set(&research, &iphone(), &grant).await),
        Err(ErrorCode::Forbidden)
    );
    let set: Vec<SimSetting> = sims
        .settings
        .lock()
        .map(|s| s.iter().map(|(_, s)| s.clone()).collect())
        .unwrap_or_default();
    assert_eq!(set, [dark]);
}

#[tokio::test]
async fn a_planning_session_changes_no_setting() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    // Started in the project's tab.
    call(
        &core,
        json!({"method": "simulator.boot", "params": {"device": super::IPHONE, "project": "p1"}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let started = call(&core, json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "look", "plan_first": true}}))
    .await;
    let Ok(Response::Agents(crate::protocol::agents::AgentsResponse::Session(info))) = started
    else {
        panic!("{started:?}");
    };
    let me = crate::services::ToolCaller {
        session: info.id.clone(),
        project: crate::protocol::projects::ProjectId("p1".into()),
        role: crate::services::ToolRole::Worker,
    };
    for setting in [
        SimSetting::OpenUrl {
            url: "demo://x".into(),
        },
        SimSetting::Push {
            bundle: "com.example.demo".into(),
            payload: "{}".into(),
        },
        SimSetting::ClearLocation,
    ] {
        assert_eq!(
            code(core.simulator_set(&me, &iphone(), &setting).await),
            Err(ErrorCode::Forbidden)
        );
    }
    // It still looks.
    assert!(
        core.simulator_ui(&me, &iphone(), None, false, None)
            .await
            .is_ok()
    );
    assert!(sims.settings.lock().is_ok_and(|s| s.is_empty()));
}

fn field(kind: &str, label: &str, value: &str) -> crate::protocol::simulator::SimElement {
    crate::protocol::simulator::SimElement {
        kind: kind.into(),
        label: label.into(),
        value: value.into(),
        id: String::new(),
        frame: (0.0, 200.0, 300.0, 40.0),
        enabled: true,
        depth: 1,
    }
}

#[tokio::test(start_paused = true)]
async fn ui_waits_for_an_element_instead_of_a_sleep_and_says_when_none_came() {
    let sims = FakeSimulators::mac();
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], sims).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let phone = iphone();
    let waiting = core.simulator_ui(
        &me,
        &phone,
        Some("saved"),
        false,
        Some(std::time::Duration::from_secs(5)),
    );
    let later = async {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        if let Ok(mut more) = sims.more_elements.lock() {
            more.push(field("StaticText", "Saved", ""));
        }
    };
    let (tree, ()) = tokio::join!(waiting, later);
    let tree = tree.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(tree.elements[0].element.label, "Saved");
    let none = core
        .simulator_ui(
            &me,
            &iphone(),
            Some("gone"),
            false,
            Some(std::time::Duration::from_secs(2)),
        )
        .await
        .err()
        .map(|e| e.message);
    assert_eq!(
        none.as_deref(),
        Some("waited 2000 ms and no element holds \"gone\"")
    );
}

#[tokio::test]
async fn a_filled_password_neither_reads_out_nor_answers_a_query() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    if let Ok(mut more) = sims.more_elements.lock() {
        more.push(field("SecureTextField", "Password", "hunter2"));
        more.push(field("TextField", "Email", "me@x.y"));
    }
    let tree = core
        .simulator_ui(&me, &iphone(), None, false, None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let values: Vec<&str> = tree
        .elements
        .iter()
        .map(|e| e.element.value.as_str())
        .filter(|v| !v.is_empty())
        .collect();
    assert_eq!(values, ["(password, filled)", "me@x.y"]);
    let probe = core
        .simulator_ui(&me, &iphone(), Some("hunter"), false, None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(probe.elements.is_empty());
}
