//! The window's end of the control socket (`ovra_transport::local::control`,
//! `docs/specs/control-socket.md`): allowed requests go to the core over
//! the window's own link; Archive, Unarchive and Close project are done by
//! the page as the person's own presses (`ui/src/list/control.ts`), and
//! read back from what the page says it shows; Restart is the app's.
//! Security code.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ovra_transport::local::control::{self, Action, Answer, Control};
use serde_json::{Value, json};
use tauri::Manager;

use crate::core_calls::Call;
use crate::core_link::CoreLink;
use crate::mailbox::Mailboxes;

/// How long the page may take to archive a task or close a block.
const PAGE_WAIT: Duration = Duration::from_secs(5);
/// How often what the page shows is read while waiting.
const LOOK_EVERY: Duration = Duration::from_millis(100);

struct AppControl {
    app: tauri::AppHandle,
    link: CoreLink,
    data_dir: PathBuf,
}

/// Serves the control socket in `<data_dir>/run/` for as long as the app
/// runs; without one, says why and goes on.
pub(crate) fn start(app: &tauri::AppHandle, link: CoreLink, data_dir: &Path) {
    let bound = ovra_transport::local::Private::open(data_dir)
        .and_then(|data| data.child_run())
        .and_then(|run| control::bind(&run));
    let listener = match bound {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("ovra: the control socket is off: {error:#}");
            return;
        }
    };
    let control = Arc::new(AppControl {
        app: app.clone(),
        link,
        data_dir: data_dir.to_owned(),
    });
    tauri::async_runtime::spawn(control::serve(listener, control));
}

impl Control for AppControl {
    fn own_pids(&self) -> Vec<i32> {
        let mut pids: Vec<i32> = i32::try_from(std::process::id()).into_iter().collect();
        // The core in a process of its own writes its id in the lock.
        if let Ok(pid) = std::fs::read_to_string(self.data_dir.join("core.lock"))
            && let Ok(pid) = pid.trim().parse()
        {
            pids.push(pid);
        }
        pids
    }

    fn core(&self, frame: String) -> Answer<'_, String> {
        Box::pin(async move { self.link.call(&frame).await })
    }

    fn act(&self, action: Action) -> Answer<'_, Result<Value, String>> {
        Box::pin(async move {
            match action {
                Action::Restart { even_if_working } => self.restart(even_if_working).await,
                Action::Archive { session } => {
                    let id = session.0;
                    if hidden(&self.shown().await?, &id) {
                        return Ok(json!("already archived"));
                    }
                    self.by_page(json!({ "archive": id }), |shown| hidden(shown, &id))
                        .await
                        .map_err(|()| {
                            format!("{id} was not archived: no such task in an open project, or it is working (stop it first).")
                        })
                }
                Action::Unarchive { session } => {
                    let id = session.0;
                    if !hidden(&self.shown().await?, &id) {
                        return Err(format!("{id} is not archived in an open project."));
                    }
                    self.by_page(json!({ "unarchive": id }), |shown| !hidden(shown, &id))
                        .await
                        .map_err(|()| format!("{id} could not be brought back."))
                }
                Action::CloseProject { project } => {
                    let id = project.0;
                    if !listed(&self.shown().await?, "projects", &id) {
                        return Err(format!("{id} is not open in the window."));
                    }
                    self.by_page(json!({ "close_project": id }), |shown| {
                        !listed(shown, "projects", &id)
                    })
                    .await
                    .map_err(|()| format!("{id} could not be closed."))
                }
            }
        })
    }
}

impl AppControl {
    /// Quits and starts the build now on disk, once no agent works or the
    /// client said to anyway.
    async fn restart(&self, even_if_working: bool) -> Result<Value, String> {
        let warning = self
            .link
            .ask::<Option<String>>(Call::QuitWarning {})
            .await?;
        if let Some(warning) = warning
            && !even_if_working
        {
            return Err(format!(
                "{warning} Restart with even_if_working to stop them; they go on after the restart."
            ));
        }
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            // The answer leaves first.
            tokio::time::sleep(Duration::from_millis(200)).await;
            app.request_restart();
        });
        Ok(json!("restarting"))
    }

    /// Hands `what` to the main page and waits until what it shows passes
    /// `done`.
    async fn by_page(&self, what: Value, done: impl Fn(&Value) -> bool) -> Result<Value, ()> {
        let Some(mailboxes) = self.app.try_state::<Mailboxes>() else {
            return Err(());
        };
        if !mailboxes.has("main") {
            return Err(());
        }
        mailboxes.send("main", json!({ "control": what }));
        let until = tokio::time::Instant::now() + PAGE_WAIT;
        while tokio::time::Instant::now() < until {
            tokio::time::sleep(LOOK_EVERY).await;
            if let Ok(shown) = self.shown().await
                && done(&shown)
            {
                return Ok(json!("done"));
            }
        }
        Err(())
    }

    /// What the main page last said it shows (`projects.shown`).
    async fn shown(&self) -> Result<Value, String> {
        let reply = self
            .link
            .call(r#"{"id":1,"method":"projects.shown"}"#)
            .await;
        serde_json::from_str::<Value>(&reply)
            .ok()
            .and_then(|r| r.get("result")?.get("data").cloned())
            .filter(|d| !d.is_null())
            .ok_or_else(|| "Ovra's window has not shown its list yet.".to_owned())
    }
}

fn hidden(shown: &Value, id: &str) -> bool {
    listed(shown, "hidden", id)
}

fn listed(shown: &Value, list: &str, id: &str) -> bool {
    shown
        .get(list)
        .and_then(Value::as_array)
        .is_some_and(|ids| ids.iter().any(|v| v.as_str() == Some(id)))
}

#[cfg(test)]
mod tests {
    use super::{hidden, listed};
    use serde_json::json;

    #[test]
    fn what_the_window_shows_is_read_by_list_and_id() {
        let shown = json!({"projects": ["p1", "p2"], "hidden": ["s3"]});
        assert!(hidden(&shown, "s3"));
        assert!(!hidden(&shown, "s1"));
        assert!(listed(&shown, "projects", "p2"));
        assert!(!listed(&shown, "projects", "s3"));
        // A window that said nothing hides nothing.
        assert!(!hidden(&json!({}), "s3"));
    }
}
