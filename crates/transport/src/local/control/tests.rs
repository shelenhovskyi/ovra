use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use super::super::Private;
use super::super::peer::descends_from;
use super::{Action, Answer, Control, LINE_MAX, allowed, answer, bind, serve};
use ovra_core::protocol::Request;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| panic!("{e:?}"))
}

/// Records what reached the core and the window.
#[derive(Default)]
struct Fake {
    own: Vec<i32>,
    frames: Mutex<Vec<String>>,
    actions: Mutex<Vec<Action>>,
}

impl Control for Fake {
    fn own_pids(&self) -> Vec<i32> {
        self.own.clone()
    }

    fn core(&self, frame: String) -> Answer<'_, String> {
        let id = ok(serde_json::from_str::<Value>(&frame))["id"].clone();
        self.frames
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(frame);
        Box::pin(async move { json!({ "id": id, "result": { "type": "ok" } }).to_string() })
    }

    fn act(&self, action: Action) -> Answer<'_, Result<Value, String>> {
        let refused = matches!(
            action,
            Action::Restart {
                even_if_working: false
            }
        );
        self.actions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(action);
        Box::pin(async move {
            if refused {
                Err("2 agents are working.".to_owned())
            } else {
                Ok(json!("done"))
            }
        })
    }
}

impl Fake {
    fn frames(&self) -> Vec<String> {
        self.frames
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn request(line: Value) -> Request {
    ok(serde_json::from_value(line))
}

#[test]
fn only_reading_stopping_and_listing_requests_pass() {
    for passes in [
        json!({"method": "info.get"}),
        json!({"method": "projects.list"}),
        json!({"method": "projects.shown"}),
        json!({"method": "agents.list", "params": {"project": "p1"}}),
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
        json!({"method": "orchestration.list", "params": {"project": "p1"}}),
        json!({"method": "orchestration.stop", "params": {"task": "t1"}}),
        json!({"method": "review.list", "params": {"project": "p1"}}),
    ] {
        assert!(allowed(&request(passes.clone())), "{passes}");
    }
}

#[tokio::test]
async fn guarded_requests_are_refused_and_never_reach_the_core() {
    let fake = Fake::default();
    for refused in [
        // Forgetting a project drops its keys from the keychain.
        json!({"method": "projects.remove", "params": {"id": "p1"}}),
        json!({"method": "projects.add", "params": {"root": "/x"}}),
        // What the window shows is the window's to say: archive reads it.
        json!({"method": "projects.set_shown", "params": {"shown": {"projects": [], "hidden": []}}}),
        json!({"method": "agents.send", "params": {"session": "s1", "text": "go"}}),
        json!({"method": "agents.transcript", "params": {"session": "s1"}}),
        json!({"method": "agents.revoke", "params": {"session": "s1", "path": "/x"}}),
        json!({"method": "info.backups"}),
        // Approvals waiting for the person are theirs to read and answer.
        json!({"method": "permissions.pending"}),
    ] {
        // Each must be a request this build reads, so the test checks the allowlist.
        let read: Request = ok(serde_json::from_value(refused.clone()));
        assert!(!allowed(&read), "{refused}");
        let said: Value = ok(serde_json::from_str(
            &answer(&fake, &refused.to_string()).await,
        ));
        assert_eq!(said["error"]["code"], "forbidden", "{refused}");
    }
    assert!(fake.frames().is_empty());
}

#[tokio::test]
async fn a_refused_request_never_reaches_the_core() {
    let fake = Fake::default();
    let said = answer(
        &fake,
        r#"{"id":3,"method":"agents.send","params":{"session":"s1","text":"rm -rf"}}"#,
    )
    .await;
    let said: Value = ok(serde_json::from_str(&said));
    assert_eq!(said["id"], 3);
    assert_eq!(said["error"]["code"], "forbidden");
    assert!(fake.frames().is_empty());
}

#[tokio::test]
async fn an_allowed_request_reaches_the_core_as_read_with_nothing_riding_along() {
    let fake = Fake::default();
    let said = answer(
        &fake,
        r#"{"id":4,"method":"agents.list","params":{"project":"p1"},"app":{"id":1}}"#,
    )
    .await;
    assert_eq!(ok(serde_json::from_str::<Value>(&said))["id"], 4);
    let sent: Value = ok(serde_json::from_str(&fake.frames()[0]));
    assert_eq!(
        sent,
        json!({"id": 4, "method": "agents.list", "params": {"project": "p1"}})
    );
}

#[tokio::test]
async fn control_methods_go_to_the_window_and_its_refusal_is_said() {
    let fake = Fake::default();
    let archived = answer(
        &fake,
        r#"{"id":1,"method":"control.archive","params":{"session":"s9"}}"#,
    )
    .await;
    assert_eq!(
        ok(serde_json::from_str::<Value>(&archived)),
        json!({"id": 1, "result": "done"})
    );
    let restart = answer(&fake, r#"{"id":2,"method":"control.restart","params":{}}"#).await;
    let restart: Value = ok(serde_json::from_str(&restart));
    assert_eq!(restart["error"]["message"], "2 agents are working.");
    let unknown = answer(&fake, r#"{"id":5,"method":"control.quit","params":{}}"#).await;
    assert_eq!(
        ok(serde_json::from_str::<Value>(&unknown))["error"]["code"],
        "bad_request"
    );
    assert_eq!(
        *fake.actions.lock().unwrap_or_else(PoisonError::into_inner),
        vec![
            Action::Archive {
                session: ovra_core::protocol::agents::SessionId("s9".into())
            },
            Action::Restart {
                even_if_working: false
            },
        ]
    );
    assert!(fake.frames().is_empty());
}

#[test]
fn a_peer_under_ovra_is_one_of_its_agents() {
    // 40 runs under 30, which runs under 20, under the first process.
    let parent = |pid| match pid {
        40 => Some(30),
        30 => Some(20),
        20 => Some(1),
        _ => None,
    };
    assert!(descends_from(40, &[20], parent));
    assert!(descends_from(20, &[20], parent));
    assert!(!descends_from(40, &[99], parent));
    // A chain that never ends counts as under Ovra.
    assert!(descends_from(5, &[99], |pid| Some(pid + 1)));
}

/// The app binds while starting, before any Tokio runtime is entered.
#[test]
fn binding_needs_no_runtime() {
    let dir = ok(tempfile::tempdir());
    let run = ok(ok(Private::open(dir.path())).child_run());
    ok(bind(&run));
}

/// A served socket in a new private folder.
async fn served(control: Arc<dyn Control>) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = ok(tempfile::tempdir());
    let run = ok(ok(Private::open(dir.path())).child_run());
    let listener = ok(bind(&run));
    tokio::spawn(serve(listener, control));
    let path = dir.path().join("run").join(super::SOCKET);
    (dir, path)
}

async fn read_line(read: &mut BufReader<tokio::net::unix::OwnedReadHalf>) -> Value {
    let mut line = String::new();
    ok(read.read_line(&mut line).await);
    ok(serde_json::from_str(&line))
}

#[tokio::test]
async fn the_socket_answers_each_line_in_turn_and_ends_a_too_long_one() {
    let (_dir, path) = served(Arc::new(Fake::default())).await;
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        ok(std::fs::metadata(&path)).permissions().mode() & 0o777,
        0o600
    );
    let (read, mut write) = ok(UnixStream::connect(&path).await).into_split();
    let mut read = BufReader::new(read);
    ok(write
        .write_all(b"{\"id\":1,\"method\":\"projects.list\"}\n{\"id\":2,\"method\":\"agents.transcript\",\"params\":{\"session\":\"s1\"}}\n")
        .await);
    assert_eq!(read_line(&mut read).await["result"]["type"], "ok");
    assert_eq!(read_line(&mut read).await["error"]["code"], "forbidden");
    ok(write.write_all(&vec![b' '; LINE_MAX + 2]).await);
    assert_eq!(read_line(&mut read).await["error"]["code"], "bad_request");
    let mut rest = String::new();
    assert_eq!(ok(read.read_line(&mut rest).await), 0);
}

#[tokio::test]
async fn a_process_under_ovra_is_refused_before_it_is_heard() {
    // This test's own process stands for Ovra.
    let own = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
    let fake = Arc::new(Fake {
        own: vec![own],
        ..Fake::default()
    });
    let (_dir, path) = served(fake.clone()).await;
    let (read, mut write) = ok(UnixStream::connect(&path).await).into_split();
    let mut read = BufReader::new(read);
    let said = read_line(&mut read).await;
    assert_eq!(said["error"]["code"], "forbidden");
    let _ = write
        .write_all(b"{\"id\":1,\"method\":\"projects.list\"}\n")
        .await;
    assert!(fake.frames().is_empty());
}
