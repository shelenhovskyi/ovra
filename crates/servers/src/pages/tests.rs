#![allow(clippy::unwrap_used)]

use std::path::Path;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::StaticPages as Pages;

/// A raw request to `url`'s server; the whole answer, head and body.
async fn get(base: &str, method: &str, path: &str, host: Option<&str>) -> String {
    let port = base
        .trim_start_matches("http://localhost:")
        .split('/')
        .next()
        .unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap()))
        .await
        .unwrap();
    let host = host.map_or_else(|| format!("localhost:{port}"), str::to_owned);
    let request = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

fn port(base: &str) -> String {
    base.trim_start_matches("http://localhost:")
        .split('/')
        .next()
        .unwrap()
        .to_owned()
}

fn token(base: &str) -> String {
    base.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap()
        .to_owned()
}

fn site(dir: &Path) {
    std::fs::create_dir_all(dir.join("site/img")).unwrap();
    std::fs::write(dir.join("site/index.html"), "<h1>Slides</h1>").unwrap();
    std::fs::write(dir.join("site/app.js"), "go()").unwrap();
    std::fs::write(dir.join(".env"), "KEY=secret").unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git/config"), "[core]").unwrap();
}

#[tokio::test]
async fn serves_the_folders_files_with_the_live_script_in_pages() {
    let dir = tempfile::tempdir().unwrap();
    site(dir.path());
    let pages = Pages::default();
    let base = pages.serve(dir.path().to_owned(), true).await.unwrap();
    let t = token(&base);
    assert_eq!(
        base,
        pages.serve(dir.path().to_owned(), true).await.unwrap(),
        "same folder, same address"
    );

    let page = get(&base, "GET", &format!("/{t}/site/index.html"), None).await;
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(page.contains("Content-Type: text/html; charset=utf-8"));
    assert!(
        page.contains("connect-src 'self' https:;"),
        "the web where the agent reaches it: {page}"
    );
    assert!(page.contains("<h1>Slides</h1>"));
    assert!(page.contains(&format!("<script src=\"/{t}/.ovra/live.js\"></script>")));

    let index = get(&base, "GET", &format!("/{t}/site/"), None).await;
    assert!(index.contains("<h1>Slides</h1>"));
    let bare = get(&base, "GET", &format!("/{t}/s%69te"), None).await;
    assert!(
        bare.starts_with("HTTP/1.1 301") && bare.contains(&format!("Location: /{t}/site/\r\n")),
        "{bare}"
    );

    let script = get(&base, "GET", &format!("/{t}/site/app.js?v=2"), None).await;
    assert!(
        script.contains("text/javascript") && script.ends_with("go()"),
        "not a page: no live script"
    );

    let head = get(&base, "HEAD", &format!("/{t}/site/index.html"), None).await;
    assert!(head.starts_with("HTTP/1.1 200") && !head.contains("Slides"));
    assert!(
        get(&base, "GET", &format!("/{t}/.ovra/live.js"), None)
            .await
            .contains("location.reload")
    );
    // Under a sandbox: no scripts, Ovra's neither, and its own origin.
    let boxed = pages.serve(dir.path().to_owned(), false).await.unwrap();
    assert_ne!(port(&boxed), port(&base));
    let quiet = get(
        &boxed,
        "GET",
        &format!("/{}/site/index.html", token(&boxed)),
        None,
    )
    .await;
    assert!(
        quiet.contains("script-src 'none'") && quiet.contains("connect-src 'none'"),
        "{quiet}"
    );
    assert!(quiet.ends_with("<h1>Slides</h1>"), "{quiet}");
    assert!(
        get(&boxed, "GET", &format!("/{t}/site/index.html"), None)
            .await
            .starts_with("HTTP/1.1 404"),
        "another folder's token"
    );
}

#[tokio::test]
async fn refuses_what_is_outside_hidden_or_asked_wrongly() {
    let dir = tempfile::tempdir().unwrap();
    site(dir.path());
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("id_rsa"), "PRIVATE").unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("id_rsa"),
        dir.path().join("site/key.html"),
    )
    .unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("site/out")).unwrap();
    let pages = Pages::default();
    let base = pages.serve(dir.path().join("site"), true).await.unwrap();
    let t = token(&base);

    for path in [
        format!("/{t}/../.env"),
        format!("/{t}/%2e%2e/.env"),
        format!("/{t}/..%2f.env"),
        format!("/{t}/%2E%2E%2F.env"),
        format!("/{t}/key.html"),
        format!("/{t}/out/id_rsa"),
        format!("/{t}/img%5c..%5c..%5c.env"),
        format!("/{t}//etc/passwd"),
        format!("/{t}/index.html%00"),
        "/0000/index.html".to_owned(),
        "/index.html".to_owned(),
    ] {
        let answer = get(&base, "GET", &path, None).await;
        assert!(answer.starts_with("HTTP/1.1 404"), "{path}: {answer}");
        assert!(
            !answer.contains("PRIVATE") && !answer.contains("secret"),
            "{path}"
        );
    }
    let whole = pages.serve(dir.path().to_owned(), true).await.unwrap();
    let w = token(&whole);
    // Each folder on a port of its own: another folder's token is unknown there.
    let theirs = get(&whole, "GET", &format!("/{t}/index.html"), None).await;
    assert!(theirs.starts_with("HTTP/1.1 404"), "{theirs}");
    for path in [
        format!("/{w}/.env"),
        format!("/{w}/.git/config"),
        format!("/{w}/site/.ovra/v/../../.env"),
    ] {
        let answer = get(&whole, "GET", &path, None).await;
        assert!(answer.starts_with("HTTP/1.1 404"), "{path}: {answer}");
    }

    let page = format!("/{t}/index.html");
    assert!(
        get(&base, "GET", &page, Some("evil.example:80"))
            .await
            .starts_with("HTTP/1.1 421")
    );
    assert!(
        get(&base, "POST", &page, None)
            .await
            .starts_with("HTTP/1.1 405")
    );
    assert!(
        get(&base, "GET", &page, None)
            .await
            .contains("connect-src 'self' https:;"),
        "open web asked"
    );
}

#[tokio::test]
async fn the_version_of_a_pages_folder_changes_with_its_files() {
    let dir = tempfile::tempdir().unwrap();
    site(dir.path());
    let pages = Pages::default();
    let base = pages.serve(dir.path().to_owned(), false).await.unwrap();
    let t = token(&base);
    let asked = format!("/{t}/.ovra/v/site/");
    let version = || get(&base, "GET", &asked, None);
    let before = version().await;
    assert!(before.starts_with("HTTP/1.1 200"), "{before}");
    assert_eq!(before, version().await);
    std::fs::write(dir.path().join("site/img/new.svg"), "<svg/>").unwrap();
    assert_ne!(before, version().await);
    let ignored = version().await;
    std::fs::write(dir.path().join("site/.cache"), "x").unwrap();
    assert_eq!(ignored, version().await, "dot names do not count");
}

#[tokio::test]
async fn a_folder_only_tightens_and_its_pages_reach_no_name_without_scripts() {
    let dir = tempfile::tempdir().unwrap();
    site(dir.path());
    std::fs::write(
        dir.path().join("site/hints.html"),
        "<link rel=stylesheet href=a.css><LINK rel=\"preconnect\" href=\"https://x.example\">\
         <link rel=dns-prefetch href=//y.example><link rel=\"pre&#99;onnect\" href=https://z.example>\
         <link href=b.css rel='stylesheet'><meta charset=utf-8>\
         <META HTTP-EQUIV=refresh content=\"0;url=http://localhost:9/x\">\
         <link title=\"x rel=stylesheet >\" rel=preconnect href=https://s.example>\
         <meta name=\"a>\" http-equiv=refresh content=\"0;url=http://s.example/\"><p>ok</p>",
    )
    .unwrap();
    let pages = Pages::default();
    let open = pages.serve(dir.path().to_owned(), true).await.unwrap();
    let page = format!("/{}/site/index.html", token(&open));
    assert!(
        get(&open, "GET", &page, None)
            .await
            .starts_with("HTTP/1.1 200")
    );
    // An agent of the project now runs in a sandbox: the address with scripts goes.
    let closed = pages.serve(dir.path().to_owned(), false).await.unwrap();
    assert!(
        get(&open, "GET", &page, None)
            .await
            .starts_with("HTTP/1.1 404")
    );
    let hints = get(
        &closed,
        "GET",
        &format!("/{}/site/hints.html", token(&closed)),
        None,
    )
    .await;
    assert!(hints.contains("X-DNS-Prefetch-Control: off\r\n"), "{hints}");
    assert!(
        hints.ends_with(
            "<link rel=stylesheet href=a.css><xoff rel=\"preconnect\" href=\"https://x.example\">\
             <xoff rel=dns-prefetch href=//y.example><xoff rel=\"pre&#99;onnect\" href=https://z.example>\
             <link href=b.css rel='stylesheet'><xoff charset=utf-8>\
             <xoff HTTP-EQUIV=refresh content=\"0;url=http://localhost:9/x\">\
             <xoff title=\"x rel=stylesheet >\" rel=preconnect href=https://s.example>\
             <xoff name=\"a>\" http-equiv=refresh content=\"0;url=http://s.example/\"><p>ok</p>"
        ),
        "{hints}"
    );
    // UTF-16 would hide its tags from the renaming: refused.
    let wide: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(
            "<link rel=preconnect href=https://w.example>"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        )
        .collect();
    std::fs::write(dir.path().join("site/wide.html"), wide).unwrap();
    let wide = get(
        &closed,
        "GET",
        &format!("/{}/site/wide.html", token(&closed)),
        None,
    )
    .await;
    assert!(wide.starts_with("HTTP/1.1 415"), "{wide}");
    // An SVG shows as a picture, never as a document that could hold hints of its own.
    std::fs::write(dir.path().join("site/img/a.svg"), "<svg/>").unwrap();
    let svg = format!("/{}/site/img/a.svg", token(&closed));
    assert!(
        get(&closed, "GET", &svg, None)
            .await
            .starts_with("HTTP/1.1 404")
    );
    let as_image = format!("localhost:{}\r\nSec-Fetch-Dest: image", port(&closed));
    let picture = get(&closed, "GET", &svg, Some(&as_image)).await;
    assert!(picture.starts_with("HTTP/1.1 200"), "{picture}");
    // Asked for with the web again (no sandbox any more): a new address, never the old one.
    let again = pages.serve(dir.path().to_owned(), true).await.unwrap();
    assert_ne!(again, open);
}
