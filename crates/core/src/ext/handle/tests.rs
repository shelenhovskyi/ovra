use std::sync::Arc;

use serde_json::{Value, json};

use super::on_in;
use crate::Core;
use crate::fakes::{FakeExtensions, MemoryProjects};
use crate::protocol::agents::ProjectAgentConfig;
use crate::protocol::ext::{ExtEvent, ExtResponse, ExtRow, ExtState, Inspected};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, Event, ProtocolError, Request, Response};
use crate::services::{ExtFolder, Extensions, ProjectStore};
use crate::test_path;

const V1: &str = test_path!("/picked/csv-1");
const V2: &str = test_path!("/picked/csv-2");

fn manifest(version: &str, files: &[&str]) -> Vec<u8> {
    json!({
        "id": "acme.csv-table",
        "name": "CSV table",
        "version": version,
        "description": "Shows .csv files as a table.",
        "viewers": [{ "title": "Table", "files": files, "entry": "view/index.html" }]
    })
    .to_string()
    .into_bytes()
}

struct Test {
    core: Core,
    ext: Arc<FakeExtensions>,
    store: Arc<MemoryProjects>,
    events: tokio::sync::broadcast::Receiver<Event>,
}

fn setup() -> Test {
    let ext = Arc::new(FakeExtensions::default());
    ext.put_folder(
        V1,
        &[
            ("ovra-extension.json", &manifest("1.2.0", &["*.csv"])),
            ("view/index.html", b"<p>"),
        ],
    );
    let store = Arc::new(MemoryProjects::default());
    let core = Core::builder("test")
        .projects(store.clone())
        .extensions(ext.clone())
        .build();
    let events = core.subscribe();
    Test {
        core,
        ext,
        store,
        events,
    }
}

impl Test {
    async fn call(&self, method: &str, params: Value) -> Result<Response, ProtocolError> {
        let request: Request = serde_json::from_value(json!({"method": method, "params": params}))
            .unwrap_or_else(|e| panic!("{e}"));
        self.core.handle(request).await
    }

    async fn inspect(&self, folder: &str) -> Inspected {
        match self.call("ext.inspect", json!({"folder": folder})).await {
            Ok(Response::Ext(ExtResponse::Inspected(i))) => i,
            other => panic!("unexpected {other:?}"),
        }
    }

    async fn add(&self, folder: &str) -> Inspected {
        let seen = self.inspect(folder).await;
        let added = self
            .call("ext.add", json!({"folder": folder, "hash": seen.hash}))
            .await;
        assert!(added.is_ok(), "{added:?}");
        seen
    }

    async fn rows(&self) -> Vec<ExtRow> {
        match self.call("ext.list", json!({"project": "p1"})).await {
            Ok(Response::Ext(ExtResponse::List(rows))) => rows,
            other => panic!("unexpected {other:?}"),
        }
    }

    async fn must(&self, method: &str, params: Value) {
        let answer = self.call(method, params).await;
        assert!(answer.is_ok(), "{method}: {answer:?}");
    }

    fn changes(&mut self) -> usize {
        std::iter::from_fn(|| self.events.try_recv().ok())
            .filter(|e| *e == Event::Ext(ExtEvent::Changed))
            .count()
    }
}

fn code(answer: Result<Response, ProtocolError>) -> ErrorCode {
    match answer {
        Err(e) => e.code,
        Ok(r) => panic!("expected an error, got {r:?}"),
    }
}

#[tokio::test]
async fn a_new_extension_asks_and_is_on_once_added() {
    let mut t = setup();
    let seen = t.inspect(V1).await;
    assert!(seen.asks);
    assert_eq!(seen.replaces, None);
    assert_eq!(t.rows().await, []);
    assert_eq!(t.changes(), 0);

    t.add(V1).await;
    assert_eq!(t.changes(), 1);
    insta::assert_json_snapshot!(t.rows().await, @r#"
    [
      {
        "id": "acme.csv-table",
        "name": "CSV table",
        "version": "1.2.0",
        "description": "Shows .csv files as a table.",
        "sentences": [
          "Shows .csv files you open as \"Table\". It sees only that file."
        ],
        "on": true,
        "off_here": false,
        "state": "ready",
        "needs_sandbox": false,
        "unsandboxed": false,
        "screens_off": "app"
      }
    ]
    "#);
}

#[tokio::test]
async fn add_needs_the_hash_the_person_saw_and_a_full_path() {
    let t = setup();
    let wrong = t.call("ext.add", json!({"folder": V1, "hash": "00"})).await;
    assert_eq!(code(wrong), ErrorCode::Conflict);
    let relative = t
        .call("ext.inspect", json!({"folder": "picked/csv-1"}))
        .await;
    assert_eq!(code(relative), ErrorCode::BadRequest);
    assert_eq!(t.rows().await, []);
}

#[tokio::test]
async fn an_update_that_adds_nothing_keeps_the_persons_switches() {
    let t = setup();
    t.add(V1).await;
    t.must("ext.set", json!({"id": "acme.csv-table", "on": false}))
        .await;
    t.must(
        "ext.set_here",
        json!({"id": "acme.csv-table", "project": "p1", "on": false}),
    )
    .await;
    t.ext.put_folder(
        V2,
        &[("ovra-extension.json", &manifest("1.3.0", &["*.csv"]))],
    );

    let seen = t.add(V2).await;
    assert!(!seen.asks);
    assert_eq!(seen.replaces.as_deref(), Some("1.2.0"));
    let row = &t.rows().await[0];
    assert_eq!(
        (row.version.as_str(), row.on, row.off_here, row.state),
        ("1.3.0", false, true, ExtState::Ready)
    );
}

#[tokio::test]
async fn an_update_that_reaches_further_asks_again() {
    let t = setup();
    t.add(V1).await;
    t.ext.put_folder(
        V2,
        &[(
            "ovra-extension.json",
            &manifest("1.3.0", &["*.csv", "*.tsv"]),
        )],
    );
    let seen = t.inspect(V2).await;
    assert!(seen.asks);
    assert_eq!(seen.replaces.as_deref(), Some("1.2.0"));
}

#[tokio::test]
async fn remove_acts_at_once_and_undo_puts_it_back_as_it_was() {
    let mut t = setup();
    t.add(V1).await;
    t.must(
        "ext.set_here",
        json!({"id": "acme.csv-table", "project": "p1", "on": false}),
    )
    .await;
    t.changes();
    t.must("ext.remove", json!({"id": "acme.csv-table"})).await;
    assert_eq!(t.rows().await, []);
    assert!(t.ext.accepted().unwrap_or_default().extensions.is_empty());

    t.must("ext.undo_remove", json!({"id": "acme.csv-table"}))
        .await;
    let row = &t.rows().await[0];
    assert_eq!((row.on, row.off_here), (true, true));
    assert_eq!(t.changes(), 2);
    let again = t
        .call("ext.undo_remove", json!({"id": "acme.csv-table"}))
        .await;
    assert_eq!(code(again), ErrorCode::NotFound);
}

#[tokio::test]
async fn changed_or_unknown_folders_stay_off_and_cannot_be_switched() {
    let t = setup();
    let seen = t.add(V1).await;
    let mut read = t.ext.inspect(V1.as_ref()).unwrap_or_else(|e| panic!("{e}"));
    read.hash = format!("{}0", seen.hash);
    t.ext.put_installed("acme.csv-table", Ok(read.clone()));
    let mut stranger = read;
    stranger.manifest.id = "acme.stranger".into();
    t.ext.put_installed("acme.stranger", Ok(stranger));
    t.ext
        .put_installed("acme.broken", Err("view/x is a link".into()));

    let rows = t.rows().await;
    let states: Vec<_> = rows
        .iter()
        .map(|r| (r.id.as_str(), r.on, r.state, r.problem.as_deref()))
        .collect();
    assert_eq!(
        states,
        [
            (
                "acme.broken",
                false,
                ExtState::Unreadable,
                Some("view/x is a link")
            ),
            ("acme.csv-table", false, ExtState::Changed, None),
            ("acme.stranger", false, ExtState::Changed, None),
        ]
    );
    for (id, why) in [
        ("acme.csv-table", ErrorCode::Conflict),
        ("acme.stranger", ErrorCode::NotFound),
    ] {
        let set = t.call("ext.set", json!({"id": id, "on": true})).await;
        assert_eq!(code(set), why, "{id}");
    }
}

#[tokio::test]
async fn on_in_a_project_needs_the_switch_trust_and_the_same_files() {
    let t = setup();
    let p1 = ProjectId("p1".into());
    t.must("projects.add", json!({"root": test_path!("/work/a")}))
        .await;
    let seen = t.add(V1).await;
    let id = "acme.csv-table";
    let on = |t: &Test| -> Vec<String> {
        on_in(&t.core, &p1)
            .into_iter()
            .map(|e| e.manifest.id)
            .collect()
    };
    assert!(on(&t).is_empty(), "an untrusted project");

    let config = ProjectAgentConfig {
        fingerprint: "f".into(),
        items: Vec::new(),
    };
    assert!(t.store.set_trusted(&p1, Some(config)).is_ok());
    assert_eq!(on(&t), [id]);

    t.must(
        "ext.set_here",
        json!({"id": id, "project": "p1", "on": false}),
    )
    .await;
    assert!(on(&t).is_empty(), "off in this project");
    t.must(
        "ext.set_here",
        json!({"id": id, "project": "p1", "on": true}),
    )
    .await;
    t.must("ext.set", json!({"id": id, "on": false})).await;
    assert!(on(&t).is_empty(), "switched off");
    t.must("ext.set", json!({"id": id, "on": true})).await;
    assert_eq!(on(&t), [id]);

    let read = t.ext.inspect(V1.as_ref()).unwrap_or_else(|e| panic!("{e}"));
    let changed = ExtFolder {
        hash: format!("{}0", seen.hash),
        ..read
    };
    t.ext.put_installed(id, Ok(changed));
    assert!(on(&t).is_empty(), "its files changed");
}
