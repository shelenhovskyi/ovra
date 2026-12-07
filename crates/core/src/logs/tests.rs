use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::fakes::{MemoryFs, MemoryProjects};
use crate::protocol::Request;

fn src(project: &str, session: Option<&str>, key: &str) -> NewSource {
    NewSource {
        project: ProjectId(project.into()),
        session: session.map(|s| SessionId(s.into())),
        kind: LogSourceKind::Server,
        key: key.into(),
        label: key.into(),
    }
}

fn all(project: &str) -> Owners {
    Owners {
        project: ProjectId(project.into()),
        sessions: None,
        own: true,
    }
}

fn texts(page: &LogsPage) -> Vec<(u64, &str)> {
    page.entries
        .iter()
        .map(|e| (e.n, e.text.as_str()))
        .collect()
}

#[test]
fn lines_of_all_sources_are_numbered_in_one_order() {
    let logs = Logs::default();
    let web = logs.add(src("p1", None, "web"), None);
    let api = logs.add(src("p1", Some("s1"), "api"), None);
    logs.push(&web, None, "one\ntwo");
    logs.push(&api, None, "three");
    logs.push(&web, None, "four\n\n");
    let page = logs.page(&all("p1"), &LogQuery::default());
    assert_eq!(
        texts(&page),
        [(1, "one"), (2, "two"), (3, "three"), (4, "four")]
    );
    assert_eq!(page.next, 4);
    assert_eq!(page.sources.len(), 2);
    // Another project sees none of it.
    assert!(
        logs.page(&all("p2"), &LogQuery::default())
            .entries
            .is_empty()
    );
}

#[test]
fn without_since_a_page_is_the_last_lines_and_since_goes_on_from_there() {
    let logs = Logs::default();
    let web = logs.add(src("p1", None, "web"), None);
    for n in 1..=5 {
        logs.push(&web, None, &format!("line {n}"));
    }
    let last = |since, limit| LogQuery {
        since,
        limit: Some(limit),
        ..LogQuery::default()
    };
    let tail = logs.page(&all("p1"), &last(None, 2));
    assert_eq!(texts(&tail), [(4, "line 4"), (5, "line 5")]);
    let first = logs.page(&all("p1"), &last(Some(0), 2));
    assert_eq!(
        (texts(&first), first.next),
        (vec![(1, "line 1"), (2, "line 2")], 2)
    );
    let rest = logs.page(&all("p1"), &last(Some(first.next), 10));
    assert_eq!((rest.entries.len(), rest.next), (3, 5));
}

#[test]
fn filters_by_source_level_and_text_ignoring_case() {
    let logs = Logs::default();
    let web = logs.add(src("p1", None, "web"), None);
    let api = logs.add(src("p1", None, "api"), None);
    logs.push(&web, None, "error: Cannot find module 'x'");
    logs.push(&web, None, "ready in 300 ms");
    logs.push(&api, Some(LogLevel::Warning), "slow query");
    let read = |query: LogQuery| texts(&logs.page(&all("p1"), &query)).len();
    let warnings = LogQuery {
        level: Some(LogLevel::Warning),
        ..LogQuery::default()
    };
    assert_eq!(read(warnings), 2);
    let api_only = LogQuery {
        source: Some(api.clone()),
        ..LogQuery::default()
    };
    assert_eq!(read(api_only), 1);
    let grep = LogQuery {
        grep: Some("CANNOT".into()),
        ..LogQuery::default()
    };
    assert_eq!(read(grep), 1);
}

#[test]
fn a_task_sees_its_sessions_and_the_projects_own_only_when_it_works_there() {
    let logs = Logs::default();
    let own = logs.add(src("p1", None, "web"), None);
    let mine = logs.add(src("p1", Some("s1"), "api"), None);
    let other = logs.add(src("p1", Some("s2"), "db"), None);
    for id in [&own, &mine, &other] {
        logs.push(id, None, id);
    }
    let task = |own| Owners {
        project: ProjectId("p1".into()),
        sessions: Some(vec![SessionId("s1".into())]),
        own,
    };
    let copy = logs.page(&task(false), &LogQuery::default());
    assert_eq!(texts(&copy), [(2, "server:api")]);
    assert_eq!(copy.sources.len(), 1);
    let folder = logs.page(&task(true), &LogQuery::default());
    assert_eq!(texts(&folder), [(1, "server:web"), (2, "server:api")]);
}

#[test]
fn lines_are_cleaned_and_a_ring_keeps_its_newest_text() {
    let logs = Logs::default();
    let web = logs.add(src("p1", None, "web"), None);
    logs.push(&web, None, "\u{1b}[31mred\u{1b}[0m \u{202e}hidden");
    let page = logs.page(&all("p1"), &LogQuery::default());
    assert_eq!(texts(&page), [(1, "red hidden")]);
    let big = "x".repeat(MAX_LINE_BYTES * 2);
    for _ in 0..(MAX_RING_BYTES / MAX_LINE_BYTES + 10) {
        logs.push(&web, None, &big);
    }
    let inner = logs.lock();
    let ring = inner.rings.values().next().expect("a ring");
    assert!(ring.bytes <= MAX_RING_BYTES);
    assert!(ring.lines.iter().all(|e| e.text.len() <= MAX_LINE_BYTES));
    assert_eq!(inner.bytes, ring.bytes);
}

#[test]
fn a_source_added_again_keeps_its_lines_and_ended_ones_stay_listed() {
    let logs = Logs::default();
    let web = logs.add(src("p1", None, "web"), None);
    logs.push(&web, None, "first run");
    logs.end(&web);
    let page = logs.page(&all("p1"), &LogQuery::default());
    assert!(page.sources[0].ended);
    assert_eq!(logs.add(src("p1", None, "web"), None), web);
    logs.push(&web, None, "second run");
    let page = logs.page(&all("p1"), &LogQuery::default());
    assert!(!page.sources[0].ended);
    assert_eq!(page.entries.len(), 2);
    // Lines of a source never added go nowhere.
    logs.push("server:nope", None, "lost");
    assert_eq!(logs.page(&all("p1"), &LogQuery::default()).entries.len(), 2);
}

#[test]
fn levels_come_from_what_tools_print_first() {
    for (text, level) in [
        ("error: could not compile `ovra`", LogLevel::Error),
        ("error[E0308]: mismatched types", LogLevel::Error),
        ("ERROR [app] request failed", LogLevel::Error),
        ("thread 'main' panicked at src/main.rs:3:5", LogLevel::Error),
        ("Traceback (most recent call last):", LogLevel::Error),
        ("Uncaught TypeError: x is undefined", LogLevel::Error),
        ("warning: unused variable `x`", LogLevel::Warning),
        ("[WARN] slow", LogLevel::Warning),
        ("DEBUG pool size 4", LogLevel::Debug),
        ("Found 0 errors and 0 warnings", LogLevel::Info),
        ("ready in 300 ms", LogLevel::Info),
    ] {
        assert_eq!(guess_level(text), level, "{text}");
    }
}

#[derive(Debug, Default)]
struct Lines(Mutex<Vec<String>>);

impl Pull for Lines {
    fn pull(&self, _: &Core) -> Vec<(Option<LogLevel>, String)> {
        let mut lines = self.0.lock().expect("lines");
        lines.drain(..).map(|l| (None, l)).collect()
    }
}

async fn core_with_project() -> (Core, ProjectId) {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .build();
    let added = core
        .handle(
            serde_json::from_value(
                json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
            )
            .expect("request"),
        )
        .await
        .expect("added");
    let Response::Projects(crate::protocol::projects::ProjectsResponse::Project(p)) = added else {
        panic!("not a project: {added:?}");
    };
    (core, p.id)
}

#[tokio::test]
async fn pulled_sources_are_asked_before_a_read_over_the_protocol() {
    let (core, project) = core_with_project().await;
    let lines = Arc::new(Lines::default());
    let id = core.logs().add(
        NewSource {
            project: project.clone(),
            session: None,
            kind: LogSourceKind::Run,
            key: "ovra-run-1".into(),
            label: "Run the tests".into(),
        },
        Some(lines.clone()),
    );
    lines
        .0
        .lock()
        .expect("lines")
        .push("test a ... FAILED".into());
    let request: Request = serde_json::from_value(
        json!({"method": "logs.read", "params": {"project": project, "level": "info"}}),
    )
    .expect("request");
    let Response::Logs(LogsResponse::Page(page)) = core.handle(request).await.expect("page") else {
        panic!("not a page");
    };
    assert_eq!(page.entries[0].source, id);
    assert_eq!(page.entries[0].text, "test a ... FAILED");
    // Asked once: the line is not handed over twice.
    let again = core
        .logs_page(&project, None, &LogQuery::default())
        .expect("page");
    assert_eq!(again.entries.len(), 1);
    let unknown = core.logs_page(&ProjectId("nope".into()), None, &LogQuery::default());
    assert!(unknown.is_err());
}

#[test]
fn an_ended_source_goes_once_its_last_line_is_gone() {
    let logs = Logs::default();
    let quiet = logs.add(src("p1", None, "quiet"), None);
    logs.end(&quiet);
    assert!(
        logs.page(&all("p1"), &LogQuery::default())
            .sources
            .is_empty()
    );
    let old = logs.add(src("p1", None, "old"), None);
    logs.push(&old, None, "first");
    logs.end(&old);
    let web = logs.add(src("p1", None, "web"), None);
    let line = "x".repeat(1000);
    for _ in 0..(MAX_RING_BYTES / 1000 + 1) {
        logs.push(&web, None, &line);
    }
    let page = logs.page(&all("p1"), &LogQuery::default());
    let ids: Vec<&str> = page.sources.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["server:web"]);
    assert_eq!(logs.lock().sources.len(), 1);
}

#[test]
fn an_ended_source_still_to_be_pulled_stays_when_its_lines_are_gone() {
    let logs = Logs::default();
    let run = logs.add(src("p1", None, "run"), Some(Arc::new(Lines::default())));
    logs.push(&run, None, "first");
    logs.end(&run);
    let web = logs.add(src("p1", None, "web"), None);
    let line = "x".repeat(1000);
    for _ in 0..(MAX_RING_BYTES / 1000 + 1) {
        logs.push(&web, None, &line);
    }
    assert!(logs.lock().sources.iter().any(|s| s.info.id == run));
}

#[tokio::test]
async fn a_runs_log_is_read_in_whole_lines_a_bounded_amount_at_a_time() {
    let runs = Arc::new(crate::fakes::FakeLongRuns::default());
    let core = Core::builder("test").long_runs(runs.clone()).build();
    let log = std::path::PathBuf::from(crate::test_path!("/data/r1.log"));
    let line = crate::services::CommandLine {
        program: "/bin/sh".into(),
        args: Vec::new(),
        env: Vec::new(),
        cwd: crate::test_path!("/work").into(),
    };
    assert!(
        crate::services::LongRuns::start(&*runs, "r1", line, log.clone(), Box::new(|_| {})).is_ok()
    );
    let pull = sources::RunLog::new(log, None);
    // A character split at a batch's end waits for its rest.
    let split = format!("{}é", "a".repeat(sources::RUN_BATCH - 1));
    runs.write("r1", &split);
    let first: usize = pull.pull(&core).iter().map(|(_, t)| t.len()).sum();
    assert_eq!(first, sources::RUN_BATCH - 1);
    // A run far ahead of its readers is caught up over several pulls.
    runs.write("r1", &"é".repeat(sources::RUN_PULL * 2));
    let taken: usize = pull.pull(&core).iter().map(|(_, t)| t.len()).sum();
    assert!(taken >= sources::RUN_PULL, "{taken}");
    assert!(taken <= sources::RUN_PULL + sources::RUN_BATCH, "{taken}");
    let rest: usize = pull.pull(&core).iter().map(|(_, t)| t.len()).sum();
    assert!(rest > 0);
}

/// Docker as a test drives it: the sinks of watched roots, or a refusal.
#[derive(Debug, Default)]
struct Docker {
    watched: Mutex<Vec<(std::path::PathBuf, Arc<dyn crate::services::ContainerSink>)>>,
    missing: std::sync::atomic::AtomicBool,
}

impl crate::services::Containers for Docker {
    fn watch(
        &self,
        root: &std::path::Path,
        sink: Arc<dyn crate::services::ContainerSink>,
    ) -> Result<()> {
        if self.missing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(ProtocolError::new(ErrorCode::Unavailable, "no docker"));
        }
        self.watched
            .lock()
            .expect("watched")
            .push((root.to_owned(), sink));
        Ok(())
    }
}

fn container(name: &str, service: &str, running: bool) -> crate::services::ContainerInfo {
    crate::services::ContainerInfo {
        name: name.into(),
        service: service.into(),
        running,
    }
}

#[tokio::test(start_paused = true)]
async fn compose_containers_join_the_projects_log_once_someone_reads_it() {
    let docker = Arc::new(Docker::default());
    docker
        .missing
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .containers(docker.clone())
        .build();
    let added = core
        .handle(
            serde_json::from_value(
                json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
            )
            .expect("request"),
        )
        .await
        .expect("added");
    let Response::Projects(crate::protocol::projects::ProjectsResponse::Project(p)) = added else {
        panic!("not a project: {added:?}");
    };
    let read = || core.logs_page(&p.id, None, &LogQuery::default());

    // No docker: asked again only after a while.
    assert!(read().is_ok());
    docker
        .missing
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(read().is_ok());
    assert!(docker.watched.lock().expect("watched").is_empty());
    tokio::time::advance(std::time::Duration::from_secs(301)).await;
    assert!(read().is_ok());
    assert!(read().is_ok());
    let sink = {
        let watched = docker.watched.lock().expect("watched");
        assert_eq!(watched.len(), 1, "watched once");
        assert_eq!(watched[0].0, std::path::PathBuf::from(&p.root));
        watched[0].1.clone()
    };

    sink.containers(vec![
        container("a-db-1", "db", true),
        container("a-old-1", "old", false),
    ]);
    sink.output("a-db-1", "ERROR: relation \"users\" does not exist".into());
    sink.output("a-old-1", "not running, not kept".into());
    let page = read().expect("page");
    let labels: Vec<&str> = page.sources.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(labels, ["db"]);
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].source, "container:a-db-1");
    assert_eq!(page.entries[0].level, LogLevel::Error);

    // It stops: its source ends with a line that says so.
    sink.containers(vec![container("a-db-1", "db", false)]);
    let page = read().expect("page");
    assert_eq!(
        page.entries.last().map(|e| e.text.as_str()),
        Some("Stopped")
    );
    assert!(page.sources.iter().all(|s| s.ended));

    // Its last lines may come after the list said it stopped; when it runs
    // again its source comes back with its lines.
    sink.output("a-db-1", "exited with code 1".into());
    sink.containers(vec![container("a-db-1", "db", true)]);
    sink.output("a-db-1", "ready".into());
    let page = read().expect("page");
    let texts: Vec<&str> = page.entries.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts[1..], ["Stopped", "exited with code 1", "ready"]);
    assert!(page.sources.iter().all(|s| !s.ended));
}

#[test]
fn a_profiled_run_shows_its_output_but_not_its_profile() {
    let runs = Arc::new(crate::fakes::FakeLongRuns::default());
    let core = Core::builder("test").long_runs(runs.clone()).build();
    let log = std::path::PathBuf::from(crate::test_path!("/data/r1.log"));
    let line = crate::services::CommandLine {
        program: "/bin/sh".into(),
        args: Vec::new(),
        env: Vec::new(),
        cwd: crate::test_path!("/work").into(),
    };
    assert!(
        crate::services::LongRuns::start(&*runs, "r1", line, log.clone(), Box::new(|_| {})).is_ok()
    );
    let marker = crate::agents::profile::MARKER;
    let pull = sources::RunLog::new(log, Some(marker));
    runs.write(
        "r1",
        &format!("bench done\n\n{marker}\n{{\"shared\": 1}}\n"),
    );
    let text: String = pull.pull(&core).into_iter().map(|(_, t)| t).collect();
    assert_eq!(text, "bench done\n\n");
    runs.write("r1", "more\n");
    assert!(pull.pull(&core).is_empty());
}
