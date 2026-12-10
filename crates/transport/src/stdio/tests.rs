use std::time::Duration;

use ovra_core::Core;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

use super::{Ended, Hello, HelloLine, IDLE, LINE_MAX, Line, Lines, PING, serve};

fn hello() -> Hello {
    Hello {
        version: "1.2.3".into(),
        protocol: 1,
        os: "linux".into(),
        no_sandbox: None,
        started_ms: None,
        build: None,
    }
}

/// A served core and the client's ends of its stdin and stdout.
fn start() -> (
    tokio::task::JoinHandle<Ended>,
    DuplexStream,
    tokio::io::Lines<BufReader<DuplexStream>>,
) {
    let (client_in, server_in) = tokio::io::duplex(1 << 16);
    let (server_out, client_out) = tokio::io::duplex(1 << 16);
    let core = Core::builder("test").build();
    let task =
        tokio::spawn(
            async move { serve(core, BufReader::new(server_in), server_out, &hello()).await },
        );
    (task, client_in, BufReader::new(client_out).lines())
}

async fn line(lines: &mut tokio::io::Lines<BufReader<DuplexStream>>) -> String {
    lines
        .next_line()
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| panic!("no line"))
}

#[tokio::test]
async fn hello_comes_first_then_ready_then_answers() {
    let (task, mut input, mut output) = start();
    assert_eq!(
        line(&mut output).await,
        r#"{"hello":{"version":"1.2.3","protocol":1,"os":"linux"}}"#
    );
    assert!(line(&mut output).await.contains("info.ready"));
    input
        .write_all(b"{\"ping\":{}}\n")
        .await
        .unwrap_or_default();
    input
        .write_all(b"{\"id\":7,\"method\":\"projects.list\"}\n")
        .await
        .unwrap_or_default();
    // The ping gets no answer: the next line answers id 7.
    assert!(line(&mut output).await.starts_with(r#"{"id":7,"#));
    drop(input);
    assert_eq!(task.await.ok(), Some(Ended::Closed));
}

#[tokio::test]
async fn a_line_that_is_too_long_or_not_text_ends_it() {
    let (task, mut input, _output) = start();
    let long = vec![b'x'; LINE_MAX + 2];
    let _ = input.write_all(&long).await;
    assert_eq!(task.await.ok(), Some(Ended::BadLine));

    let (task, mut input, _output) = start();
    input.write_all(b"\xff\xfe\n").await.unwrap_or_default();
    assert_eq!(task.await.ok(), Some(Ended::BadLine));
}

#[tokio::test(start_paused = true)]
async fn a_quiet_client_is_given_up_on_and_pings_keep_it() {
    let (task, mut input, mut output) = start();
    line(&mut output).await;
    line(&mut output).await;
    for _ in 0..3 {
        tokio::time::sleep(IDLE - Duration::from_secs(5)).await;
        input
            .write_all(format!("{PING}\n").as_bytes())
            .await
            .unwrap_or_default();
    }
    assert!(!task.is_finished());
    tokio::time::sleep(IDLE + Duration::from_secs(1)).await;
    assert_eq!(task.await.ok(), Some(Ended::Idle));
}

#[tokio::test(start_paused = true)]
async fn pings_sent_during_a_slow_write_still_count() {
    use tokio::io::AsyncReadExt;
    // Room for the hello and ready lines, not for the long answer below.
    let (client_in, server_in) = tokio::io::duplex(1 << 16);
    let (server_out, mut client_out) = tokio::io::duplex(512);
    let core = Core::builder("test").build();
    let task =
        tokio::spawn(
            async move { serve(core, BufReader::new(server_in), server_out, &hello()).await },
        );
    let mut input = client_in;
    // An unknown method answers with a long error that does not fit.
    input
        .write_all(b"{\"id\":1,\"method\":\"nope.nope\"}\n")
        .await
        .unwrap_or_default();
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_secs(14)).await;
        input
            .write_all(format!("{PING}\n").as_bytes())
            .await
            .unwrap_or_default();
    }
    // 56 s later the client reads again; the answer finally goes out.
    let mut seen = Vec::new();
    let mut chunk = vec![0; 1 << 16];
    while !String::from_utf8_lossy(&seen).contains("\"id\":1,") {
        let n = client_out.read(&mut chunk).await.unwrap_or_default();
        seen.extend_from_slice(&chunk[..n]);
    }
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(!task.is_finished());
    drop(input);
    assert_eq!(task.await.ok(), Some(Ended::Closed));
}

#[tokio::test]
async fn the_laptop_reads_the_hello_back_and_lines_keep_their_limit() {
    let (_task, _input, mut output) = start();
    let first = line(&mut output).await;
    let read: Result<HelloLine, _> = serde_json::from_str(&first);
    assert_eq!(read.ok().map(|l| l.hello), Some(hello()));

    let mut lines = Lines::with_limit(BufReader::new(&b"abcd\nabcdef\n"[..]), 4);
    assert_eq!(lines.next().await, Line::Text("abcd".into()));
    assert_eq!(lines.next().await, Line::Bad);
}

/// A served `--core` client and its ends, with what [`super::Attach`] adds.
struct Attached {
    task: tokio::task::JoinHandle<Ended>,
    input: DuplexStream,
    output: tokio::io::Lines<BufReader<DuplexStream>>,
    first: tokio::sync::oneshot::Receiver<()>,
    replace: tokio::sync::oneshot::Sender<()>,
    core: Core,
}

fn start_attached(resync: bool) -> Attached {
    start_with(resync, None)
}

fn start_with(resync: bool, app: Option<std::sync::Arc<dyn super::AppLines>>) -> Attached {
    start_limited(resync, app, None)
}

fn start_limited(
    resync: bool,
    app: Option<std::sync::Arc<dyn super::AppLines>>,
    line_max: Option<usize>,
) -> Attached {
    let (client_in, server_in) = tokio::io::duplex(1 << 16);
    let (server_out, client_out) = tokio::io::duplex(1 << 16);
    let (first_tx, first_rx) = tokio::sync::oneshot::channel();
    let (replace_tx, replace_rx) = tokio::sync::oneshot::channel();
    let core = Core::builder("test").build();
    let served = core.clone();
    let attach = super::Attach {
        first_line: Some(first_tx),
        replaced: Some(replace_rx),
        resync,
        app,
        line_max,
    };
    let task = tokio::spawn(async move {
        super::serve_client(
            served,
            BufReader::new(server_in),
            server_out,
            &hello(),
            attach,
        )
        .await
    });
    Attached {
        task,
        input: client_in,
        output: BufReader::new(client_out).lines(),
        first: first_rx,
        replace: replace_tx,
        core,
    }
}

#[tokio::test]
async fn an_attached_client_says_when_it_takes_over_and_hears_when_it_was_replaced() {
    let Attached {
        task,
        mut input,
        mut output,
        mut first,
        replace,
        ..
    } = start_attached(true);
    assert!(line(&mut output).await.starts_with(r#"{"hello":"#));
    assert!(line(&mut output).await.contains("info.ready"));
    assert!(line(&mut output).await.contains("info.resync"));
    // Nothing is taken over before the client's first line.
    assert!(first.try_recv().is_err());
    input
        .write_all(b"{\"ping\":{}}\n")
        .await
        .unwrap_or_default();
    assert!(first.await.is_ok());
    let _ = replace.send(());
    assert_eq!(line(&mut output).await, super::REPLACED);
    assert_eq!(task.await.ok(), Some(Ended::Replaced));
}

#[tokio::test]
async fn only_the_exact_quit_line_ends_a_core() {
    let Attached {
        task,
        mut input,
        mut output,
        first: _first,
        replace: _replace,
        ..
    } = start_attached(false);
    assert!(line(&mut output).await.starts_with(r#"{"hello":"#));
    assert!(line(&mut output).await.contains("info.ready"));
    // Not a quit: a request frame that only mentions it gets an answer.
    input
        .write_all(b"{\"id\":1,\"method\":\"projects.list\",\"quit\":{}}\n")
        .await
        .unwrap_or_default();
    assert!(line(&mut output).await.starts_with(r#"{"id":1,"#));
    input
        .write_all(b"{\"quit\":{}}\n")
        .await
        .unwrap_or_default();
    assert_eq!(task.await.ok(), Some(Ended::Quit));
}

/// Answers `{"echo": x}` with x and refuses anything else.
struct Echo;

impl super::AppLines for Echo {
    fn call(&self, call: serde_json::Value) -> super::AppAnswer {
        Box::pin(async move {
            call.get("echo")
                .cloned()
                .ok_or_else(|| "no such call".to_owned())
        })
    }
}

#[tokio::test]
async fn app_lines_are_answered_by_the_program_beside_the_core() {
    let mut c = start_with(false, Some(std::sync::Arc::new(Echo)));
    assert!(line(&mut c.output).await.starts_with(r#"{"hello""#));
    assert!(line(&mut c.output).await.contains("info.ready"));
    let send = |text: &str| format!("{text}\n").into_bytes();
    c.input
        .write_all(&send(r#"{"app":{"id":4,"call":{"echo":[1,2]}}}"#))
        .await
        .unwrap_or_default();
    assert_eq!(
        line(&mut c.output).await,
        r#"{"app":{"id":4,"result":[1,2]}}"#
    );
    c.input
        .write_all(&send(r#"{"app":{"id":5,"call":{"other":1}}}"#))
        .await
        .unwrap_or_default();
    assert_eq!(
        line(&mut c.output).await,
        r#"{"app":{"id":5,"error":"no such call"}}"#
    );
    // Anything else under "app" is not a call.
    c.input
        .write_all(&send(r#"{"app":{"id":6,"call":1,"more":2}}"#))
        .await
        .unwrap_or_default();
    assert_eq!(
        line(&mut c.output).await,
        r#"{"app":{"id":0,"error":"not an app line"}}"#
    );
}

#[tokio::test]
async fn without_a_program_beside_it_an_app_line_is_only_a_bad_frame() {
    let mut c = start_attached(false);
    assert!(line(&mut c.output).await.starts_with(r#"{"hello""#));
    assert!(line(&mut c.output).await.contains("info.ready"));
    c.input
        .write_all(b"{\"app\":{\"id\":4,\"call\":{\"echo\":1}}}\n")
        .await
        .unwrap_or_default();
    let answer = line(&mut c.output).await;
    assert!(answer.contains("error"), "{answer}");
    assert!(!answer.starts_with(r#"{"app""#), "{answer}");
}

/// Sends a piece of text being written in session `s`, the first of its
/// message or not.
fn piece(core: &Core, text: &str, start: bool) {
    use ovra_core::protocol::agents::{AgentsEvent, SessionId};
    core.emit(AgentsEvent::TextDelta {
        session: SessionId("s".into()),
        text: text.into(),
        seq: 1,
        start,
    });
}

#[tokio::test]
async fn text_being_written_reaches_a_client_only_for_the_sessions_it_watches() {
    let mut c = start_attached(false);
    assert!(line(&mut c.output).await.starts_with(r#"{"hello""#));
    assert!(line(&mut c.output).await.contains("info.ready"));
    // Before it asks, a client hears every piece.
    piece(&c.core, "early", false);
    assert!(line(&mut c.output).await.contains("early"));
    c.input
        .write_all(b"{\"id\":1,\"method\":\"agents.watch_text\",\"params\":{\"sessions\":[]}}\n")
        .await
        .unwrap_or_default();
    assert!(line(&mut c.output).await.starts_with(r#"{"id":1,"#));
    piece(&c.core, "middle", false);
    piece(&c.core, "first", true);
    let next = line(&mut c.output).await;
    assert!(next.contains("first"), "{next}");
}

#[tokio::test]
async fn a_client_may_be_given_another_line_limit() {
    let mut c = start_limited(false, None, Some(64));
    assert!(line(&mut c.output).await.starts_with(r#"{"hello""#));
    assert!(line(&mut c.output).await.contains("info.ready"));
    let long = format!("{{\"id\":1,\"method\":\"{}\"}}\n", "x".repeat(64));
    c.input.write_all(long.as_bytes()).await.unwrap_or_default();
    assert_eq!(c.task.await.ok(), Some(Ended::BadLine));
}
