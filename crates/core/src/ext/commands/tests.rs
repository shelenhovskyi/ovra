use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::Core;
use crate::fakes::{EchoTerminals, FakeExtensions, MemoryProjects};
use crate::protocol::agents::ProjectAgentConfig;
use crate::protocol::ext::{ExtCommand, ExtResponse, ExtSetting};
use crate::protocol::projects::ProjectId;
use crate::protocol::terminals::{TerminalId, TerminalsResponse};
use crate::protocol::{ErrorCode, ProtocolError, Request, Response};
use crate::services::{ExtFolder, Extensions, ProjectStore};
use crate::test_path;

const ROOT: &str = test_path!("/work/a");
const V1: &str = test_path!("/picked/cmake-1");
const V2: &str = test_path!("/picked/cmake-2");
const ID: &str = "acme.cmake";

fn put(ext: &FakeExtensions, folder: &str, version: &str, args: &[&str], choices: &[&str]) {
    let manifest = json!({
        "id": ID,
        "name": "CMake",
        "version": version,
        "commands": [{ "title": "Build", "run": { "program": "cmake", "args": args } }],
        "settings": [
            { "key": "dir", "title": "Build folder", "type": "text", "default": "build" },
            { "key": "jobs", "title": "Jobs", "type": "number" },
            { "key": "verbose", "title": "Verbose", "type": "switch", "default": false },
            { "key": "kind", "title": "Kind", "type": "choice", "choices": choices, "default": "Debug" }
        ]
    });
    ext.put_folder(
        folder,
        &[("ovra-extension.json", manifest.to_string().as_bytes())],
    );
}

struct Test {
    core: Core,
    store: Arc<MemoryProjects>,
    ext: Arc<FakeExtensions>,
    terminals: Arc<EchoTerminals>,
}

async fn setup(trusted: bool) -> Test {
    let store = Arc::new(MemoryProjects::default());
    let ext = Arc::new(FakeExtensions::default());
    let terminals = Arc::new(EchoTerminals::default());
    put(
        &ext,
        V1,
        "1.0.0",
        &["--build", "my build", "a;b && c"],
        &["Debug", "Release"],
    );
    let core = Core::builder("test")
        .projects(store.clone())
        .extensions(ext.clone())
        .terminals(terminals.clone())
        .build();
    let t = Test {
        core,
        store,
        ext,
        terminals,
    };
    t.must("projects.add", json!({"root": ROOT})).await;
    if trusted {
        let config = ProjectAgentConfig {
            fingerprint: "f".into(),
            items: Vec::new(),
        };
        assert!(
            t.store
                .set_trusted(&ProjectId("p1".into()), Some(config))
                .is_ok()
        );
    }
    t.add(V1).await;
    t
}

impl Test {
    async fn call(&self, method: &str, params: Value) -> Result<Response, ProtocolError> {
        let request: Request = serde_json::from_value(json!({"method": method, "params": params}))
            .unwrap_or_else(|e| panic!("{e}"));
        self.core.handle(request).await
    }

    async fn must(&self, method: &str, params: Value) {
        let answer = self.call(method, params).await;
        assert!(answer.is_ok(), "{method}: {answer:?}");
    }

    async fn add(&self, folder: &str) {
        let hash = match self.call("ext.inspect", json!({"folder": folder})).await {
            Ok(Response::Ext(ExtResponse::Inspected(i))) => i.hash,
            other => panic!("unexpected {other:?}"),
        };
        self.must("ext.add", json!({"folder": folder, "hash": hash}))
            .await;
    }

    async fn commands(&self) -> Vec<ExtCommand> {
        match self.call("ext.commands", json!({"project": "p1"})).await {
            Ok(Response::Ext(ExtResponse::Commands(c))) => c,
            other => panic!("unexpected {other:?}"),
        }
    }

    async fn run(&self, line: &str) -> Result<TerminalId, ErrorCode> {
        let params = json!({
            "project": "p1", "ext": ID, "index": 0, "line": line,
            "size": {"cols": 100, "rows": 30}
        });
        match self.call("ext.run", params).await {
            Ok(Response::Terminals(TerminalsResponse::Opened { id })) => Ok(id),
            Ok(other) => panic!("unexpected {other:?}"),
            Err(e) => Err(e.code),
        }
    }

    async fn settings(&self) -> Vec<ExtSetting> {
        match self.call("ext.list", json!({})).await {
            Ok(Response::Ext(ExtResponse::List(rows))) => rows[0].settings.clone(),
            other => panic!("unexpected {other:?}"),
        }
    }

    async fn set(&self, key: &str, value: Value) -> Result<(), ErrorCode> {
        self.call(
            "ext.set_setting",
            json!({"id": ID, "key": key, "value": value}),
        )
        .await
        .map(drop)
        .map_err(|e| e.code)
    }

    fn values(&self) -> Vec<(String, Value)> {
        self.settings_now()
            .into_iter()
            .map(|s| (s.key, s.value))
            .collect()
    }

    fn settings_now(&self) -> Vec<ExtSetting> {
        let accepted = self.ext.accepted().unwrap_or_else(|e| panic!("{e}"));
        let ext = &accepted.extensions[ID];
        super::super::settings::form(&ext.manifest, &ext.values)
    }
}

const LINE: &str = "cmake --build \"my build\" \"a;b && c\"";

#[tokio::test]
async fn a_command_is_a_palette_entry_named_by_its_extension_with_its_line() {
    let t = setup(true).await;
    assert_eq!(
        t.commands().await,
        [ExtCommand {
            ext: ID.into(),
            index: 0,
            title: "CMake: Build".into(),
            line: LINE.into(),
        }]
    );
}

#[tokio::test]
async fn pressing_it_runs_the_program_with_its_arguments_as_a_list_in_the_project() {
    let t = setup(true).await;
    let id = t.run(LINE).await.unwrap_or_else(|e| panic!("{e:?}"));
    let commands = t
        .terminals
        .commands
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let [(opened, line)] = commands.as_slice() else {
        panic!("{commands:?}");
    };
    assert_eq!(opened, &id);
    assert_eq!(line.program, PathBuf::from("cmake"));
    let args: Vec<OsString> = ["--build", "my build", "a;b && c"]
        .map(OsString::from)
        .into();
    assert_eq!(line.args, args, "each argument as it is, no shell");
    assert_eq!(line.cwd, PathBuf::from(ROOT));
    assert!(line.env.is_empty());
}

#[tokio::test]
async fn only_a_trusted_project_with_the_extension_on_gets_its_commands() {
    let t = setup(false).await;
    assert_eq!(t.commands().await, []);
    assert_eq!(t.run(LINE).await, Err(ErrorCode::NotFound));

    let t = setup(true).await;
    t.must(
        "ext.set_here",
        json!({"id": ID, "project": "p1", "on": false}),
    )
    .await;
    assert_eq!(t.commands().await, []);
    assert_eq!(t.run(LINE).await, Err(ErrorCode::NotFound));
    t.must(
        "ext.set_here",
        json!({"id": ID, "project": "p1", "on": true}),
    )
    .await;
    t.must("ext.set", json!({"id": ID, "on": false})).await;
    assert_eq!(t.run(LINE).await, Err(ErrorCode::NotFound));
    t.must("ext.set", json!({"id": ID, "on": true})).await;

    // Its files changed since it was added.
    let read = t.ext.inspect(V1.as_ref()).unwrap_or_else(|e| panic!("{e}"));
    let changed = ExtFolder {
        hash: format!("{}0", read.hash),
        ..read
    };
    t.ext.put_installed(ID, Ok(changed));
    assert_eq!(t.commands().await, []);
    assert_eq!(t.run(LINE).await, Err(ErrorCode::NotFound));
    assert!(
        t.terminals
            .commands
            .lock()
            .map(|c| c.is_empty())
            .unwrap_or(false)
    );
}

#[tokio::test]
async fn a_line_other_than_the_one_shown_runs_nothing() {
    let t = setup(true).await;
    assert_eq!(t.run("cmake --build build").await, Err(ErrorCode::Conflict));
    assert!(
        t.terminals
            .commands
            .lock()
            .map(|c| c.is_empty())
            .unwrap_or(false)
    );
}

#[tokio::test]
async fn settings_take_only_values_that_fit_their_field() {
    let t = setup(true).await;
    let defaults = [
        ("dir", json!("build")),
        ("jobs", Value::Null),
        ("verbose", json!(false)),
        ("kind", json!("Debug")),
    ]
    .map(|(k, v)| (k.to_owned(), v));
    assert_eq!(t.values(), defaults);
    let shown: Vec<(String, Value)> = t
        .settings()
        .await
        .into_iter()
        .map(|s| (s.key, s.value))
        .collect();
    assert_eq!(shown, defaults);

    for (key, value) in [
        ("dir", json!("out")),
        ("jobs", json!(8)),
        ("verbose", json!(true)),
        ("kind", json!("Release")),
    ] {
        assert_eq!(t.set(key, value).await, Ok(()), "{key}");
    }
    for (key, value) in [
        ("dir", json!(3)),
        ("dir", json!("a\nb")),
        ("dir", json!("x".repeat(1001))),
        ("jobs", json!("8")),
        ("verbose", json!("yes")),
        ("kind", json!("Fast")),
        ("token", json!("secret")),
    ] {
        assert_eq!(t.set(key, value).await, Err(ErrorCode::BadRequest), "{key}");
    }
    let set = [
        ("dir", json!("out")),
        ("jobs", json!(8)),
        ("verbose", json!(true)),
        ("kind", json!("Release")),
    ]
    .map(|(k, v)| (k.to_owned(), v));
    assert_eq!(t.values(), set);
}

#[tokio::test]
async fn an_update_keeps_the_values_that_still_fit() {
    let t = setup(true).await;
    assert_eq!(t.set("kind", json!("Release")).await, Ok(()));
    assert_eq!(t.set("dir", json!("out")).await, Ok(()));
    put(
        &t.ext,
        V2,
        "1.1.0",
        &["--build", "my build", "a;b && c"],
        &["Debug", "MinSizeRel"],
    );
    t.add(V2).await;
    let values: Vec<(String, Value)> = t.values();
    assert_eq!(values[0], ("dir".into(), json!("out")));
    assert_eq!(
        values[3],
        ("kind".into(), json!("Debug")),
        "no longer a choice"
    );
}
