use std::sync::Mutex;

use super::*;

const GRAMMAR: &[u8] = b"\0asm a grammar";

fn pin() -> Pinned {
    Pinned {
        sha256: Sha256::digest(GRAMMAR)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        size: GRAMMAR.len() as u64,
        urls: vec![
            "https://one.test/g.wasm".into(),
            "https://two.test/g.wasm".into(),
        ],
    }
}

/// Answers each URL from `answers` and records what was asked.
fn serving(
    dir: &Path,
    answers: &'static [(&'static str, Option<&'static [u8]>)],
) -> (PinnedDownloads, Arc<Mutex<Vec<String>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let files = PinnedDownloads::with_fetch(
        dir,
        Box::new(move |url, _| {
            log.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(url.to_owned());
            answers
                .iter()
                .find(|(u, _)| *u == url)
                .and_then(|(_, b)| b.map(<[u8]>::to_vec))
                .ok_or_else(|| "offline".to_owned())
        }),
    );
    (files, asked)
}

fn asked(log: &Mutex<Vec<String>>) -> Vec<String> {
    log.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

#[test]
fn fetches_once_then_keeps_the_copy() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (files, log) = serving(data.path(), &[("https://one.test/g.wasm", Some(GRAMMAR))]);
    assert_eq!(files.get(&pin()).ok().as_deref(), Some(GRAMMAR));
    assert_eq!(files.get(&pin()).ok().as_deref(), Some(GRAMMAR));
    assert_eq!(asked(&log), ["https://one.test/g.wasm"]);
    assert!(data.path().join("grammars").join(pin().sha256).is_file());
}

#[test]
fn skips_a_source_that_serves_other_bytes() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (files, log) = serving(
        data.path(),
        &[
            ("https://one.test/g.wasm", Some(b"\0asm a grammaR")),
            ("https://two.test/g.wasm", Some(GRAMMAR)),
        ],
    );
    assert_eq!(files.get(&pin()).ok().as_deref(), Some(GRAMMAR));
    assert_eq!(asked(&log).len(), 2);
}

#[test]
fn a_broken_copy_is_fetched_again() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let dir = data.path().join("grammars");
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    fs::write(dir.join(pin().sha256), b"tampered").unwrap_or_else(|e| panic!("{e}"));
    let (files, log) = serving(data.path(), &[("https://one.test/g.wasm", Some(GRAMMAR))]);
    assert_eq!(files.get(&pin()).ok().as_deref(), Some(GRAMMAR));
    assert_eq!(asked(&log).len(), 1);
    assert_eq!(
        fs::read(dir.join(pin().sha256)).ok().as_deref(),
        Some(GRAMMAR)
    );
}

#[test]
fn offline_says_why_and_keeps_nothing() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (files, _) = serving(data.path(), &[]);
    let Err(error) = files.get(&pin()) else {
        panic!("served without a source");
    };
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert!(error.message.contains("two.test"), "{}", error.message);
    assert!(fs::read_dir(data.path().join("grammars")).map_or(true, |mut d| d.next().is_none()));
}

#[test]
fn a_pin_that_is_not_a_hash_never_names_a_path() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (files, log) = serving(data.path(), &[]);
    let bad = Pinned {
        sha256: "../extensions/x".into(),
        ..pin()
    };
    assert!(files.get(&bad).is_err());
    assert!(asked(&log).is_empty());
}

#[test]
fn the_real_agent_refuses_plain_http() {
    let agent = agent();
    let Err(error) = fetch(&agent, "http://127.0.0.1:9/g.wasm", 10) else {
        panic!("plain HTTP was fetched");
    };
    assert!(error.to_lowercase().contains("https"), "{error}");
}

#[test]
fn a_link_in_place_of_the_copy_is_replaced_not_followed() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let dir = data.path().join("grammars");
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    let elsewhere = data.path().join("elsewhere");
    fs::write(&elsewhere, GRAMMAR).unwrap_or_else(|e| panic!("{e}"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&elsewhere, dir.join(pin().sha256))
        .unwrap_or_else(|e| panic!("{e}"));
    fs::write(dir.join(format!(".{}.1.2.part", pin().sha256)), b"half")
        .unwrap_or_else(|e| panic!("{e}"));
    let (files, log) = serving(data.path(), &[("https://one.test/g.wasm", Some(GRAMMAR))]);
    assert_eq!(files.get(&pin()).ok().as_deref(), Some(GRAMMAR));
    #[cfg(unix)]
    assert_eq!(asked(&log).len(), 1, "the link was followed");
    #[cfg(not(unix))]
    drop(log);
    let kept = dir.join(pin().sha256);
    assert!(fs::symlink_metadata(&kept).is_ok_and(|m| m.is_file()));
    let left: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{e}"))
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(fs::read(&elsewhere).ok().as_deref(), Some(GRAMMAR));
}
