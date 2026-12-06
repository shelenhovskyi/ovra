use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};

use super::ScreensHere;
use crate::Core;
use crate::fakes::{FakeExtensions, MemoryFs, MemoryProjects};
use crate::protocol::ext::{ExtResponse, ExtViewer, ScreensOff};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, Event, Request, Response};
use crate::test_path;

const ROOT: &str = test_path!("/work/a");
const PICKED: &str = test_path!("/picked/csv");
const ID: &str = "acme.csv-table";

fn manifest(writes: bool) -> Vec<u8> {
    json!({
        "id": ID, "name": "CSV table", "version": "1.0.0",
        "viewers": [
            { "title": "Table", "files": ["*.csv"], "entry": "view/index.html", "writes": writes },
            { "title": "Chart", "files": ["*.csv"], "entry": "view/chart.html" }
        ],
        "settings": [
            { "key": "sep", "title": "Separator", "type": "text", "default": "," },
            { "key": "plain", "title": "Plain", "type": "switch" }
        ]
    })
    .to_string()
    .into_bytes()
}

struct Test {
    core: Core,
    ext: Arc<FakeExtensions>,
    fs: Arc<MemoryFs>,
    p1: ProjectId,
    events: tokio::sync::broadcast::Receiver<Event>,
}

async fn setup(writes: bool) -> Test {
    let ext = Arc::new(FakeExtensions::default());
    ext.put_folder(
        PICKED,
        &[
            ("ovra-extension.json", &manifest(writes)),
            ("view/index.html", b"<p>table</p>"),
        ],
    );
    let fs = Arc::new(MemoryFs::default());
    let ext_service = ext.clone();
    fs.put(Path::new(ROOT), "data/a.csv", "a,b\n1,2\n");
    fs.put(Path::new(ROOT), "data/a.txt", "text");
    fs.put(Path::new(ROOT), ".git/b.csv", "x");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .extensions(ext_service)
        .fs(fs.clone())
        .build();
    let t = Test {
        events: core.subscribe(),
        core,
        ext: ext.clone(),
        fs,
        p1: ProjectId("p1".into()),
    };
    t.call("projects.add", json!({"root": ROOT})).await;
    let Response::Ext(ExtResponse::Inspected(seen)) =
        t.call("ext.inspect", json!({"folder": PICKED})).await
    else {
        panic!("not inspected");
    };
    t.call("ext.add", json!({"folder": PICKED, "hash": seen.hash}))
        .await;
    t
}

/// The person adds a new copy of the extension: its manifest from
/// `manifest(writes)` and its page saying `page`.
async fn update(t: &Test, writes: bool, page: &[u8]) {
    let folder = test_path!("/picked/csv-2");
    t.ext.put_folder(
        folder,
        &[
            ("ovra-extension.json", &manifest(writes)),
            ("view/index.html", page),
        ],
    );
    let Response::Ext(ExtResponse::Inspected(seen)) =
        t.call("ext.inspect", json!({"folder": folder})).await
    else {
        panic!("not inspected");
    };
    t.call("ext.add", json!({"folder": folder, "hash": seen.hash}))
        .await;
}

impl Test {
    async fn call(&self, method: &str, params: Value) -> Response {
        let request: Request = serde_json::from_value(json!({"method": method, "params": params}))
            .unwrap_or_else(|e| panic!("{e}"));
        self.core
            .handle(request)
            .await
            .unwrap_or_else(|e| panic!("{method}: {e:?}"))
    }

    async fn viewers(&self, path: &str) -> Vec<ExtViewer> {
        match self
            .call("ext.viewers", json!({"project": "p1", "path": path}))
            .await
        {
            Response::Ext(ExtResponse::Viewers(v)) => v,
            other => panic!("{other:?}"),
        }
    }

    async fn screens_off(&self) -> Option<ScreensOff> {
        match self.call("ext.list", json!({})).await {
            Response::Ext(ExtResponse::List(rows)) => rows[0].screens_off,
            other => panic!("{other:?}"),
        }
    }

    async fn open(&self, unsaved: Option<&str>) -> u64 {
        self.core
            .open_screen(&self.p1, "data/a.csv", ID, unsaved.map(Into::into), theme())
            .await
            .unwrap_or_else(|e| panic!("{e:?}"))
            .n
    }

    fn changed_events(&mut self) -> usize {
        std::iter::from_fn(|| self.events.try_recv().ok())
            .filter(|e| matches!(e, Event::Ext(_)))
            .count()
    }
}

fn theme() -> BTreeMap<String, String> {
    BTreeMap::from([("--s1".to_owned(), "#fff".to_owned())])
}

#[tokio::test]
async fn screens_are_offered_only_where_the_app_turned_them_on() {
    let mut t = setup(true).await;
    assert!(t.viewers("data/a.csv").await.is_empty());
    assert_eq!(t.screens_off().await, Some(ScreensOff::App));
    t.changed_events();
    t.core.set_screens(ScreensHere::Off);
    assert_eq!(t.screens_off().await, Some(ScreensOff::NotHere));
    assert!(t.viewers("data/a.csv").await.is_empty());
    t.core.set_screens(ScreensHere::Checking);
    assert_eq!(t.screens_off().await, None);
    t.core.set_screens(ScreensHere::On);
    t.core.set_screens(ScreensHere::On);
    assert_eq!(t.changed_events(), 3, "told once per change");
    assert_eq!(t.screens_off().await, None);
    assert_eq!(
        t.viewers("data/a.csv").await,
        [ExtViewer {
            ext: ID.into(),
            title: "Table".into()
        }]
    );
}

#[tokio::test]
async fn a_screen_opens_only_a_plain_file_it_may_see_in_any_project() {
    let t = setup(true).await;
    t.core.set_screens(ScreensHere::On);
    assert_eq!(
        t.viewers("data/a.csv").await.len(),
        1,
        "an untrusted project"
    );
    for refused in ["data/a.txt", ".git/b.csv", "data/none.csv", "data"] {
        assert!(t.viewers(refused).await.is_empty(), "{refused}");
    }
    t.fs.links
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert((ROOT.into(), "data".into()));
    assert!(t.viewers("data/a.csv").await.is_empty(), "a linked folder");
    let opened = t
        .core
        .open_screen(&t.p1, "data/a.csv", ID, None, theme())
        .await;
    assert_eq!(
        opened.map(|_| ()).map_err(|e| e.code),
        Err(ErrorCode::Forbidden)
    );
}

#[tokio::test]
async fn a_screen_is_offered_only_while_its_extension_is_on_there() {
    let t = setup(true).await;
    t.core.set_screens(ScreensHere::On);
    let n = t.open(None).await;
    t.call(
        "ext.set_here",
        json!({"id": ID, "project": "p1", "on": false}),
    )
    .await;
    assert!(t.viewers("data/a.csv").await.is_empty());
    assert_eq!(t.core.screens_gone().await, [n]);
    t.call(
        "ext.set_here",
        json!({"id": ID, "project": "p1", "on": true}),
    )
    .await;
    assert!(t.core.screens_gone().await.is_empty());
    t.call("ext.set", json!({"id": ID, "on": false})).await;
    assert_eq!(t.core.screens_gone().await, [n]);
    t.call("ext.set", json!({"id": ID, "on": true})).await;
    t.core.set_screens(ScreensHere::Off);
    assert_eq!(t.core.screens_gone().await, [n]);
}

#[tokio::test]
async fn each_screen_gets_its_one_file_once() {
    let t = setup(false).await;
    t.core.set_screens(ScreensHere::On);
    let opened = t
        .core
        .open_screen(&t.p1, "data/a.csv", ID, None, theme())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        (opened.ext.as_str(), opened.entry.as_str()),
        (ID, "view/index.html")
    );
    let ready = t
        .core
        .screen_ready(opened.n)
        .unwrap_or_else(|e| panic!("{e:?}"));
    insta::assert_json_snapshot!(ready, @r##"
    {
      "file": {
        "path": "data/a.csv",
        "text": "a,b\n1,2\n"
      },
      "settings": {
        "sep": ","
      },
      "theme": {
        "--s1": "#fff"
      }
    }
    "##);
    assert_eq!(
        t.core.screen_ready(opened.n).map_err(|e| e.code),
        Err(ErrorCode::Conflict)
    );
    let unsaved = t.open(Some("edited")).await;
    assert_ne!(unsaved, opened.n);
    let ready = t
        .core
        .screen_ready(unsaved)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(ready["file"]["text"], "edited");
    assert_eq!(
        t.core.screen_writes(unsaved).map_err(|e| e.code),
        Err(ErrorCode::Forbidden),
        "a viewer that does not write"
    );
    t.core.close_screen(unsaved);
    assert!(!t.core.screen_open(unsaved));
    assert_eq!(
        t.core.screen_ready(unsaved).map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
    let bad = BTreeMap::from([("color".to_owned(), "red".to_owned())]);
    let refused = t.core.open_screen(&t.p1, "data/a.csv", ID, None, bad).await;
    assert_eq!(
        refused.map(|_| ()).map_err(|e| e.code),
        Err(ErrorCode::BadRequest)
    );
    let other = t
        .core
        .open_screen(&t.p1, "data/a.csv", "acme.other", None, theme())
        .await;
    assert_eq!(
        other.map(|_| ()).map_err(|e| e.code),
        Err(ErrorCode::Forbidden)
    );
}

#[tokio::test]
async fn a_writing_screen_changes_only_its_own_file() {
    let t = setup(true).await;
    t.core.set_screens(ScreensHere::On);
    let n = t.open(None).await;
    let file = t.core.screen_writes(n).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        (file.project, file.path.as_str()),
        (t.p1.clone(), "data/a.csv")
    );
    assert_eq!(
        t.core.screen_writes(n + 1).map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
}

#[tokio::test]
async fn the_served_path_answers_only_the_screen_opened_for_it() {
    let t = setup(true).await;
    t.core.set_screens(ScreensHere::On);
    let n = t.open(None).await;
    let page = "ovra-ext://localhost/acme.csv-table/view/index.html";
    let served = t.core.serve_screen(Some(n), true, page);
    assert_eq!(
        (served.status, served.body.as_slice()),
        (200, &b"<p>table</p>"[..])
    );
    for (who, get, uri, status) in [
        (None, true, page, 403),
        (Some(n + 1), true, page, 403),
        (Some(n), false, page, 405),
        (
            Some(n),
            true,
            "ovra-ext://localhost/acme.other/view/index.html",
            403,
        ),
        (
            Some(n),
            true,
            "ovra-ext://localhost/acme.csv-table/view/none.js",
            404,
        ),
        (
            Some(n),
            true,
            "ovra-ext://localhost/acme.csv-table/ovra-extension.json",
            200,
        ),
    ] {
        let served = t.core.serve_screen(who, get, uri);
        assert_eq!(served.status, status, "{who:?} {uri}");
        assert!(served.headers[0].1.starts_with("default-src 'none'"));
    }
    t.core.close_screen(n);
    assert_eq!(t.core.serve_screen(Some(n), true, page).status, 403);
}

#[tokio::test]
async fn a_screen_goes_when_its_extension_or_file_is_no_longer_as_it_opened() {
    let t = setup(true).await;
    t.core.set_screens(ScreensHere::On);
    let n = t.open(None).await;
    update(&t, true, b"<p>table</p>").await;
    assert!(t.core.screens_gone().await.is_empty(), "the same files");
    update(&t, true, b"<p>table 2</p>").await;
    assert_eq!(t.core.screens_gone().await, [n], "changed files");
    t.core.close_screen(n);
    let n = t.open(None).await;
    update(&t, false, b"<p>table 2</p>").await;
    assert_eq!(t.core.screens_gone().await, [n], "no longer writes");
    t.core.close_screen(n);
    let n = t.open(None).await;
    assert!(t.core.screens_gone().await.is_empty());
    t.fs.links
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert((ROOT.into(), "data".into()));
    assert_eq!(
        t.core.screens_gone().await,
        [n],
        "its file is behind a link"
    );
}

#[tokio::test]
async fn a_screen_gets_the_settings_the_person_set() {
    let t = setup(false).await;
    t.core.set_screens(ScreensHere::On);
    for (key, value) in [("sep", json!(";")), ("plain", json!(true))] {
        t.call(
            "ext.set_setting",
            json!({"id": ID, "key": key, "value": value}),
        )
        .await;
    }
    let n = t.open(None).await;
    let ready = t.core.screen_ready(n).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(ready["settings"], json!({"plain": true, "sep": ";"}));
}
