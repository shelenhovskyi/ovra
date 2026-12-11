use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::fakes::{MemoryFs, MemoryProjects, RecordingOpener};
use crate::protocol::agents::{
    Activity, AgentMessage, AgentSetup, AgentStatus, AgentsEvent, AgentsResponse, Billing,
    ConfigItem, ConfigKind, InstallHint, InstallTerminal, ProjectAgentConfig, ProjectConfigReview,
    SandboxNetwork, SandboxReport, SessionId, SetupState, ToolCall, ToolKind,
};
use crate::protocol::fs::{FileBody, FsEvent};
use crate::protocol::info::InfoEvent;
use crate::protocol::orchestration::{OrchestrationEvent, ShowTarget};
use crate::protocol::permissions::{
    PermissionId, PermissionReason, PermissionRequest, PermissionsEvent,
};
use crate::protocol::projects::{EditorGroup, Project, ProjectState};
use crate::protocol::review::{ReviewEvent, ReviewId};
use crate::protocol::terminals::{
    CommandNow, TerminalCommand, TerminalId, TerminalsEvent, TerminalsResponse,
};

struct Fixture {
    core: Core,
    fs: Arc<MemoryFs>,
    opener: Arc<RecordingOpener>,
}

fn fixture() -> Fixture {
    let fs = Arc::new(MemoryFs::default());
    let opener = Arc::new(RecordingOpener::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .opener(opener.clone())
        .build();
    Fixture { core, fs, opener }
}

fn req(json: serde_json::Value) -> Request {
    serde_json::from_value(json).unwrap_or_else(|e| panic!("bad request in test: {e}"))
}

async fn add(core: &Core, root: &str) -> Project {
    match core
        .handle(req(
            serde_json::json!({"method": "projects.add", "params": {"root": root}}),
        ))
        .await
    {
        Ok(Response::Projects(ProjectsResponse::Project(p))) => p,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn info_reports_mode_and_version() {
    let core = Core::new("test");
    let reply = core
        .handle(req(serde_json::json!({"method": "info.get"})))
        .await;
    let Ok(Response::Info(InfoResponse::Info(info))) = reply else {
        panic!("{reply:?}")
    };
    assert_eq!((info.name.as_str(), info.mode.as_str()), ("ovra", "test"));
}

#[tokio::test]
async fn unwired_services_are_unavailable() {
    let core = Core::new("test");
    let reply = core
        .handle(req(serde_json::json!({"method": "projects.list"})))
        .await;
    assert_eq!(reply.err().map(|e| e.code), Some(ErrorCode::Unavailable));
}

#[tokio::test]
async fn servers_and_the_browser_are_unavailable_for_now() {
    let core = Core::new("test");
    for json in [
        serde_json::json!({"method": "servers.list", "params": {"project": "p1"}}),
        serde_json::json!({"method": "browser.close", "params": {"page": "pg1"}}),
    ] {
        let reply = core.handle(req(json)).await;
        assert_eq!(reply.err().map(|e| e.code), Some(ErrorCode::Unavailable));
    }
}

#[tokio::test]
async fn open_switches_the_watched_project_and_emits() {
    let f = fixture();
    let mut events = f.core.subscribe();
    let a = add(&f.core, crate::test_path!("/work/a")).await;
    let b = add(&f.core, crate::test_path!("/work/b")).await;
    for id in [&a.id, &b.id] {
        let r = f
            .core
            .handle(Request::Projects(ProjectsRequest::Open { id: id.clone() }))
            .await;
        assert!(r.is_ok(), "{r:?}");
    }
    assert_eq!(f.fs.watched_ids(), vec![b.id.clone()]);
    let mut last = None;
    while let Ok(event) = events.try_recv() {
        last = Some(event);
    }
    assert_eq!(
        last,
        Some(Event::Projects(ProjectsEvent::Changed { open: vec![b.id] }))
    );
}

#[tokio::test]
async fn groups_keep_known_projects_and_names_are_checked() {
    let f = fixture();
    let a = add(&f.core, crate::test_path!("/spark/app")).await;
    let b = add(&f.core, crate::test_path!("/spark/api")).await;
    let call = |json| f.core.handle(req(json));
    let r = call(serde_json::json!({"method": "projects.group",
        "params": {"name": "spark", "projects": [a.id, "nope"]}}))
    .await;
    assert_eq!(r.err().map(|e| e.code), Some(ErrorCode::NotFound));
    let Ok(Response::Projects(ProjectsResponse::Group(group))) = call(serde_json::json!({
        "method": "projects.group", "params": {"name": "spark", "projects": [a.id, b.id]}}))
    .await
    else {
        panic!("group failed");
    };
    let mut events = f.core.subscribe();
    let r =
        call(serde_json::json!({"method": "projects.rename", "params": {"id": b.id, "name": " "}}))
            .await;
    assert_eq!(r.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    let r = call(
        serde_json::json!({"method": "projects.rename", "params": {"id": b.id, "name": "backend"}}),
    )
    .await;
    assert!(
        matches!(r, Ok(Response::Projects(ProjectsResponse::Project(ref p))) if p.name == "backend"),
        "{r:?}"
    );
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Projects(ProjectsEvent::Changed { .. }))
    ));
    // A removed project leaves its group; the group stays while one is left.
    call(serde_json::json!({"method": "projects.remove", "params": {"id": a.id}}))
        .await
        .expect("remove");
    let groups = call(serde_json::json!({"method": "projects.groups"})).await;
    let Ok(Response::Projects(ProjectsResponse::Groups(list))) = groups else {
        panic!("groups failed: {groups:?}");
    };
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].id.clone(), list[0].projects.clone()),
        (group.id, vec![b.id])
    );
}

#[tokio::test]
async fn relative_roots_are_rejected() {
    let f = fixture();
    let r = f
        .core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: "rel".into(),
        }))
        .await;
    assert_eq!(r.err().map(|e| e.code), Some(ErrorCode::BadRequest));
}

#[tokio::test]
async fn folders_list_the_home_folder_by_default_and_need_absolute_paths() {
    let f = fixture();
    let home = Path::new(MemoryFs::HOME);
    f.fs.put(&home.join("app"), ".git/HEAD", "ref");
    f.fs.put(&home.join("notes"), "a.md", "");
    f.fs.put(home, ".config/x", "");
    let r = f
        .core
        .handle(Request::Projects(ProjectsRequest::Folders { path: None }))
        .await;
    let Ok(Response::Projects(ProjectsResponse::Folders(listing))) = r else {
        panic!("{r:?}");
    };
    let names: Vec<_> = listing
        .folders
        .iter()
        .map(|f| (f.name.as_str(), f.git))
        .collect();
    assert_eq!(names, [("app", true), ("notes", false)]);
    let r = f
        .core
        .handle(Request::Projects(ProjectsRequest::Folders {
            path: Some("rel".into()),
        }))
        .await;
    assert_eq!(r.err().map(|e| e.code), Some(ErrorCode::BadRequest));
}

#[tokio::test]
async fn a_new_project_is_one_new_folder_added_as_a_project() {
    let f = fixture();
    let home = MemoryFs::HOME;
    let create = |parent: &str, name: &str| {
        f.core.handle(Request::Projects(ProjectsRequest::Create {
            parent: parent.into(),
            name: name.into(),
        }))
    };
    let r = create(home, " Book club ").await;
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = r else {
        panic!("{r:?}");
    };
    assert_eq!(project.root, Path::new(home).join("Book club"));
    assert_eq!(project.name, "Book club");
    let r = create(home, "Book club").await;
    assert_eq!(r.err().map(|e| e.code), Some(ErrorCode::Conflict));
    for name in [
        "",
        "a/b",
        "..",
        ".hidden",
        "x\\y",
        "con",
        "LPT1.txt",
        "a:b",
        "trail.",
        "a\u{202E}b",
    ] {
        let r = create(home, name).await;
        assert_eq!(
            r.err().map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{name:?}"
        );
    }
    let r = create("relative", "app").await;
    assert_eq!(r.err().map(|e| e.code), Some(ErrorCode::BadRequest));
}

#[tokio::test]
async fn project_state_is_saved_normalized_and_kept_inside() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/work/a")).await;
    let get = |id: ProjectId| {
        f.core
            .handle(Request::Projects(ProjectsRequest::GetState { id }))
    };
    let set = |state: serde_json::Value| {
        f.core.handle(req(serde_json::json!({
            "method": "projects.set_state",
            "params": {"id": p.id.0, "state": state},
        })))
    };
    let state = |open: &[&str], active: Option<&str>, dirs: &[&str]| {
        Ok(Response::Projects(ProjectsResponse::State(ProjectState {
            open_files: open.iter().map(|s| (*s).to_owned()).collect(),
            active_file: active.map(str::to_owned),
            expanded_dirs: dirs.iter().map(|s| (*s).to_owned()).collect(),
            pinned_files: Vec::new(),
            second_group: None,
        })))
    };
    assert_eq!(get(p.id.clone()).await, state(&[], None, &[]));

    // Panels save only their own fields, normalized.
    let saved = set(serde_json::json!({"expanded_dirs": ["src/"]})).await;
    assert_eq!(saved, Ok(Response::Ok(OkResponse::Ok)));
    set(serde_json::json!({"open_files": ["./src//main.rs", "README.md"], "active_file": "README.md"}))
        .await
        .expect("save tabs");
    let tabs_and_tree = state(&["src/main.rs", "README.md"], Some("README.md"), &["src"]);
    assert_eq!(get(p.id.clone()).await, tabs_and_tree);
    set(serde_json::json!({})).await.expect("empty patch");
    assert_eq!(get(p.id.clone()).await, tabs_and_tree);
    // `null` clears the active file; a missing field would keep it.
    set(serde_json::json!({"active_file": null}))
        .await
        .expect("clear active");
    assert_eq!(
        get(p.id.clone()).await,
        state(&["src/main.rs", "README.md"], None, &["src"])
    );

    let escape = set(serde_json::json!({"active_file": "../b/secret"})).await;
    assert_eq!(escape.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    let escape = set(serde_json::json!({"expanded_dirs": ["/etc"]})).await;
    assert!(escape.is_err(), "{escape:?}");
    let escape = set(serde_json::json!({"pinned_files": ["../b/secret"]})).await;
    assert!(escape.is_err(), "{escape:?}");
    let escape = set(serde_json::json!({"second_group": {"open_files": ["../b/secret"]}})).await;
    assert!(escape.is_err(), "{escape:?}");
    let escape =
        set(serde_json::json!({"second_group": {"open_files": [], "active_file": "/etc/passwd"}}))
            .await;
    assert!(escape.is_err(), "{escape:?}");

    // The second editor group: saved whole and normalized; without open files it closes.
    set(serde_json::json!({"second_group": {"open_files": ["./b.rs"], "active_file": "b.rs"}}))
        .await
        .expect("save second group");
    let second = |state: Result<Response, ProtocolError>| match state {
        Ok(Response::Projects(ProjectsResponse::State(state))) => state.second_group,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        second(get(p.id.clone()).await),
        Some(EditorGroup {
            open_files: vec!["b.rs".into()],
            active_file: Some("b.rs".into()),
            pinned_files: vec![],
        })
    );
    set(serde_json::json!({"open_files": ["a.rs"]}))
        .await
        .expect("save first group");
    assert!(second(get(p.id.clone()).await).is_some());
    set(serde_json::json!({"second_group": {"open_files": []}}))
        .await
        .expect("close second group");
    assert_eq!(second(get(p.id.clone()).await), None);
    let unknown = get(ProjectId("nope".into())).await;
    assert_eq!(unknown.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn fs_requests_resolve_project_and_reject_escapes() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/work/a")).await;
    f.fs.put(
        Path::new(crate::test_path!("/work/a")),
        "src/main.rs",
        "fn main() {}",
    );

    let read = f
        .core
        .handle(Request::Fs(FsRequest::ReadFile {
            project: p.id.clone(),
            path: "./src//main.rs".into(),
            session: None,
        }))
        .await;
    let Ok(Response::Fs(FsResponse::File(file))) = read else {
        panic!("{read:?}")
    };
    assert_eq!(
        file.body,
        FileBody::Text {
            text: "fn main() {}".into()
        }
    );

    let escape = f
        .core
        .handle(Request::Fs(FsRequest::ReadFile {
            project: p.id,
            path: "../b/secret".into(),
            session: None,
        }))
        .await;
    assert_eq!(escape.err().map(|e| e.code), Some(ErrorCode::Forbidden));
}

#[tokio::test]
async fn a_video_is_read_in_parts_and_nothing_else_is() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/work/a")).await;
    f.fs.put(Path::new(crate::test_path!("/work/a")), "out/v.mp4", "mp4");
    f.fs.put(Path::new("/tmp/r"), "n1.mov", "mov");
    f.fs.put(Path::new(crate::test_path!("/work/a")), "notes.txt", "x");
    let part = |project: Option<ProjectId>, path: &str| {
        f.core.handle(Request::Fs(FsRequest::ReadPart {
            project,
            path: path.into(),
            offset: 1,
        }))
    };
    let read = part(Some(p.id.clone()), "out/v.mp4").await;
    let Ok(Response::Fs(FsResponse::Part(got))) = read else {
        panic!("{read:?}")
    };
    // "p4" from byte 1 on.
    assert_eq!(
        (got.size, got.mime.as_str(), got.base64.as_str()),
        (3, "video/mp4", "cDQ=")
    );
    let outside = part(None, "/tmp/r/n1.mov").await;
    assert!(
        matches!(outside, Ok(Response::Fs(FsResponse::Part(ref got))) if got.mime == "video/quicktime"),
        "{outside:?}"
    );

    let code = |r: Result<Response, ProtocolError>| r.err().map(|e| e.code);
    assert_eq!(
        code(part(Some(p.id.clone()), "notes.txt").await),
        Some(ErrorCode::BadRequest)
    );
    assert_eq!(
        code(part(Some(p.id), "../b/v.mp4").await),
        Some(ErrorCode::Forbidden)
    );
    // Outside the project, keys stay shut as for any read.
    assert_eq!(
        code(part(None, "/Users/a/.ssh/v.mp4").await),
        Some(ErrorCode::Forbidden)
    );
}

#[tokio::test]
async fn write_conflicts_when_file_changed() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/w")).await;
    f.fs.put(Path::new(crate::test_path!("/w")), "a.txt", "one");
    let write = |expected| {
        f.core.handle(Request::Fs(FsRequest::WriteFile {
            project: p.id.clone(),
            path: "a.txt".into(),
            text: "two".into(),
            expected_mtime_ms: Some(expected),
        }))
    };
    assert_eq!(
        write(999).await.err().map(|e| e.code),
        Some(ErrorCode::Conflict)
    );
}

#[tokio::test]
async fn files_are_created_moved_copied_and_trashed() {
    let f = fixture();
    let root = Path::new(crate::test_path!("/w"));
    let p = add(&f.core, crate::test_path!("/w")).await;
    let run = |json: serde_json::Value| {
        let mut json = json;
        json["params"]["project"] = serde_json::json!(p.id.clone());
        f.core.handle(req(json))
    };
    let ok =
        |r: Result<Response, ProtocolError>| assert_eq!(r.ok(), Some(Response::Ok(OkResponse::Ok)));
    ok(run(serde_json::json!({"method": "fs.create", "params": {"path": "src/a.rs"}})).await);
    ok(
        run(serde_json::json!({"method": "fs.create", "params": {"path": "empty", "dir": true}}))
            .await,
    );
    let again =
        run(serde_json::json!({"method": "fs.create", "params": {"path": "src/a.rs"}})).await;
    assert_eq!(again.err().map(|e| e.code), Some(ErrorCode::Conflict));
    ok(run(serde_json::json!({"method": "fs.copy", "params": {"from": "src", "to": "lib"}})).await);
    ok(run(serde_json::json!({"method": "fs.rename", "params": {"from": "lib/a.rs", "to": "empty/b.rs"}})).await);
    ok(run(serde_json::json!({"method": "fs.trash", "params": {"paths": ["src"]}})).await);
    let Ok(Response::Fs(FsResponse::Files(files))) =
        run(serde_json::json!({"method": "fs.list_files", "params": {}})).await
    else {
        panic!("no file list");
    };
    assert_eq!(files.paths, ["empty/b.rs"]);
    assert_eq!(*f.fs.trashed.lock().expect("lock"), [root.join("src")]);
}

#[tokio::test]
async fn file_operations_leave_the_root_and_git_alone() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/w")).await;
    f.fs.put(Path::new(crate::test_path!("/w")), "src/a.rs", "");
    let code = |json: serde_json::Value| {
        let mut json = json;
        json["params"]["project"] = serde_json::json!(p.id.clone());
        let reply = f.core.handle(req(json));
        async move { reply.await.err().map(|e| e.code) }
    };
    let cases = [
        (
            serde_json::json!({"method": "fs.trash", "params": {"paths": [""]}}),
            ErrorCode::BadRequest,
        ),
        (
            serde_json::json!({"method": "fs.trash", "params": {"paths": [".git/config"]}}),
            ErrorCode::Forbidden,
        ),
        (
            serde_json::json!({"method": "fs.create", "params": {"path": "sub/.GIT/hooks/x"}}),
            ErrorCode::Forbidden,
        ),
        (
            serde_json::json!({"method": "fs.rename", "params": {"from": "src", "to": ".git"}}),
            ErrorCode::Forbidden,
        ),
        (
            serde_json::json!({"method": "fs.rename", "params": {"from": "src", "to": "src/in"}}),
            ErrorCode::BadRequest,
        ),
        (
            // The same folder on a case-insensitive drive.
            serde_json::json!({"method": "fs.copy", "params": {"from": "Src", "to": "sRC/in"}}),
            ErrorCode::BadRequest,
        ),
        (
            serde_json::json!({"method": "fs.copy", "params": {"from": "src", "to": "../x"}}),
            ErrorCode::Forbidden,
        ),
    ];
    for (json, expected) in cases {
        assert_eq!(code(json.clone()).await, Some(expected), "{json}");
    }
}

#[tokio::test]
async fn reveal_passes_the_root_and_the_path() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/w")).await;
    let r = f
        .core
        .handle(Request::Open(OpenRequest::Reveal {
            project: p.id,
            path: "src".into(),
        }))
        .await;
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(
        *f.opener.revealed.lock().expect("lock"),
        [Path::new(crate::test_path!("/w")).join("src")]
    );
}

#[tokio::test]
async fn open_external_passes_the_root_and_the_path() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/w")).await;
    let r = f
        .core
        .handle(Request::Open(OpenRequest::External {
            project: p.id,
            path: "a/b.rs".into(),
            line: Some(3),
        }))
        .await;
    assert_eq!(r, Ok(Response::Ok(OkResponse::Ok)));
    let opened = f
        .opener
        .opened
        .lock()
        .map(|o| o.clone())
        .unwrap_or_default();
    assert_eq!(
        opened,
        vec![(PathBuf::from(crate::test_path!("/w/a/b.rs")), Some(3))]
    );
}

#[tokio::test]
async fn open_default_and_with_pass_a_file_and_the_app() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/w")).await;
    let call = |request| f.core.handle(Request::Open(request));
    let default = OpenRequest::Default {
        project: p.id.clone(),
        path: "a.html".into(),
    };
    assert_eq!(call(default).await, Ok(Response::Ok(OkResponse::Ok)));
    let app = crate::test_path!("/Applications/Safari.app");
    let with = OpenRequest::With {
        project: p.id.clone(),
        path: "a.html".into(),
        app: app.into(),
    };
    assert_eq!(call(with).await, Ok(Response::Ok(OkResponse::Ok)));
    let file = PathBuf::from(crate::test_path!("/w/a.html"));
    assert_eq!(
        *f.opener.handed.lock().expect("lock"),
        [(file.clone(), None), (file, Some(PathBuf::from(app)))]
    );
    let code = |r: Result<Response, ProtocolError>| r.err().map(|e| e.code);
    let root = OpenRequest::Default {
        project: p.id.clone(),
        path: String::new(),
    };
    assert_eq!(code(call(root).await), Some(ErrorCode::BadRequest));
    let relative = OpenRequest::With {
        project: p.id,
        path: "a.html".into(),
        app: "Safari.app".into(),
    };
    assert_eq!(code(call(relative).await), Some(ErrorCode::BadRequest));
}

#[tokio::test]
async fn open_url_accepts_only_web_pages() {
    let f = fixture();
    let open = |url: &str| {
        f.core
            .handle(Request::Open(OpenRequest::Url { url: url.into() }))
    };
    for url in ["https://example.com/a?b#c", "HTTP://localhost:8080"] {
        assert_eq!(open(url).await, Ok(Response::Ok(OkResponse::Ok)), "{url}");
    }
    for url in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "vscode://open",
        "https://",
        "https:///etc/passwd",
        "https://a b",
        "https://a\nb",
        "-https://a",
        "",
    ] {
        let code = open(url).await.err().map(|e| e.code);
        assert_eq!(code, Some(ErrorCode::BadRequest), "{url}");
    }
    let urls = f.opener.urls.lock().map(|u| u.clone()).unwrap_or_default();
    assert_eq!(urls, ["https://example.com/a?b#c", "HTTP://localhost:8080"]);
}

#[test]
fn events_reach_subscribers() {
    let core = Core::new("test");
    let mut rx = core.subscribe();
    core.emit(InfoEvent::Ready);
    assert_eq!(rx.try_recv().ok(), Some(Event::Info(InfoEvent::Ready)));
}

#[tokio::test]
async fn a_lagging_subscriber_gets_resync_and_keeps_receiving() {
    let core = Core::new("test");
    let mut rx = core.subscribe();
    for _ in 0..EVENT_CAPACITY + 3 {
        core.emit(InfoEvent::Ready);
    }
    assert_eq!(
        Core::next_event(&mut rx).await,
        Some(Event::Info(InfoEvent::Resync { skipped: 3 }))
    );
    assert_eq!(
        Core::next_event(&mut rx).await,
        Some(Event::Info(InfoEvent::Ready))
    );
}

#[test]
fn wire_format_is_stable() {
    let samples = serde_json::json!({
        "requests": [
            Request::Info(InfoRequest::Get),
            Request::Projects(ProjectsRequest::Open { id: ProjectId("p1".into()) }),
            Request::Fs(FsRequest::ListDir { project: ProjectId("p1".into()), path: "src".into(), session: None }),
            Request::Open(OpenRequest::External { project: ProjectId("p1".into()), path: "a.rs".into(), line: None }),
            Request::Open(OpenRequest::Url { url: "https://example.com".into() }),
        ],
        "responses": [
            Response::Ok(OkResponse::Ok),
            Response::Fs(FsResponse::Written { mtime_ms: 5 }),
            Response::Terminals(TerminalsResponse::Scrollback { data: "$ ls\r\n".into(), seq: 2 }),
            Response::Terminals(TerminalsResponse::Commands { commands: vec![TerminalCommand {
                id: TerminalId("t1".into()),
                now: CommandNow { line: "just e2e".into(), since_ms: 1_700_000_000_000 },
            }] }),
            Response::Agents(AgentsResponse::Setup(AgentSetup {
                path: None,
                executable: Some("/usr/local/bin/claude".into()),
                version: Some("2.1.331".into()),
                state: SetupState::Outdated { minimum: "2.1.331".into() },
                billing: Some(Billing::Cloud { provider: "bedrock".into() }),
                api_key_in_env: true,
                install: None,
            })),
            Response::Agents(AgentsResponse::Setup(AgentSetup {
                path: None,
                executable: None,
                version: None,
                state: SetupState::NotFound,
                billing: None,
                api_key_in_env: false,
                install: Some(InstallHint {
                    terminal: InstallTerminal::Powershell,
                    command: "irm https://claude.ai/install.ps1 | iex".into(),
                }),
            })),
            Response::Agents(AgentsResponse::ProjectConfig(ProjectConfigReview {
                current: ProjectAgentConfig {
                    fingerprint: "9f2c".into(),
                    items: vec![ConfigItem {
                        path: ".claude/settings.json".into(),
                        kind: ConfigKind::Hooks,
                        entries: vec!["PreToolUse: ./lint.sh".into()],
                    }],
                },
                trusted: None,
            })),
            Response::Projects(ProjectsResponse::State(ProjectState {
                open_files: vec!["a.rs".into()],
                active_file: Some("a.rs".into()),
                expanded_dirs: vec!["src".into()],
                pinned_files: vec!["a.rs".into()],
                second_group: Some(EditorGroup {
                    open_files: vec!["b.rs".into()],
                    active_file: Some("b.rs".into()),
                    pinned_files: vec![],
                }),
            })),
        ],
        "events": [
            Event::Info(InfoEvent::Ready),
            Event::Info(InfoEvent::Resync { skipped: 3 }),
            Event::Projects(ProjectsEvent::Changed { open: vec![] }),
            Event::Fs(FsEvent::FilesChanged {
                project: ProjectId("p1".into()),
                added: vec!["b.rs".into()],
                removed: vec!["a.rs".into()],
                version: 7,
            }),
            Event::Fs(FsEvent::WatchLimited {
                project: ProjectId("p1".into()),
                unwatched: 12,
            }),
            Event::Agents(AgentsEvent::Status {
                session: SessionId("s1".into()),
                project: ProjectId("p1".into()),
                status: AgentStatus::Failed { message: "no model".into() },
                since_ms: Some(1_700_000_000_000),
                activity: None,
                access: Some(crate::protocol::policy::AccessLevel::EditFiles),
            }),
            Event::Agents(AgentsEvent::Activity {
                session: SessionId("s1".into()),
                activity: Some(Box::new(Activity {
                    name: "Bash".into(),
                    call: ToolCall {
                        kind: ToolKind::Execute,
                        command: Some("ls".into()),
                        ..ToolCall::default()
                    },
                })),
            }),
            Event::Agents(AgentsEvent::Message {
                session: SessionId("s1".into()),
                message: AgentMessage::ToolUse {
                    id: "tool1".into(),
                    name: "Task".into(),
                    input: serde_json::json!({"prompt": "look"}),
                    call: ToolCall { kind: ToolKind::Subagent, ..ToolCall::default() },
                    parent: Some("tool0".into()),
                },
                seq: 3,
            }),
            Event::Agents(AgentsEvent::Sandbox {
                session: SessionId("s1".into()),
                sandbox: Some(SandboxReport {
                    name: "bubblewrap".into(),
                    network: SandboxNetwork::Proxy,
                    gaps: vec!["DNS lookups".into()],
                }),
            }),
            Event::Agents(AgentsEvent::TextDelta {
                session: SessionId("s1".into()),
                text: "Look".into(),
                seq: 1,
                start: true,
            }),
            Event::Permissions(PermissionsEvent::Requested(Box::new(PermissionRequest {
                id: PermissionId("perm1".into()),
                session: SessionId("s1".into()),
                project: ProjectId("p1".into()),
                cwd: Some("/work/demo".into()),
                tool: "Bash".into(),
                input: serde_json::json!({"command": "ls"}),
                call: ToolCall {
                    kind: ToolKind::Execute,
                    command: Some("ls".into()),
                    ..ToolCall::default()
                },
                title: Some("List files".into()),
                reason: Some(PermissionReason {
                    text: "This command requires approval".into(),
                    kind: Some("other".into()),
                }),
                always: Some(crate::protocol::policy::PolicyRule {
                    tool: "Bash".into(),
                    pattern: Some("ls".into()),
                    action: crate::protocol::policy::PolicyAction::Auto,
                    exact: true,
                    from_approval: true,
                    added_ms: None,
                }),
                always_prefix: None,
                always_refused: None,
                always_needs_saved_answers: false,
                asked_ms: 1_700_000_000_000,
            }))),
            Event::Terminals(TerminalsEvent::Output { id: TerminalId("t1".into()), data: "$ ".into(), seq: 1 }),
            Event::Terminals(TerminalsEvent::Exited { id: TerminalId("t1".into()), code: None }),
            Event::Terminals(TerminalsEvent::Command { id: TerminalId("t1".into()), command: Some(CommandNow {
                line: "cargo test".into(), since_ms: 1_700_000_000_000 }) }),
            Event::Terminals(TerminalsEvent::Command { id: TerminalId("t1".into()), command: None }),
            Event::Review(ReviewEvent::Changed { project: ProjectId("p1".into()), id: ReviewId("r1".into()) }),
            Event::Review(ReviewEvent::Requested { project: ProjectId("p1".into()), id: ReviewId("r1".into()) }),
            Event::Orchestration(OrchestrationEvent::Show {
                project: ProjectId("p1".into()),
                target: ShowTarget::File { path: "a.rs".into(), line: Some(3) },
            }),
        ],
    });
    insta::assert_json_snapshot!(samples);
}

#[test]
fn a_protected_file_change_round_trips() {
    use crate::protocol::review::{FileChange, ReviewResponse};
    let json = serde_json::json!({"type": "review.list", "data": [{
        "id": "r1", "project": "p1", "session": "s1", "mode": "isolated", "state": "open",
        "summary": null, "can_undo": false, "not_copied": [], "can_undo_take": false, "can_undo_discard": false, "can_undo_keep": false, "can_publish_kept": false,
        "fingerprint": "f1",
        "git_changes": [{"path": ".git/hooks/pre-commit", "kind": "added"}], "git_unchecked": false,
        "files": [{"path": ".claude/settings.json", "kind": "modified", "from": null,
            "by": "agent", "additions": 1, "deletions": 0, "blocked": false, "protected": true}]}]});
    let parsed: ReviewResponse = serde_json::from_value(json.clone()).expect("review.list");
    let ReviewResponse::List(items) = &parsed else {
        panic!("unexpected {parsed:?}");
    };
    assert!(items[0].files[0].protected);
    assert_eq!(serde_json::to_value(&parsed).ok(), Some(json));
    // A record written before the field reads as not protected.
    let old: FileChange = serde_json::from_value(serde_json::json!({"path": "a.rs",
        "kind": "added", "from": null, "by": "agent", "additions": 1, "deletions": 0,
        "blocked": false}))
    .expect("file change");
    assert!(!old.protected);
}

#[test]
fn a_session_saved_before_the_sandbox_flag_reads_as_unreported() {
    use crate::protocol::agents::SessionInfo;
    let old = |sandbox: serde_json::Value| {
        serde_json::from_value::<SessionInfo>(serde_json::json!({"id": "s1", "project": "p1",
            "agent": "claude", "mode": "direct", "status": {"state": "stopped"}, "title": "t",
            "usage": {"input_tokens": 0, "output_tokens": 0, "cost_micro_usd": null},
            "sandbox": sandbox}))
        .expect("old session")
    };
    let unknown = old(serde_json::Value::Null);
    assert!(!unknown.sandbox_reported);
    assert_eq!(unknown.sandbox, None);
    let boxed = old(serde_json::json!({"name": "bubblewrap", "network": "proxy"}));
    assert_eq!(
        boxed.sandbox.map(|s| (s.network, s.gaps)),
        Some((SandboxNetwork::Proxy, vec![]))
    );
}

#[test]
fn a_tool_call_saved_before_its_kind_reads_as_other() {
    let old: AgentMessage = serde_json::from_value(serde_json::json!({"kind": "tool_use",
        "id": "t1", "name": "Bash", "input": {"command": "ls"}}))
    .expect("old tool call");
    assert!(
        matches!(&old, AgentMessage::ToolUse { call, .. } if *call == ToolCall::default()),
        "{old:?}"
    );
    // A kind a newer agent reports reads as `other` too.
    let newer: ToolCall =
        serde_json::from_value(serde_json::json!({"kind": "teleport", "paths": ["a"]}))
            .expect("newer kind");
    assert_eq!(
        (newer.kind, newer.paths),
        (ToolKind::Other, vec!["a".into()])
    );
}

#[test]
fn a_sandbox_report_with_gaps_round_trips() {
    let json = serde_json::json!({"name": "fake sandbox", "network": "proxy",
        "gaps": ["DNS lookups", "loopback services", "shared folders"]});
    let report: SandboxReport = serde_json::from_value(json.clone()).expect("report");
    assert_eq!(report.gaps.len(), 3);
    assert_eq!(serde_json::to_value(&report).ok(), Some(json));
}

#[test]
fn every_request_round_trips() {
    let requests = [
        serde_json::json!({"method": "info.get"}),
        serde_json::json!({"method": "projects.list"}),
        serde_json::json!({"method": "projects.add", "params": {"root": "/x"}}),
        serde_json::json!({"method": "projects.remove", "params": {"id": "p1"}}),
        serde_json::json!({"method": "projects.open", "params": {"id": "p1"}}),
        serde_json::json!({"method": "projects.get_state", "params": {"id": "p1"}}),
        serde_json::json!({"method": "projects.set_state", "params": {"id": "p1", "state": {"open_files": ["a"], "active_file": null, "expanded_dirs": []}}}),
        serde_json::json!({"method": "projects.set_state", "params": {"id": "p1", "state": {"expanded_dirs": ["src"]}}}),
        serde_json::json!({"method": "fs.list_dir", "params": {"project": "p1", "path": ""}}),
        serde_json::json!({"method": "fs.read_file", "params": {"project": "p1", "path": "a"}}),
        serde_json::json!({"method": "fs.list_files", "params": {"project": "p1", "offset": 2, "limit": 10}}),
        serde_json::json!({"method": "fs.write_file", "params": {"project": "p1", "path": "a", "text": "", "expected_mtime_ms": null}}),
        serde_json::json!({"method": "open.external", "params": {"project": "p1", "path": "a", "line": 1}}),
        serde_json::json!({"method": "fs.create", "params": {"project": "p1", "path": "a", "dir": true}}),
        serde_json::json!({"method": "fs.rename", "params": {"project": "p1", "from": "a", "to": "b"}}),
        serde_json::json!({"method": "fs.copy", "params": {"project": "p1", "from": "a", "to": "b"}}),
        serde_json::json!({"method": "fs.trash", "params": {"project": "p1", "paths": ["a", "b"]}}),
        serde_json::json!({"method": "open.url", "params": {"url": "https://example.com"}}),
        serde_json::json!({"method": "open.reveal", "params": {"project": "p1", "path": ""}}),
        serde_json::json!({"method": "open.default", "params": {"project": "p1", "path": "a"}}),
        serde_json::json!({"method": "open.with", "params": {"project": "p1", "path": "a", "app": "/A.app"}}),
        serde_json::json!({"method": "terminals.open", "params": {"project": "p1", "size": {"cols": 80, "rows": 24}}}),
        serde_json::json!({"method": "terminals.open", "params": {"project": "p1", "size": {"cols": 80, "rows": 24}, "cwd": "src"}}),
        serde_json::json!({"method": "terminals.input", "params": {"id": "t1", "data": "ls\r"}}),
        serde_json::json!({"method": "terminals.resize", "params": {"id": "t1", "size": {"cols": 100, "rows": 30}}}),
        serde_json::json!({"method": "terminals.close", "params": {"id": "t1"}}),
        serde_json::json!({"method": "terminals.scrollback", "params": {"id": "t1"}}),
        serde_json::json!({"method": "terminals.commands"}),
        serde_json::json!({"method": "agents.list", "params": {"project": "p1"}}),
        serde_json::json!({"method": "policy.get", "params": {"project": "p1"}}),
        serde_json::json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
            {"tool": "Bash", "match": "npm test", "action": "auto"},
            {"tool": "WebFetch", "action": "deny"}]}}}),
        serde_json::json!({"method": "secrets.list", "params": {"project": "p1"}}),
        serde_json::json!({"method": "secrets.set", "params": {"project": "p1", "secret": {
            "name": "gh", "host": "api.github.com", "header": "Authorization", "prefix": "Bearer "}, "value": "v"}}),
        serde_json::json!({"method": "secrets.remove", "params": {"project": "p1", "name": "gh"}}),
        serde_json::json!({"method": "agents.start", "params": {"project": "p1", "agent": "claude", "mode": "direct", "prompt": "hi", "account": null}}),
        serde_json::json!({"method": "agents.start", "params": {"project": "p1", "agent": "claude", "mode": "direct", "prompt": "hi", "account": "account-1"}}),
        serde_json::json!({"method": "agents.accounts", "params": {"project": "p1"}}),
        serde_json::json!({"method": "agents.providers"}),
        serde_json::json!({"method": "agents.save_account", "params": {"account": {"provider": "claude", "id": "", "name": "Work", "config_dir": "/home/me/.claude-work"}}}),
        serde_json::json!({"method": "agents.remove_account", "params": {"id": "account-1"}}),
        serde_json::json!({"method": "agents.set_project_account", "params": {"project": "p1", "account": null}}),
        serde_json::json!({"method": "agents.send", "params": {"session": "s1", "text": "more"}}),
        serde_json::json!({"method": "agents.send", "params": {"session": "s1", "text": "more", "context": [{"kind": "file", "path": "a", "confirmed": false}]}}),
        serde_json::json!({"method": "context.check", "params": {"project": "p1", "items": [{"kind": "terminal", "title": "zsh", "text": "x", "confirmed": true}]}}),
        serde_json::json!({"method": "agents.stop", "params": {"session": "s1"}}),
        serde_json::json!({"method": "agents.transcript", "params": {"session": "s1"}}),
        serde_json::json!({"method": "agents.setup", "params": {"agent": "claude"}}),
        serde_json::json!({"method": "agents.set_path", "params": {"agent": "claude", "path": null}}),
        serde_json::json!({"method": "agents.project_config", "params": {"project": "p1"}}),
        serde_json::json!({"method": "projects.trust", "params": {"id": "p1", "trusted": true, "fingerprint": "9f2c"}}),
        serde_json::json!({"method": "projects.trust", "params": {"id": "p1", "trusted": false}}),
        serde_json::json!({"method": "permissions.pending"}),
        serde_json::json!({"method": "permissions.answer", "params": {"id": "perm1", "decision": "allow"}}),
        serde_json::json!({"method": "permissions.answer", "params": {"id": "perm1", "decision": "deny", "message": "no"}}),
        serde_json::json!({"method": "review.list", "params": {"project": "p1"}}),
        serde_json::json!({"method": "review.diff", "params": {"id": "r1", "path": "a.rs"}}),
        serde_json::json!({"method": "review.approve", "params": {"id": "r1", "commit": "fix: a"}}),
        serde_json::json!({"method": "review.approve", "params": {"id": "r1", "commit": null, "fingerprint": "f1"}}),
        serde_json::json!({"method": "review.approve", "params": {"id": "r1", "commit": null, "fingerprint": "f1", "include_protected": true}}),
        serde_json::json!({"method": "review.reject", "params": {"id": "r1"}}),
        serde_json::json!({"method": "review.comment", "params": {"id": "r1", "text": "also b"}}),
        serde_json::json!({"method": "review.resolve", "params": {"id": "r1"}}),
        serde_json::json!({"method": "review.take", "params": {"id": "r1"}}),
        serde_json::json!({"method": "review.take", "params": {"id": "r1", "include_protected": true}}),
        serde_json::json!({"method": "review.undo_take", "params": {"id": "r1"}}),
        serde_json::json!({"method": "orchestration.start", "params": {"project": "p1", "prompt": "x", "limits": {"max_workers": 2, "budget_micro_usd": null}}}),
        serde_json::json!({"method": "orchestration.start", "params": {"project": "p1", "prompt": "x", "limits": {"max_workers": 1, "budget_micro_usd": null}, "agent": "gemini", "solo": true}}),
        serde_json::json!({"method": "orchestration.list", "params": {"project": "p1"}}),
        serde_json::json!({"method": "orchestration.stop", "params": {"task": "task1"}}),
        serde_json::json!({"method": "audit.list", "params": {"project": "p1", "after": 3, "before": null, "order": "oldest_first", "limit": 50}}),
        serde_json::json!({"method": "audit.list", "params": {"project": "p1", "after": null, "before": 9, "order": "newest_first", "limit": null}}),
    ];
    for json in requests {
        let parsed: Request = req(json.clone());
        assert_eq!(serde_json::to_value(&parsed).ok(), Some(json));
    }
}

#[tokio::test]
async fn list_files_pages_through_the_project() {
    let f = fixture();
    let project = f
        .core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: crate::test_path!("/w").into(),
        }))
        .await;
    let Ok(Response::Projects(ProjectsResponse::Project(project))) = project else {
        panic!("add failed: {project:?}");
    };
    for path in ["a.rs", "b.rs", "src/c.rs"] {
        f.fs.put(Path::new(crate::test_path!("/w")), path, "");
    }
    let page = |offset, limit| {
        f.core.handle(Request::Fs(FsRequest::ListFiles {
            project: project.id.clone(),
            offset,
            limit,
            session: None,
        }))
    };
    let Ok(Response::Fs(FsResponse::Files(list))) = page(1, Some(5)).await else {
        panic!("list_files failed");
    };
    assert_eq!(
        (list.paths, list.total),
        (vec!["b.rs".to_owned(), "src/c.rs".to_owned()], 3)
    );
    let Ok(Response::Fs(FsResponse::Files(list))) = page(0, Some(u32::MAX)).await else {
        panic!("list_files failed");
    };
    assert_eq!(
        list.paths.len(),
        3,
        "an oversized limit is capped, not refused"
    );
}

#[tokio::test]
async fn fake_write_conflicts_when_the_file_is_gone() {
    let fs = MemoryFs::default();
    let write = fs.write_file(
        "/w".into(),
        RelPath::parse("a").expect("path"),
        "x".into(),
        Some(1),
    );
    let err = write.await.expect_err("conflict");
    assert_eq!(err.code, ErrorCode::Conflict);
}

#[tokio::test]
async fn each_client_keeps_its_project_watched_until_it_lets_go() {
    let f = fixture();
    let a = add(&f.core, crate::test_path!("/work/a")).await;
    let b = add(&f.core, crate::test_path!("/work/b")).await;
    async fn open(client: &Client, id: &ProjectId) -> Result<Response, ProtocolError> {
        client
            .handle(Request::Projects(ProjectsRequest::Open { id: id.clone() }))
            .await
    }
    let (one, two, three) = (f.core.connect(), f.core.connect(), f.core.connect());
    open(&one, &a.id).await.expect("open a");
    open(&two, &b.id).await.expect("open b");
    open(&three, &b.id).await.expect("open b again");
    let mut watched = f.fs.watched_ids();
    watched.sort();
    assert_eq!(
        watched,
        vec![a.id.clone(), b.id.clone()],
        "one watch per project"
    );

    let mut events = f.core.subscribe();
    drop(two);
    assert_eq!(f.fs.watched_ids().len(), 2, "b is still held by three");
    drop(three);
    assert_eq!(f.fs.watched_ids(), vec![a.id.clone()]);
    let last = std::iter::from_fn(|| events.try_recv().ok()).last();
    assert_eq!(
        last,
        Some(Event::Projects(ProjectsEvent::Changed {
            open: vec![a.id.clone()]
        }))
    );

    // Switching projects lets go of the previous one.
    open(&one, &b.id).await.expect("switch");
    assert_eq!(f.fs.watched_ids(), vec![b.id]);
}

#[tokio::test]
async fn open_external_refuses_escapes_and_the_root() {
    let f = fixture();
    let p = add(&f.core, crate::test_path!("/w")).await;
    for (path, code) in [
        ("a/../../x", ErrorCode::Forbidden),
        ("C:/x", ErrorCode::Forbidden),
        ("/etc/passwd", ErrorCode::Forbidden),
        ("./", ErrorCode::BadRequest),
    ] {
        let r = f
            .core
            .handle(Request::Open(OpenRequest::External {
                project: p.id.clone(),
                path: path.into(),
                line: None,
            }))
            .await;
        assert_eq!(r.err().map(|e| e.code), Some(code), "{path:?}");
    }
    assert_eq!(f.opener.opened.lock().map(|o| o.len()).ok(), Some(0));
}

#[tokio::test]
async fn paths_the_person_changed_outside_the_frames_are_never_the_agents_alone() {
    let wt = Arc::new(crate::fakes::MemoryWorktrees::default());
    wt.put("/w", "a.rs", "a\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .worktrees(wt.clone())
        .build();
    let (project, session) = (ProjectId("p1".into()), SessionId("s1".into()));
    let direct = &core.inner.sessions.direct;
    let begun = direct.begin(&project, &session, "/w".into()).await;
    assert!(begun.is_ok(), "{begun:?}");
    let make = crate::fakes::tool("Bash", serde_json::json!({"command": "make"}));
    direct.tool_started(&session, "t1", &make).await;
    // A drop is imported while the agent's shell call runs.
    wt.put("/w", "img/a.png", "png");
    wt.put("/w", "out.o", "built");
    let imported = RelPath::parse("img").unwrap_or_else(|e| panic!("{e:?}"));
    core.person_changed(&project, &[imported]);
    assert!(direct.tool_ended(&session, "t1"));
    direct.catch_up(&session).await;
    let files = direct
        .files(&session)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let by: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.by)).collect();
    use crate::protocol::review::ChangedBy::{Agent, Both};
    assert_eq!(by, [("img/a.png", Both), ("out.o", Agent)]);
}

#[tokio::test]
async fn a_core_runs_something_while_a_shell_is_open() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .terminals(Arc::new(crate::fakes::EchoTerminals::default()))
        .build();
    let project = add(&core, crate::test_path!("/p")).await;
    assert!(!core.runs_anything());
    let open = serde_json::json!({"method": "terminals.open", "params": {"project": project.id.0, "size": {"cols": 80, "rows": 24}}});
    let Ok(Response::Terminals(TerminalsResponse::Opened { id })) = core.handle(req(open)).await
    else {
        panic!("no terminal");
    };
    assert!(core.runs_anything());
    let close = serde_json::json!({"method": "terminals.close", "params": {"id": id.0}});
    assert!(core.handle(req(close)).await.is_ok());
    assert!(!core.runs_anything());
}

#[tokio::test]
async fn a_terminal_can_run_a_program_instead_of_the_shell() {
    let terminals = Arc::new(crate::fakes::EchoTerminals::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .terminals(terminals.clone())
        .build();
    let project = add(&core, crate::test_path!("/p")).await;
    let open = |run: serde_json::Value| {
        req(serde_json::json!({"method": "terminals.open", "params": {
            "project": project.id.0, "size": {"cols": 80, "rows": 24}, "run": run}}))
    };
    let opened = core
        .handle(open(serde_json::json!(["cargo", "test", "a b"])))
        .await;
    let Ok(Response::Terminals(TerminalsResponse::Opened { id })) = opened else {
        panic!("not opened: {opened:?}");
    };
    let (ran, line) = terminals.commands.lock().unwrap_or_else(|e| e.into_inner())[0].clone();
    assert_eq!(ran, id);
    assert_eq!(line.program, PathBuf::from("cargo"));
    assert_eq!(line.args, ["test", "a b"]);
    assert_eq!(line.cwd, PathBuf::from(crate::test_path!("/p")));
    let empty = core.handle(open(serde_json::json!([]))).await;
    assert!(matches!(empty, Err(e) if e.code == ErrorCode::BadRequest));
}

#[tokio::test]
async fn a_link_outside_the_project_opens_anywhere_but_keys_and_ovras_data() {
    let fs = Arc::new(MemoryFs::default());
    let opener = Arc::new(RecordingOpener::default());
    let data = PathBuf::from("/Users/a/Library/Application Support/dev.ovra.app");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .opener(opener.clone())
        .data_dir(data.clone())
        .build();
    let read = |path: &str| {
        core.handle(Request::Fs(FsRequest::ReadOutside {
            path: path.to_owned(),
        }))
    };
    // An agent's scratchpad and a folder it made on purpose, by `~/` too.
    // The fake reads a file by the folder it is in, as the core asks.
    let scratch = "/private/tmp/claude-501/-Users-a/0223/scratchpad";
    fs.put(Path::new(scratch), "qa-1.md", "# QA");
    let home = Path::new(MemoryFs::HOME);
    fs.put(
        &home.join("Projects/spark/app-store"),
        "README.md",
        "# Store",
    );
    for (path, text) in [
        (format!("{scratch}/qa-1.md"), "# QA"),
        ("~/Projects/spark/app-store/README.md".to_owned(), "# Store"),
    ] {
        let Ok(Response::Fs(FsResponse::File(file))) = read(&path).await else {
            panic!("{path} not read")
        };
        assert_eq!(
            (file.path.as_str(), file.body),
            (path.as_str(), FileBody::Text { text: text.into() })
        );
    }

    // A folder answers as one and shows in the file manager.
    let folder = "~/Projects/spark/app-store/";
    let Ok(Response::Fs(FsResponse::Dir(listing))) = read(folder).await else {
        panic!("not a folder")
    };
    assert_eq!(listing.entries, []);
    let open = |request| core.handle(Request::Open(request));
    let reveal = OpenRequest::RevealOutside {
        path: folder.into(),
    };
    assert_eq!(open(reveal).await, Ok(Response::Ok(OkResponse::Ok)));
    let file = "~/Projects/spark/app-store/README.md";
    let default = OpenRequest::DefaultOutside { path: file.into() };
    assert_eq!(open(default).await, Ok(Response::Ok(OkResponse::Ok)));
    assert_eq!(
        *opener.revealed.lock().expect("lock"),
        [home.join("Projects/spark/app-store")]
    );

    // Judged where a link leads: a harmless name into `.ssh` is refused.
    fs.put(&home.join(".ssh"), "id_ed25519", "KEY");
    fs.put(Path::new("/Users/a/.aws"), "credentials", "KEY");
    fs.put(Path::new("/srv/app"), ".env", "KEY");
    fs.put(&data, "ovra.db", "DATA");
    fs.put(
        Path::new("/users/A/library/application support/DEV.OVRA.APP"),
        "ovra.db",
        "DATA",
    );
    fs.put(Path::new("/proc/self"), "environ", "KEY=1");
    fs.put(Path::new("/dev"), "zero", "");
    fs.put(home, ".claude.json", "{}");
    fs.put(
        &home.join("Library/Application Support/BraveSoftware/Brave-Browser/Default"),
        "Cookies",
        "",
    );
    // A folder beside Ovra's own data, whose name starts the same, opens.
    fs.put(
        Path::new("/Users/a/Library/Application Support/dev.ovra.app-old"),
        "a.md",
        "old",
    );
    let beside = "/Users/a/Library/Application Support/dev.ovra.app-old/a.md";
    assert!(read(beside).await.is_ok());
    fs.leads
        .lock()
        .expect("lock")
        .push((home.join("notes/plan.md"), home.join(".ssh/id_ed25519")));
    for refused in [
        "~/.ssh/id_ed25519",
        "~/notes/plan.md",
        "/Users/a/.aws/credentials",
        "/srv/app/.env",
        "/Users/a/Library/Application Support/dev.ovra.app/ovra.db",
        // Compared by whole names, in any letter case.
        "/users/A/library/application support/DEV.OVRA.APP/ovra.db",
        "/proc/self/environ",
        "/dev/zero",
        "~/.claude.json",
        "~/Library/Application Support/BraveSoftware/Brave-Browser/Default/Cookies",
    ] {
        assert_eq!(
            read(refused).await.err().map(|e| e.code),
            Some(ErrorCode::Forbidden),
            "{refused}"
        );
    }
    // Neither a folder nor a plain file (a pipe), anywhere.
    fs.specials
        .lock()
        .expect("lock")
        .insert(PathBuf::from("/srv/app/feed"));
    assert_eq!(
        read("/srv/app/feed").await.err().map(|e| e.code),
        Some(ErrorCode::Forbidden)
    );
    // A file swapped for a link to a key while it is read does not show.
    fs.put(Path::new("/srv/app"), "notes.md", "notes");
    fs.put(Path::new("/srv/app"), "clip.mov", "mov");
    for name in ["notes.md", "clip.mov"] {
        *fs.swap_on_read.lock().expect("lock") = Some((
            PathBuf::from(format!("/srv/app/{name}")),
            PathBuf::from("/srv/app/.env"),
        ));
        let path = format!("/srv/app/{name}");
        let got = if name.ends_with(".mov") {
            core.handle(Request::Fs(FsRequest::ReadPart {
                project: None,
                path,
                offset: 0,
            }))
            .await
        } else {
            read(&path).await
        };
        assert_eq!(
            got.err().map(|e| e.code),
            Some(ErrorCode::Forbidden),
            "{name}"
        );
        fs.leads.lock().expect("lock").pop();
    }
    let leaked = OpenRequest::RevealOutside {
        path: "~/notes/plan.md".into(),
    };
    assert!(open(leaked).await.is_err());
    for unplain in [
        "/",
        "~",
        "/tmp/../etc/passwd",
        "/tmp/a/./b.md",
        "/tmp//a",
        "tmp/a.md",
        "~user/a",
    ] {
        assert_eq!(
            read(unplain).await.err().map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{unplain}"
        );
    }
    assert_eq!(
        read("/nowhere/a.md").await.err().map(|e| e.code),
        Some(ErrorCode::NotFound)
    );
}
