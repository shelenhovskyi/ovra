use std::sync::Arc;

use serde_json::{Value, json};

use super::*;
use crate::fakes::{
    FakeExtensions, FakeLanguageServers, FakeNetProxy, MemoryAudit, MemoryProjects,
};
use crate::protocol::agents::ProjectAgentConfig;
use crate::protocol::audit::AuditRange;
use crate::protocol::ext::ExtResponse;
use crate::protocol::{Request, Response};
use crate::services::{AuditLog, ExtFolder, Extensions, ProjectStore};
use crate::test_path;

const ROOT: &str = test_path!("/work/app");
const DATA: &str = test_path!("/data");
const BEAT: &str = test_path!("/picked/beat");

fn saved(path: &str) -> Happened {
    Happened::FileSaved { path: path.into() }
}

fn sent(path: &str) -> Sent {
    Sent::new("app".into(), saved(path))
}

#[test]
fn events_during_a_run_are_folded_into_the_next_one() {
    let mut queue = Queue::default();
    let p1 = ProjectId("p1".into());
    assert!(queue.push("acme.beat", p1.clone(), sent("a")));
    assert_eq!(queue.next("acme.beat", 0).map(|e| e.len()), Some(1));
    // While it runs, more come: no second run starts.
    assert!(!queue.push("acme.beat", p1.clone(), sent("b")));
    assert!(!queue.push("acme.beat", p1.clone(), sent("c")));
    // Another extension runs at the same time.
    assert!(queue.push("acme.other", p1.clone(), sent("a")));
    let next = queue.next("acme.beat", 0).unwrap_or_default();
    let paths: Vec<_> = next.iter().map(|(_, s)| s.path.clone()).collect();
    assert_eq!(paths, [Some("b".into()), Some("c".into())]);
    assert_eq!(queue.next("acme.beat", 0), None);
    assert!(queue.push("acme.beat", p1.clone(), sent("d")));
    for n in 0..MAX_WAITING + 3 {
        queue.push("acme.beat", p1.clone(), sent(&n.to_string()));
    }
    let kept = queue.next("acme.beat", 0).unwrap_or_default();
    assert_eq!(kept.len(), MAX_WAITING);
    assert_eq!(kept[0].1.path.as_deref(), Some("3"));
    queue.stop("acme.beat");
    assert!(queue.push("acme.beat", p1, sent("e")));
}

#[test]
fn the_command_reads_the_project_name_and_what_happened() {
    let events = [
        sent("src/a.rs"),
        Sent::new(
            "app".into(),
            Happened::TaskStarted {
                title: "Fix login".into(),
            },
        ),
        Sent::new(
            "app".into(),
            Happened::TaskEnded {
                title: "Fix login".into(),
                how: Ended::Stopped,
            },
        ),
    ];
    assert_eq!(
        serde_json::to_value(events).unwrap_or_default(),
        json!([
            {"event": "file.saved", "project": "app", "path": "src/a.rs"},
            {"event": "task.started", "project": "app", "task": "Fix login"},
            {"event": "task.ended", "project": "app", "task": "Fix login", "ended": "stopped"},
        ])
    );
}

struct Test {
    core: Core,
    store: Arc<MemoryProjects>,
    servers: Arc<FakeLanguageServers>,
    ext: Arc<FakeExtensions>,
    net: Arc<FakeNetProxy>,
    audit: Arc<MemoryAudit>,
}

async fn setup(events: &[&str], background_sandbox: bool) -> Test {
    let store = Arc::new(MemoryProjects::default());
    let mut servers = FakeLanguageServers::default();
    if !background_sandbox {
        servers.background_sandbox = None;
    }
    let servers = Arc::new(servers);
    let ext = Arc::new(FakeExtensions::default());
    let net = Arc::new(FakeNetProxy::default());
    let audit = Arc::new(MemoryAudit::default());
    let manifest = json!({
        "id": "acme.beat", "name": "Beat", "version": "1.0.0",
        "background": {
            "events": events,
            "run": { "entry": "bin/beat.js", "interpreter": "node" },
            "hosts": ["api.example.com"]
        }
    });
    ext.put_folder(
        BEAT,
        &[
            ("ovra-extension.json", manifest.to_string().as_bytes()),
            ("bin/beat.js", b"".as_slice()),
        ],
    );
    let core = Core::builder("test")
        .projects(store.clone())
        .lsp(servers.clone())
        .extensions(ext.clone())
        .netproxy(net.clone())
        .audit(audit.clone())
        .fs(Arc::new(crate::fakes::MemoryFs::default()))
        .data_dir(DATA.into())
        .build();
    let t = Test {
        core,
        store,
        servers,
        ext,
        net,
        audit,
    };
    t.call(json!({"method": "projects.add", "params": {"root": ROOT}}))
        .await;
    let seen = match t
        .call(json!({"method": "ext.inspect", "params": {"folder": BEAT}}))
        .await
    {
        Response::Ext(ExtResponse::Inspected(i)) => i,
        other => panic!("unexpected {other:?}"),
    };
    t.call(json!({"method": "ext.add", "params": {"folder": BEAT, "hash": seen.hash}}))
        .await;
    t
}

impl Test {
    async fn call(&self, json: Value) -> Response {
        let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
        self.core
            .handle(request)
            .await
            .unwrap_or_else(|e| panic!("{e}"))
    }

    fn trust(&self) {
        let config = ProjectAgentConfig {
            fingerprint: "f".into(),
            items: Vec::new(),
        };
        assert!(self.store.set_trusted(&p1(), Some(config)).is_ok());
    }

    /// Saves `path` and waits until the event was handed out.
    async fn save(&self, path: &str) {
        if let Some(handed) = happened(&self.core, &p1(), saved(path)) {
            handed.await.unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Waits until `n` runs started, and until none goes on.
    async fn ran(&self, n: usize) -> Vec<BackgroundJob> {
        loop {
            let idle = self.core.ext().background.queue().running.is_empty();
            let jobs = self.servers.jobs();
            if jobs.len() >= n && idle {
                return jobs;
            }
            tokio::task::yield_now().await;
        }
    }

    fn failures(&self) -> Vec<(String, bool)> {
        self.audit
            .list(&p1(), AuditRange::default(), 100)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|e| match e.event {
                AuditEvent::ExtensionFailed {
                    reason, turned_off, ..
                } => Some((reason, turned_off)),
                _ => None,
            })
            .collect()
    }

    fn on(&self) -> bool {
        let accepted = self.ext.accepted().unwrap_or_default();
        accepted.extensions.get("acme.beat").is_some_and(|e| e.on)
    }
}

fn p1() -> ProjectId {
    ProjectId("p1".into())
}

#[tokio::test]
async fn a_saved_file_runs_the_command_with_its_own_proxy() {
    let t = setup(&["file.saved"], true).await;
    t.trust();
    let params = json!({"project": "p1", "path": "src/a.rs", "text": "x"});
    t.call(json!({"method": "fs.write_file", "params": params}))
        .await;
    let jobs = t.ran(1).await;
    let job = &jobs[0];
    assert_eq!(
        serde_json::from_slice::<Value>(&job.input).unwrap_or_default(),
        json!([{"event": "file.saved", "project": "app", "path": "src/a.rs"}])
    );
    let data = std::path::Path::new(DATA);
    assert_eq!(job.folder, data.join("extensions/acme.beat"));
    assert_eq!(job.data_dir, data.join("ext-data/acme.beat"));
    assert_eq!(
        (job.interpreter.as_str(), job.entry.as_str()),
        ("node", "bin/beat.js")
    );
    assert_eq!(job.avoid, [data.to_path_buf(), ROOT.into()]);
    assert!(!job.unsandboxed);
    let proxy = job.proxy.clone().map(|p| p.address);
    assert_eq!(proxy.as_deref(), Some("fake-proxy:ext-acme.beat-0"));
    let starts = t
        .net
        .starts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    assert_eq!(starts.len(), 1);
    assert_eq!((starts[0].1, starts[0].2, starts[0].3), (None, 1, 0));
    // Stopped once the run ended.
    assert!(
        t.net
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    );
}

#[tokio::test]
async fn nothing_runs_for_an_untrusted_project_or_an_event_it_does_not_want() {
    let untrusted = setup(&["file.saved"], true).await;
    untrusted.save("src/a.rs").await;
    let unwanted = setup(&["task.ended"], true).await;
    unwanted.trust();
    unwanted.save("src/a.rs").await;
    for t in [untrusted, unwanted] {
        assert!(t.core.ext().background.queue().running.is_empty());
        assert_eq!(t.servers.jobs(), []);
    }
}

#[tokio::test]
async fn without_a_sandbox_it_runs_only_by_choice_and_without_a_proxy() {
    let t = setup(&["file.saved"], false).await;
    t.trust();
    t.save("a").await;
    // Handed to its run, which runs nothing.
    t.ran(0).await;
    assert_eq!(t.servers.jobs(), []);
    t.call(json!({"method": "ext.set_unsandboxed", "params": {"id": "acme.beat", "on": true}}))
        .await;
    t.save("b").await;
    let jobs = t.ran(1).await;
    assert!(jobs[0].unsandboxed);
    assert_eq!(jobs[0].proxy, None);
    assert!(
        t.net
            .starts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    );
}

#[tokio::test]
async fn saves_during_a_run_go_to_the_next_run_together() {
    let t = setup(&["file.saved"], true).await;
    t.trust();
    let gate = t.servers.hold_jobs();
    t.save("a").await;
    while t.servers.jobs().is_empty() {
        tokio::task::yield_now().await;
    }
    t.save("b").await;
    t.save("c").await;
    // Both wait for the run that goes on.
    let waiting = t
        .core
        .ext()
        .background
        .queue()
        .waiting
        .get("acme.beat")
        .map(Vec::len);
    assert_eq!(waiting, Some(2));
    gate.add_permits(1);
    let jobs = t.ran(2).await;
    assert_eq!(jobs.len(), 2);
    let second: Value = serde_json::from_slice(&jobs[1].input).unwrap_or_default();
    let paths: Vec<&str> = second
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["path"].as_str())
        .collect();
    assert_eq!(paths, ["b", "c"]);
}

#[tokio::test]
async fn five_failures_in_a_row_write_activity_lines_and_turn_it_off() {
    let t = setup(&["file.saved"], true).await;
    t.trust();
    t.servers.fail_jobs(Some("it exited with code 1"));
    for n in 1..=4 {
        t.save("a").await;
        t.ran(n).await;
    }
    assert!(t.on());
    // A run that works clears the count.
    t.servers.fail_jobs(None);
    t.save("a").await;
    t.ran(5).await;
    t.servers.fail_jobs(Some("it exited with code 1"));
    for n in 6..=10 {
        t.save("a").await;
        t.ran(n).await;
    }
    let failures = t.failures();
    assert_eq!(failures.len(), 9);
    assert!(failures[..8].iter().all(|(_, off)| !off));
    assert_eq!(failures[8], ("it exited with code 1".into(), true));
    assert!(!t.on());
    // Off: nothing more runs, until the person turns it on again.
    t.save("a").await;
    t.ran(10).await;
    assert_eq!(t.servers.jobs().len(), 10);
    t.call(json!({"method": "ext.set", "params": {"id": "acme.beat", "on": true}}))
        .await;
    let accepted = t.ext.accepted().unwrap_or_default();
    assert_eq!(
        accepted.extensions.get("acme.beat").map(|e| e.failures),
        Some(0)
    );
}

#[tokio::test]
async fn removing_it_ends_its_run_and_drops_what_waited() {
    let t = setup(&["file.saved"], true).await;
    t.trust();
    let _gate = t.servers.hold_jobs();
    t.save("a").await;
    while t.servers.jobs().is_empty() {
        tokio::task::yield_now().await;
    }
    t.save("b").await;
    t.call(json!({"method": "ext.remove", "params": {"id": "acme.beat"}}))
        .await;
    {
        let queue = t.core.ext().background.queue();
        assert!(queue.running.is_empty() && queue.waiting.is_empty());
    }
    // Its proxy stops with the run.
    while !t
        .net
        .running
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
    {
        tokio::task::yield_now().await;
    }
    assert_eq!(t.servers.jobs().len(), 1);
}

impl Test {
    /// Starts a run held at its start, with an event waiting for the next.
    async fn mid_run(&self) -> Arc<tokio::sync::Semaphore> {
        let gate = self.servers.hold_jobs();
        self.save("a").await;
        while self.servers.jobs().is_empty() {
            tokio::task::yield_now().await;
        }
        self.save("b").await;
        gate
    }

    /// The run ended, its proxy with it, nothing waits and nothing more
    /// ran.
    async fn stopped(&self, gate: &tokio::sync::Semaphore) {
        {
            let queue = self.core.ext().background.queue();
            assert!(queue.running.is_empty() && queue.waiting.is_empty());
        }
        gate.add_permits(2);
        while !self
            .net
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            tokio::task::yield_now().await;
        }
        assert_eq!(self.ran(1).await.len(), 1);
    }
}

#[tokio::test]
async fn off_in_this_project_losing_trust_or_removing_it_ends_its_run() {
    let off_here = json!({"method": "ext.set_here", "params": {"id": "acme.beat", "project": "p1", "on": false}});
    let untrusted = json!({"method": "projects.trust", "params": {"id": "p1", "trusted": false}});
    let removed = json!({"method": "projects.remove", "params": {"id": "p1"}});
    for request in [off_here, untrusted, removed] {
        let t = setup(&["file.saved"], true).await;
        t.trust();
        let gate = t.mid_run().await;
        t.call(request).await;
        t.stopped(&gate).await;
    }
}

#[tokio::test]
async fn taking_back_run_without_the_sandbox_ends_its_run() {
    let t = setup(&["file.saved"], false).await;
    t.trust();
    let unsandboxed = |on: bool| json!({"method": "ext.set_unsandboxed", "params": {"id": "acme.beat", "on": on}});
    t.call(unsandboxed(true)).await;
    let gate = t.mid_run().await;
    t.call(unsandboxed(false)).await;
    t.stopped(&gate).await;
}

#[tokio::test]
async fn files_changed_behind_its_back_skip_the_next_run() {
    let t = setup(&["file.saved"], true).await;
    t.trust();
    let gate = t.mid_run().await;
    let changed = t.ext.list().into_iter().find_map(|l| l.read.ok());
    let changed = changed.map(|f| ExtFolder {
        hash: "changed".into(),
        ..f
    });
    t.ext
        .put_installed("acme.beat", changed.ok_or_else(String::new));
    gate.add_permits(2);
    assert_eq!(t.ran(1).await.len(), 1);
}

#[tokio::test]
async fn a_run_waits_for_its_extension_s_turn() {
    let t = setup(&["file.saved"], true).await;
    t.trust();
    // A cut-off run whose command is still being killed holds the turn.
    let turn = t
        .core
        .ext()
        .background
        .queue()
        .turns
        .entry("acme.beat".into())
        .or_default()
        .clone();
    let held = turn.lock_owned().await;
    t.save("a").await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert!(
        t.servers.jobs().is_empty(),
        "no run before the turn is free"
    );
    drop(held);
    assert_eq!(t.ran(1).await.len(), 1);
}

#[tokio::test]
async fn turning_one_project_off_runs_again_with_only_the_others_events() {
    let t = setup(&["file.saved"], true).await;
    t.trust();
    t.call(json!({"method": "projects.add", "params": {"root": test_path!("/work/web")}}))
        .await;
    let p2 = ProjectId("p2".into());
    let config = ProjectAgentConfig {
        fingerprint: "f".into(),
        items: Vec::new(),
    };
    assert!(t.store.set_trusted(&p2, Some(config)).is_ok());
    let gate = t.servers.hold_jobs();
    t.save("a").await;
    while t.servers.jobs().is_empty() {
        tokio::task::yield_now().await;
    }
    if let Some(handed) = happened(&t.core, &p2, saved("b")) {
        handed.await.unwrap_or_else(|e| panic!("{e}"));
    }
    let off = json!({"method": "ext.set_here", "params": {"id": "acme.beat", "project": "p1", "on": false}});
    t.call(off).await;
    // The held run was cut off: the next starts without it ending.
    while t.servers.jobs().len() < 2 {
        tokio::task::yield_now().await;
    }
    gate.add_permits(2);
    let jobs = t.ran(2).await;
    assert_eq!(jobs.len(), 2);
    assert_eq!(
        serde_json::from_slice::<Value>(&jobs[1].input).unwrap_or_default(),
        json!([{"event": "file.saved", "project": "web", "path": "b"}])
    );
}
