use std::io::Cursor;

use super::*;

#[test]
fn messages_go_out_with_their_length_and_come_back_whole() {
    let mut out = Vec::new();
    write_message(
        &mut out,
        &json!({"seq": 1, "type": "request", "command": "threads"}),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    write_message(
        &mut out,
        &json!({"seq": 2, "type": "event", "event": "stopped"}),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let text = String::from_utf8_lossy(&out).into_owned();
    assert!(text.starts_with("Content-Length: 46\r\n\r\n{"), "{text}");
    let mut from = Cursor::new(out);
    let first = read_message(&mut from).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        first
            .and_then(|m| m["command"].as_str().map(str::to_owned))
            .as_deref(),
        Some("threads")
    );
    let second = read_message(&mut from).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(second.map(|m| m["seq"].clone()), Some(json!(2)));
    assert_eq!(read_message(&mut from).ok().flatten(), None);
}

#[test]
fn a_message_without_a_length_or_too_large_ends_the_stream() {
    let mut no_length = Cursor::new(b"Content-Type: x\r\n\r\n{}".to_vec());
    assert_eq!(read_message(&mut no_length).ok().flatten(), None);
    let big = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE + 1);
    assert_eq!(
        read_message(&mut Cursor::new(big.into_bytes()))
            .ok()
            .flatten(),
        None
    );
    let endless = vec![b'x'; 4096];
    assert_eq!(read_message(&mut Cursor::new(endless)).ok().flatten(), None);
}

#[cfg(unix)]
#[derive(Default)]
struct Sink {
    events: Mutex<Vec<String>>,
    ended: Mutex<Option<oneshot::Sender<String>>>,
}

#[cfg(unix)]
impl DebugSink for Sink {
    fn event(&self, event: &str, _: Value) {
        lock(&self.events).push(event.to_owned());
    }
    fn ended(&self, stderr: String) {
        if let Some(tx) = lock(&self.ended).take() {
            let _ = tx.send(stderr);
        }
    }
}

/// `cat` as the adapter echoes each request back as the adapter's own: Ovra
/// refuses it, `cat` echoes the refusal, and that answers the request.
#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn an_adapters_own_request_is_refused_and_stopping_ends_it() {
    let adapters = Adapters::new();
    let (tx, rx) = oneshot::channel();
    let sink = Arc::new(Sink {
        ended: Mutex::new(Some(tx)),
        ..Sink::default()
    });
    // A variable of this process that is not one an agent's command keeps.
    let own = std::env::vars()
        .map(|(name, _)| name)
        .find(|n| {
            n != "PATH"
                && !ovra_services::child_path::KEPT_ENV.contains(&n.as_str())
                && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .unwrap_or_else(|| "CARGO".to_owned());
    let line = CommandLine {
        program: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            format!("echo \"started ${{{own}-without}}\" >&2; exec cat").into(),
        ],
        env: vec![("OVRA_SECRET_TEST".into(), None)],
        cwd: std::env::temp_dir(),
    };
    adapters
        .start("d1", line, sink.clone())
        .unwrap_or_else(|e| panic!("{e:?}"));
    let answer = adapters.request("d1", "runInTerminal", json!({})).await;
    let err = answer.err().map(|e| e.message);
    assert_eq!(err.as_deref(), Some("Ovra does not do this for a debugger"));
    adapters.stop("d1");
    // Ovra's own variables stay with Ovra.
    assert_eq!(rx.await.ok().as_deref(), Some("started without\n"));
    let after = adapters.request("d1", "threads", json!({})).await;
    assert_eq!(after.err().map(|e| e.code), Some(ErrorCode::NotFound));
    assert!(lock(&sink.events).is_empty());
}
