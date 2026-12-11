#![allow(clippy::unwrap_used)]

use ovra_services::fakes::wait;
use ovra_services::{AppPages, ScreenPage};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::{MAX_BYTES, MAX_ORIGINS, MAX_PAGES, ScreenPages};

fn page(html: &str) -> ScreenPage {
    ScreenPage {
        html: html.into(),
        csp: "default-src 'none'; script-src 'self' 'unsafe-inline'".into(),
    }
}

fn pages() -> ScreenPages {
    ScreenPages::new(&[
        "tauri://localhost".to_owned(),
        "http://127.0.0.1:9".to_owned(),
    ])
}

/// `url`'s port and path.
fn split(url: &str) -> (u16, String) {
    let rest = url.strip_prefix("http://localhost:").unwrap();
    let (port, path) = rest.split_once('/').unwrap();
    (port.parse().unwrap(), format!("/{path}"))
}

/// A raw request; the whole answer, or "" when the listener is gone.
async fn get(port: u16, method: &str, path: &str, host: Option<&str>) -> String {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)).await else {
        return String::new();
    };
    let host = host.map_or_else(|| format!("localhost:{port}"), str::to_owned);
    let request = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    if stream.write_all(request.as_bytes()).await.is_err() {
        return String::new();
    }
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer).await;
    answer
}

#[tokio::test]
async fn a_screen_is_served_only_at_its_own_path_with_its_policy() {
    let pages = pages();
    let url = pages.serve("s1/docs", page("<p>chart</p>")).await.unwrap();
    let (port, path) = split(&url);
    let answer = get(port, "GET", &path, None).await;
    assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"), "{answer}");
    assert!(answer.ends_with("<p>chart</p>"));
    for header in [
        "Content-Type: text/html; charset=utf-8",
        "Cache-Control: no-store",
        "Referrer-Policy: no-referrer",
        "X-DNS-Prefetch-Control: off",
        "Clear-Site-Data: \"storage\"",
        "Content-Security-Policy: default-src 'none'; script-src 'self' 'unsafe-inline'; \
         frame-ancestors tauri://localhost http://127.0.0.1:9",
    ] {
        assert!(answer.contains(&format!("{header}\r\n")), "{header}");
    }
    for (method, path, host, status) in [
        ("GET", "/", None, "404"),
        ("GET", "/sw.js", None, "404"),
        ("GET", &format!("{path}/x"), None, "404"),
        ("POST", path.as_str(), None, "405"),
        ("HEAD", path.as_str(), None, "405"),
        ("GET", path.as_str(), Some("evil.test"), "421"),
    ] {
        let answer = get(port, method, path, host).await;
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status} ")),
            "{method} {path}: {answer}"
        );
        assert!(!answer.contains("chart"));
    }
}

#[tokio::test]
async fn one_origin_per_key_and_closing_it_stops_its_listener() {
    let pages = pages();
    let first = pages.serve("s1/docs", page("one")).await.unwrap();
    let second = pages.serve("s1/docs", page("two")).await.unwrap();
    let other = pages.serve("s1/maps", page("three")).await.unwrap();
    assert_eq!(split(&first).0, split(&second).0);
    assert_ne!(first, second);
    assert_ne!(split(&first).0, split(&other).0);
    pages.close("s1/docs");
    let (port, path) = split(&first);
    wait::until_async("the closed origin's listener stopped", async || {
        !get(port, "GET", &path, None).await.contains("one")
    })
    .await;
    let (port, path) = split(&other);
    assert!(get(port, "GET", &path, None).await.ends_with("three"));
}

#[tokio::test]
async fn an_origin_keeps_its_newest_pages_and_origins_are_capped() {
    let pages = pages();
    let oldest = pages.serve("s1/docs", page("oldest")).await.unwrap();
    for _ in 0..MAX_PAGES {
        pages.serve("s1/docs", page("newer")).await.unwrap();
    }
    let (port, path) = split(&oldest);
    assert!(
        get(port, "GET", &path, None)
            .await
            .starts_with("HTTP/1.1 404 ")
    );
    for n in 2..=MAX_ORIGINS {
        pages.serve(&format!("s{n}/docs"), page("x")).await.unwrap();
    }
    assert!(pages.serve("s99/docs", page("x")).await.is_err());
    pages.close("s1/docs");
    assert!(pages.serve("s99/docs", page("x")).await.is_ok());
}

#[tokio::test]
async fn a_policy_of_more_than_one_line_is_refused() {
    let pages = pages();
    let mut bad = page("x");
    bad.csp.push_str("\r\nSet-Cookie: a=b");
    assert!(pages.serve("s1/docs", bad).await.is_err());
}

#[tokio::test]
async fn an_origin_keeps_at_most_its_bytes_of_pages() {
    let pages = pages();
    let big = "x".repeat(MAX_BYTES / 2);
    let first = pages.serve("s1/docs", page(&big)).await.unwrap();
    let second = pages.serve("s1/docs", page(&big)).await.unwrap();
    let third = pages.serve("s1/docs", page("small")).await.unwrap();
    let (port, path) = split(&first);
    assert!(
        get(port, "GET", &path, None)
            .await
            .starts_with("HTTP/1.1 404 ")
    );
    for url in [second, third] {
        let (port, path) = split(&url);
        let host = format!("127.0.0.1:{port}");
        assert!(
            get(port, "GET", &path, Some(&host))
                .await
                .starts_with("HTTP/1.1 200 ")
        );
    }
    // Closing a key never served does nothing.
    pages.close("s9/none");
}
