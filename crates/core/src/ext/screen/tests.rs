use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::*;

const EXT: &str = "acme.csv-table";

#[test]
fn every_answer_carries_the_policy_headers() {
    let served = Served::file(EXT, "text/html; charset=utf-8", b"<p>".to_vec());
    insta::assert_debug_snapshot!(served.headers);
    let refused = Served::refused(404, Some(EXT));
    assert_eq!(refused.headers[..5], served.headers[..5]);
    let stranger = Served::refused(403, None);
    assert_eq!(
        stranger.headers[0].1,
        "default-src 'none'; frame-ancestors 'none'"
    );
}

#[test]
fn only_plain_files_of_the_screens_own_folder_are_routed() {
    let at = |path: &str| route(&format!("ovra-ext://localhost{path}"), EXT);
    let (file, mime) = at("/acme.csv-table/view/index.html").unwrap_or_else(|s| panic!("{s}"));
    assert_eq!(
        (file.as_str(), mime),
        ("view/index.html", "text/html; charset=utf-8")
    );
    assert_eq!(
        at("/acme.csv-table/view/app.js?x=1#y").map(|(_, m)| m),
        Ok("text/javascript; charset=utf-8")
    );
    for (path, status) in [
        ("/acme.csv-table/", 404),
        ("/acme.csv-table/view/", 404),
        ("/acme.csv-table/view", 404),
        ("/acme.csv-table/../acme.other/view/index.html", 404),
        ("/acme.csv-table/./view/index.html", 404),
        ("/acme.csv-table/view/%2e%2e/x.js", 404),
        ("/acme.csv-table/view/%2E%2E%2Fx.js", 404),
        ("/acme.csv-table/view/a%20b.js", 404),
        ("/acme.csv-table/view/a\\b.js", 404),
        ("/acme.csv-table/view/index.html::$DATA", 404),
        ("/acme.csv-table/PROGRA~1/x.js", 404),
        ("/acme.csv-table/con.js", 404),
        ("/acme.csv-table/view/index.", 404),
        ("/acme.csv-table/view/app.wasm", 404),
        ("/acme.csv-table/view/run.sh", 404),
        ("/acme.csv-table/ovra-extension", 404),
        ("/acme.other/view/index.html", 403),
        ("/acme.csv-tablex/view/index.html", 403),
        ("/", 403),
    ] {
        assert_eq!(at(path).map(|_| ()), Err(status), "{path}");
    }
    for uri in [
        "ovra-ext://evil/acme.csv-table/view/index.html",
        "ovra-ext://localhost:80/acme.csv-table/view/index.html",
        "ovra-ext://u:p@localhost/acme.csv-table/view/index.html",
        "tauri://localhost/acme.csv-table/view/index.html",
        "https://localhost/acme.csv-table/view/index.html",
    ] {
        assert_eq!(route(uri, EXT).map(|_| ()), Err(403), "{uri}");
    }
}

#[test]
fn navigation_stays_on_the_screens_own_path() {
    assert!(stays_on(
        "ovra-ext://localhost/acme.csv-table/view/index.html",
        EXT
    ));
    assert!(stays_on(
        "ovra-ext://localhost/acme.csv-table/other.html#x",
        EXT
    ));
    for refused in [
        "ovra-ext://localhost/acme.other/view/index.html",
        "ovra-ext://localhost/acme.csv-tablex/index.html",
        "ovra-ext://localhost/",
        "ovra-ext://evil/acme.csv-table/view/index.html",
        "http://localhost:8080/",
        "https://example.com/",
        "tauri://localhost/",
        "ipc://localhost/ovra_call",
        "data:text/html,<p>",
        "blob:ovra-ext://localhost/1234",
        "about:blank",
        "javascript:alert(1)",
        "file:///etc/passwd",
    ] {
        assert!(!stays_on(refused, EXT), "{refused}");
    }
}

#[test]
fn a_link_opens_only_as_plain_https_with_its_host_in_punycode() {
    let ok = |text: &str| link(text).unwrap_or_else(|e| panic!("{text}: {e}"));
    assert_eq!(
        ok("https://example.com/a?b=1#c"),
        Link {
            url: "https://example.com/a?b=1#c".into(),
            host: "example.com".into()
        }
    );
    assert_eq!(
        ok("https://b\u{fc}cher.example/").host,
        "xn--bcher-kva.example"
    );
    assert_eq!(ok("https://\u{430}pple.com/").host, "xn--pple-43d.com");
    let long = format!("https://example.com/{}", "a".repeat(MAX_LINK));
    for refused in [
        "http://example.com/",
        "javascript:alert(1)",
        "data:text/html,x",
        "file:///etc/passwd",
        "ovra-ext://localhost/x/",
        "https://user@example.com/",
        "https://user:pw@example.com/",
        "https://example.com/\u{202E}gpj.exe",
        "https://example.com/\u{200B}",
        "https://example.com/\n",
        " https://example.com/",
        "https://exa mple.com/",
        "not a link",
        "",
        &long,
    ] {
        assert!(link(refused).is_err(), "{refused:?}");
    }
}

#[test]
fn past_twenty_changes_a_second_only_the_latest_waits() {
    let start = Instant::now();
    let mut changes = Changes::default();
    for n in 0..CHANGES_PER_SECOND {
        assert_eq!(
            changes.offer(start, n.to_string()),
            Offer::Now(n.to_string())
        );
    }
    let at = start + Duration::from_millis(100);
    assert_eq!(
        changes.offer(at, "a".into()),
        Offer::Hold {
            at: start + Duration::from_secs(1)
        }
    );
    assert_eq!(changes.offer(at, "b".into()), Offer::Held);
    // Its second is over but the flush has not run yet: still held.
    let late = start + Duration::from_millis(1_200);
    assert_eq!(changes.offer(late, "c".into()), Offer::Held);
    assert_eq!(changes.flush(late), Some("c".into()));
    assert_eq!(changes.flush(late), None);
    for n in 1..CHANGES_PER_SECOND {
        assert!(matches!(changes.offer(late, n.to_string()), Offer::Now(_)));
    }
    assert!(matches!(
        changes.offer(late, "d".into()),
        Offer::Hold { .. }
    ));
    // A new second after the flush goes through at once.
    let next = late + Duration::from_secs(1);
    assert_eq!(changes.flush(next), Some("d".into()));
    let after = next + Duration::from_secs(2);
    assert_eq!(changes.offer(after, "e".into()), Offer::Now("e".into()));
}

#[test]
fn a_theme_is_a_few_short_plain_tokens() {
    let theme = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>()
    };
    assert!(theme_ok(&theme(&[
        ("--s1", "#fff"),
        ("--mono", "\"JetBrains Mono\", monospace")
    ])));
    assert!(theme_ok(&theme(&[])));
    for bad in [
        theme(&[("s1", "#fff")]),
        theme(&[("--S1", "#fff")]),
        theme(&[("--", "#fff")]),
        theme(&[("--s1", &"x".repeat(201))]),
        theme(&[("--s1", "red\u{202E}")]),
        theme(&[("--s1", "red\n")]),
        (0..65)
            .map(|n| (format!("--t{n}"), "x".to_owned()))
            .collect(),
    ] {
        assert!(!theme_ok(&bad), "{bad:?}");
    }
}
