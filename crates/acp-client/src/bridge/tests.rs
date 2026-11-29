use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};

use super::*;

const TOKEN: &str = "c0ffee";

/// Answers every request with its method, as the core answers one.
fn echo() -> Call {
    Arc::new(|message: Value| {
        Box::pin(async move {
            let id = message.get("id")?.clone();
            Some(json!({"id": id, "result": {"method": message["method"]}}))
        })
    })
}

/// The bridge's end of a connection the server serves.
fn served() -> (
    WriteHalf<DuplexStream>,
    tokio::io::Lines<BufReader<ReadHalf<DuplexStream>>>,
) {
    let (client, server) = tokio::io::duplex(1 << 16);
    let (read, write) = tokio::io::split(server);
    tokio::spawn(connection(read, write, TOKEN.into(), echo()));
    let (read, write) = tokio::io::split(client);
    (write, BufReader::new(read).lines())
}

#[tokio::test]
async fn messages_are_answered_after_the_token_only() {
    let (mut to, mut from) = served();
    to.write_all(b"c0ffee\n{\"id\":1,\"method\":\"tools/list\"}\n")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // A notification gets no answer; a line that is no JSON is skipped.
    to.write_all(
        b"{\"method\":\"notifications/initialized\"}\nnot json\n{\"id\":2,\"method\":\"ping\"}\n",
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let mut got = Vec::new();
    for _ in 0..2 {
        let line = from.next_line().await.ok().flatten().unwrap_or_default();
        got.push(serde_json::from_str::<Value>(&line).unwrap_or_default());
    }
    got.sort_by_key(|v| v["id"].as_u64());
    assert_eq!(
        got,
        [
            json!({"id": 1, "result": {"method": "tools/list"}}),
            json!({"id": 2, "result": {"method": "ping"}}),
        ]
    );
}

#[tokio::test]
async fn a_wrong_or_missing_token_ends_the_connection_unanswered() {
    for first in ["c0ffef\n", "\n", "{\"id\":1,\"method\":\"tools/list\"}\n"] {
        let (mut to, mut from) = served();
        to.write_all(first.as_bytes())
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = to.write_all(b"{\"id\":2,\"method\":\"ping\"}\n").await;
        assert_eq!(from.next_line().await.ok().flatten(), None, "{first:?}");
    }
}

#[test]
fn tokens_compare_whole() {
    assert!(same(b"abc", b"abc"));
    assert!(!same(b"abc", b"abd"));
    assert!(!same(b"abc", b"ab"));
    assert!(!same(b"", b"a"));
}

#[tokio::test]
async fn the_bridge_relays_its_stdio_through_the_socket() {
    let dir = std::env::temp_dir().join(format!("ovra-mcp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let socket = dir.join("s");
    let listener = UnixListener::bind(&socket).unwrap_or_else(|e| panic!("{e}"));
    tokio::spawn(serve(listener, TOKEN.into(), echo()));
    let output = tokio::task::spawn_blocking(move || {
        let input = std::io::Cursor::new(b"{\"id\":7,\"method\":\"initialize\"}\n".to_vec());
        let mut output = Vec::new();
        relay(&socket, TOKEN, input, &mut output).map(|()| output)
    })
    .await
    .unwrap_or_else(|e| panic!("{e}"))
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        serde_json::from_slice::<Value>(&output).unwrap_or_default(),
        json!({"id": 7, "result": {"method": "initialize"}})
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_bridge_has_a_private_folder_gone_when_it_is() {
    let call = echo();
    let bridge = Bridge::listen(call).unwrap_or_else(|e| panic!("{e}"));
    let dir = bridge.dir().to_path_buf();
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(&dir)
            .unwrap_or_else(|e| panic!("{e}"))
            .permissions(),
    );
    assert_eq!(mode & 0o777, 0o700);
    let server = bridge.server(Path::new("/opt/ovra/ovra-daemon"));
    assert_eq!(server["name"], "ovra");
    assert_eq!(server["command"], "/opt/ovra/ovra-daemon");
    assert_eq!(server["args"][0], FLAG);
    assert_eq!(server["args"][1], dir.join("s").to_string_lossy().as_ref());
    assert_eq!(server["env"][0]["name"], TOKEN_VAR);
    assert_eq!(server["env"][0]["value"].as_str().map(str::len), Some(64));
    drop(bridge);
    assert!(!dir.exists());
}

#[tokio::test]
async fn a_dropped_bridge_ends_its_connections_and_their_calls() {
    let bridge = Bridge::listen(echo()).unwrap_or_else(|e| panic!("{e}"));
    let stream = tokio::net::UnixStream::connect(bridge.dir().join("s"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let (read, mut to) = stream.into_split();
    let mut from = BufReader::new(read).lines();
    let token = bridge.token.clone();
    to.write_all(format!("{token}\n{{\"id\":1,\"method\":\"ping\"}}\n").as_bytes())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(from.next_line().await.ok().flatten().is_some());
    drop(bridge);
    let _ = to.write_all(b"{\"id\":2,\"method\":\"ping\"}\n").await;
    assert_eq!(from.next_line().await.ok().flatten(), None);
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_never_sends_its_token_is_closed() {
    let (_to, mut from) = served();
    assert_eq!(from.next_line().await.ok().flatten(), None);
}

#[test]
fn a_deep_temporary_folder_gives_way_to_tmp() {
    let deep = PathBuf::from(format!("/{}", "d".repeat(100)));
    assert_eq!(base(deep), Path::new("/tmp"));
    assert_eq!(base("/var/tmp".into()), Path::new("/var/tmp"));
}

#[tokio::test]
async fn a_connection_past_the_limit_is_closed() {
    let bridge = Bridge::listen(echo()).unwrap_or_else(|e| panic!("{e}"));
    let connect = || tokio::net::UnixStream::connect(bridge.dir().join("s"));
    let mut open = Vec::new();
    for _ in 0..MAX_CONNECTIONS {
        open.push(connect().await.unwrap_or_else(|e| panic!("{e}")));
    }
    let extra = connect().await.unwrap_or_else(|e| panic!("{e}"));
    let mut from = BufReader::new(extra).lines();
    assert_eq!(from.next_line().await.ok().flatten(), None);
}

#[tokio::test]
async fn a_connection_runs_only_so_many_calls_at_once() {
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let release = Arc::new(tokio::sync::Notify::new());
    let call: Call = {
        let (started, release) = (started.clone(), release.clone());
        Arc::new(move |message: Value| {
            let (started, release) = (started.clone(), release.clone());
            Box::pin(async move {
                started.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                release.notified().await;
                Some(json!({"id": message["id"]}))
            })
        })
    };
    let (client, server) = tokio::io::duplex(1 << 16);
    let (read, write) = tokio::io::split(server);
    tokio::spawn(connection(read, write, TOKEN.into(), call));
    let (read, mut to) = tokio::io::split(client);
    let mut lines = format!("{TOKEN}\n");
    for id in 0..=MAX_CALLS {
        lines.push_str(&format!("{{\"id\":{id}}}\n"));
    }
    to.write_all(lines.as_bytes())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let count = || started.load(std::sync::atomic::Ordering::SeqCst);
    while count() < MAX_CALLS {
        tokio::task::yield_now().await;
    }
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
    assert_eq!(count(), MAX_CALLS);
    release.notify_one();
    while count() < MAX_CALLS + 1 {
        tokio::task::yield_now().await;
    }
    drop(read);
}
