use std::sync::Arc;

use ovra_core::Core;
use ovra_core::services::ProjectStore as _;
use ovra_fs_index::FsIndex;
use ovra_store::Store;
use serde_json::{Value, json};

use super::{Answer, Call, Calls, ClashAnswer, ImportReply};

/// Calls on a core with a real project list in `data`.
fn calls(data: &std::path::Path) -> (Calls, Arc<Store>) {
    let store = Arc::new(Store::open(data).unwrap_or_else(|e| panic!("{e}")));
    let fs = Arc::new(FsIndex::new());
    let core = Core::builder("test")
        .projects(store.clone())
        .fs(fs.clone())
        .build();
    (Calls::new(core, fs, store.clone()), store)
}

/// `call` as the window writes it, answered.
async fn ask(calls: &Calls, call: Call) -> Result<Value, String> {
    let line = serde_json::to_value(&call).unwrap_or_default();
    calls.answer(line).await
}

#[tokio::test]
async fn an_idle_core_has_no_quit_warning_and_other_lines_are_refused() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (calls, _) = calls(data.path());
    assert_eq!(ask(&calls, Call::QuitWarning {}).await, Ok(Value::Null));
    for bad in [
        json!({"quit": {}}),
        json!({"quit_warning": {"more": 1}}),
        json!(1),
    ] {
        let refused = calls.answer(bad.clone()).await;
        assert!(refused.is_err_and(|e| e.starts_with("not a call")), "{bad}");
    }
}

#[tokio::test]
async fn a_drop_is_copied_into_its_project_by_id_once() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let outside = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let project = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (calls, store) = calls(data.path());
    let id = store
        .add(project.path())
        .unwrap_or_else(|e| panic!("{e}"))
        .id;
    let file = outside.path().join("notes.txt");
    std::fs::write(&file, "hi").unwrap_or_else(|e| panic!("{e}"));
    let drop = ask(&calls, Call::Drop { paths: vec![file] }).await;
    let drop_id = drop.ok().and_then(|v| v.as_str().map(str::to_owned));
    let drop_id = drop_id.unwrap_or_else(|| panic!("no drop id"));
    let import = |clash| Call::ImportDrop {
        drop_id: drop_id.clone(),
        project: id.clone(),
        target_dir: String::new(),
        clash,
    };
    let copied = ask(&calls, import(ClashAnswer::Ask)).await;
    let copied: ImportReply =
        serde_json::from_value(copied.unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        matches!(&copied, ImportReply::Copied { paths, .. } if paths == &["notes.txt"]),
        "{copied:?}"
    );
    assert_eq!(
        std::fs::read_to_string(project.path().join("notes.txt")).ok(),
        Some("hi".to_owned())
    );
    // Used up: the same id copies nothing again.
    assert!(ask(&calls, import(ClashAnswer::Replace)).await.is_err());
    let root = ask(&calls, Call::ProjectRoot { project: id }).await;
    assert_eq!(
        root.ok().and_then(|v| v.as_str().map(str::to_owned)),
        // The project list keeps the folder's full name: on Windows a
        // `\\?\` path with the long user folder, not TEMP's `RUNNER~1`.
        std::fs::canonicalize(project.path())
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    );
}

#[tokio::test]
async fn a_request_of_no_screen_is_refused_with_the_policy_headers() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (calls, _) = calls(data.path());
    let call = Call::ServeScreen {
        n: None,
        get: true,
        uri: "ovra-ext://localhost/x/index.html".into(),
    };
    let answer: Answer = serde_json::from_value(ask(&calls, call).await.unwrap_or_default())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(answer.status, 403);
    assert!(
        answer
            .headers
            .iter()
            .any(|(name, _)| name == "Content-Security-Policy")
    );
    // Bodies go as base64 and come back the same.
    let sent = Answer {
        status: 200,
        headers: Vec::new(),
        body: vec![0, 255, 10],
    };
    let line = serde_json::to_value(&sent).unwrap_or_default();
    assert_eq!(line["body"], "AP8K");
    let back: Answer = serde_json::from_value(line).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(back.body, [0, 255, 10]);
}

#[test]
fn the_app_lines_keep_their_names() {
    use super::{Here, Opened};
    use ovra_core::protocol::projects::ProjectId;
    let project = || ProjectId("p".into());
    let calls = vec![
        Call::QuitWarning {},
        Call::Drop {
            paths: vec!["/a".into()],
        },
        Call::ImportDrop {
            drop_id: "d".into(),
            project: project(),
            target_dir: "docs".into(),
            clash: ClashAnswer::KeepBoth,
        },
        Call::ProjectRoot { project: project() },
        Call::SetScreens {
            here: Here::Checking,
        },
        Call::OpenScreen {
            project: project(),
            path: "a.csv".into(),
            ext: "acme.csv".into(),
            text: None,
            theme: std::collections::BTreeMap::new(),
        },
        Call::ScreenReady { n: 1 },
        Call::ScreenWrites { n: 1 },
        Call::ScreenOpen { n: 1 },
        Call::CloseScreen { n: 1 },
        Call::ScreensGone {},
        Call::ServeScreen {
            n: Some(1),
            get: true,
            uri: "ovra-ext://localhost/x/".into(),
        },
    ];
    let answers = json!({
        "clashes": ImportReply::Clashes { names: vec!["a".into()] },
        "copied": ImportReply::Copied { paths: vec!["a".into()], skipped_links: Vec::new() },
        "opened": Opened { n: 1, ext: "acme.csv".into(), entry: "index.html".into() },
    });
    insta::assert_json_snapshot!((calls, answers));
}
