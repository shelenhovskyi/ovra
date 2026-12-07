use std::io;
use std::net::SocketAddr;
use std::sync::Mutex;

use ovra_core::services::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use super::*;
use crate::dial::{Conn, Dial};
use crate::upstream::Upstream;

fn hosts() -> Vec<String> {
    vec![
        "api.example.com".to_owned(),
        "inside.example.com".to_owned(),
    ]
}

#[test]
fn only_https_to_a_named_host_on_443_without_credentials() {
    let ok = |url: &str| target(url, &hosts()).map_err(|e| e.message);
    assert_eq!(
        ok("https://api.example.com/v1/x?a=1#top"),
        Ok(("api.example.com".to_owned(), "/v1/x?a=1".to_owned()))
    );
    assert_eq!(
        ok("https://API.example.com:443"),
        Ok(("api.example.com".to_owned(), "/".to_owned()))
    );
    assert_eq!(
        ok("https://api.example.com?q=1"),
        Ok(("api.example.com".to_owned(), "/?q=1".to_owned()))
    );
    for bad in [
        "http://api.example.com/",
        "ftp://api.example.com/",
        "https://api.example.com:8443/",
        "https://user:pw@api.example.com/",
        "https://evil.example.com/",
        "https://api.example.com.evil.net/",
        "https://93.184.216.34/",
        "https://api.example.com/a b",
        "https://api.example.com/a\r\nX-Injected: 1",
        "https://api.example.com/\u{e9}",
        "api.example.com/",
    ] {
        assert!(ok(bad).is_err(), "{bad}");
    }
}

/// Answers `answer` to whatever is sent, keeping what was sent.
async fn answered(answer: &'static [u8], max: usize) -> (Fetched, String) {
    let (ours, mut theirs) = duplex(64 * 1024);
    let server = tokio::spawn(async move {
        let mut sent = Vec::new();
        let mut byte = [0u8; 1];
        while !sent.ends_with(b"\r\n\r\n") {
            if theirs.read(&mut byte).await.unwrap_or(0) == 0 {
                break;
            }
            sent.push(byte[0]);
        }
        let _ = theirs.write_all(answer).await;
        let _ = theirs.shutdown().await;
        String::from_utf8_lossy(&sent).into_owned()
    });
    let fetched = exchange(ours, "api.example.com", "/v1", max)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    (fetched, server.await.unwrap_or_default())
}

#[tokio::test]
async fn a_get_carries_nothing_of_the_person_s() {
    let (fetched, sent) = answered(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello", 100).await;
    assert_eq!(
        sent,
        "GET /v1 HTTP/1.1\r\nHost: api.example.com\r\nUser-Agent: Ovra\r\nAccept: */*\r\n\
         Accept-Encoding: identity\r\nConnection: close\r\n\r\n"
    );
    assert_eq!(
        fetched,
        Fetched {
            status: 200,
            body: b"hello".to_vec(),
            cut: false
        }
    );
}

#[tokio::test]
async fn a_chunked_body_is_joined_a_long_one_cut_and_a_redirect_answered() {
    let (fetched, _) = answered(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;x=y\r\nde\r\n0\r\n\r\n",
        100,
    )
    .await;
    assert_eq!((fetched.body, fetched.cut), (b"abcde".to_vec(), false));
    let (fetched, _) = answered(
        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789",
        4,
    )
    .await;
    assert_eq!((fetched.body, fetched.cut), (b"0123".to_vec(), true));
    let (fetched, _) = answered(
        b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/\r\nContent-Length: 0\r\n\r\n",
        100,
    )
    .await;
    assert_eq!((fetched.status, fetched.body.len()), (302, 0));
}

/// Resolves every name to `ip` and records each connection; connects
/// nowhere.
#[derive(Debug)]
struct To {
    ip: &'static str,
    connected: Mutex<Vec<SocketAddr>>,
}

impl Dial for To {
    fn resolve(&self, _: String, port: u16) -> BoxFuture<'_, io::Result<Vec<SocketAddr>>> {
        let ip = self.ip.parse().map_err(io::Error::other);
        Box::pin(async move { Ok(vec![SocketAddr::new(ip?, port)]) })
    }
    fn resolve_as_given(
        &self,
        host: String,
        port: u16,
    ) -> BoxFuture<'_, io::Result<Vec<SocketAddr>>> {
        self.resolve(host, port)
    }
    fn connect(&self, addr: SocketAddr) -> BoxFuture<'_, io::Result<Conn>> {
        crate::lock(&self.connected).push(addr);
        Box::pin(async { Err(io::ErrorKind::ConnectionRefused.into()) })
    }
}

#[tokio::test]
async fn a_host_that_resolves_to_a_private_address_is_never_connected_to() {
    for ip in ["10.0.0.5", "127.0.0.1", "169.254.169.254", "::1"] {
        let dial = Arc::new(To {
            ip,
            connected: Mutex::default(),
        });
        let shared = Shared {
            dial: dial.clone(),
            upstream: Upstream::default(),
        };
        let client = crate::tls::Roots::of(Vec::new())
            .client()
            .unwrap_or_else(|e| panic!("{e}"));
        let got = fetch(&shared, client, hosts(), "https://inside.example.com/", 100).await;
        assert_eq!(got.map_err(|e| e.code), Err(ErrorCode::Forbidden), "{ip}");
        assert!(crate::lock(&dial.connected).is_empty(), "{ip}");
    }
}

#[tokio::test]
async fn a_whole_answer_is_taken_without_waiting_for_the_server_to_close() {
    let (ours, mut theirs) = duplex(64 * 1024);
    let server = tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        let _ = theirs.read(&mut buf).await;
        let _ = theirs
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .await;
        // Never closes.
        std::future::pending::<()>().await;
        drop(theirs);
    });
    let fetched = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        exchange(ours, "api.example.com", "/", 100),
    )
    .await
    .unwrap_or_else(|_| panic!("waited for the server to close"))
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((fetched.body, fetched.cut), (b"ok".to_vec(), false));
    server.abort();
}
