//! Test builds only (feature `security-test`, debug builds): opens the
//! hostile extension screen of `tests/security/screens/` for a file of a
//! test project and prints what its page reports, then quits. It changes
//! no capability, CSP or webview setting: the screen opens as any screen
//! does. The runner is `tests/security/screens/run.py`.

#[cfg(not(debug_assertions))]
compile_error!("the security-test feature is never part of a release build");

use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::screens::{Bounds, ScreenFile, Screens};

/// Starts the test when `OVRA_SECURITY_TEST_EXT` (the hostile extension's
/// folder) and `OVRA_SECURITY_TEST_PROJECT` (a folder with `data.csv`)
/// are set.
pub(crate) fn start(app: &AppHandle) {
    let (Some(ext), Some(project)) = (
        std::env::var_os("OVRA_SECURITY_TEST_EXT"),
        std::env::var_os("OVRA_SECURITY_TEST_PROJECT"),
    ) else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let ext = ext.to_string_lossy().into_owned();
        let project = project.to_string_lossy().into_owned();
        if let Err(e) = run(&app, &ext, &project).await {
            println!("OVRA-SECURITY error {e}");
            app.exit(2);
        }
        tokio::time::sleep(Duration::from_secs(150)).await;
        println!("OVRA-SECURITY error no report");
        app.exit(3);
    });
}

/// What the screen did, as the main window would hear it.
pub(crate) fn heard(app: &AppHandle, message: &Value) {
    println!("OVRA-SECURITY screen {message}");
    let done = message["screen"]["link"]["url"]
        .as_str()
        .is_some_and(|url| url.ends_with("/done"));
    if done {
        app.exit(0);
    }
}

async fn call(app: &AppHandle, method: &str, params: Value) -> Result<Value, String> {
    let client = app.state::<ovra_core::Client>();
    let frame = json!({ "id": 1, "method": method, "params": params }).to_string();
    let reply: Value = serde_json::from_str(&ovra_transport::dispatch(&client, &frame).await)
        .map_err(|e| e.to_string())?;
    reply
        .get("result")
        .cloned()
        .ok_or_else(|| format!("{method}: {reply}"))
}

async fn run(app: &AppHandle, ext: &str, project: &str) -> Result<(), String> {
    let added = call(app, "projects.add", json!({ "root": project })).await?;
    let project = added["data"]["id"]
        .as_str()
        .ok_or("no project id")?
        .to_owned();
    let seen = call(app, "ext.inspect", json!({ "folder": ext })).await?;
    let id = seen["data"]["id"]
        .as_str()
        .ok_or("no extension id")?
        .to_owned();
    call(
        app,
        "ext.add",
        json!({ "folder": ext, "hash": seen["data"]["hash"] }),
    )
    .await?;
    let params = json!({ "project": project, "path": "data.csv" });
    for _ in 0..200 {
        let offered = call(app, "ext.viewers", params.clone()).await?;
        if offered["data"].as_array().is_some_and(|v| !v.is_empty()) {
            let screens = app.state::<Screens>();
            let file = ScreenFile {
                project: ovra_core::protocol::projects::ProjectId(project),
                path: "data.csv".to_owned(),
                ext: id,
                text: None,
                theme: [("--s1".to_owned(), "#fff".to_owned())].into(),
            };
            let at = Bounds {
                x: 20.0,
                y: 60.0,
                width: 600.0,
                height: 400.0,
            };
            let n = screens.open(app, file, at).await?;
            println!("OVRA-SECURITY opened ext-screen-{n}");
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err("screens were not offered".to_owned())
}
