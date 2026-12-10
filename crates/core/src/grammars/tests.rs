use std::sync::Arc;

use super::*;
use crate::fakes::{FakePinnedFiles, MemoryProjects};
use crate::protocol::Request;

fn core(files: Arc<FakePinnedFiles>) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .pinned_files(files)
        .build()
}

fn pin(bytes: &[u8]) -> Pinned {
    Pinned {
        sha256: hex_sha256(bytes),
        size: bytes.len() as u64,
        urls: vec!["https://example.test/g.wasm".into()],
    }
}

#[test]
fn every_pin_is_https_with_a_full_hash() {
    assert!(PINS.len() >= 7, "languages/downloads.json did not parse");
    for (file, pin) in PINS.iter() {
        assert!(file.ends_with(".wasm"), "{file}");
        assert_eq!(pin.sha256.len(), 64, "{file}");
        assert!(
            pin.sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "{file}"
        );
        assert!(pin.size > 0, "{file}");
        assert!(pin.urls.len() >= 2, "{file} needs a second source");
        assert!(pin.urls.iter().all(|u| u.starts_with("https://")), "{file}");
    }
}

#[tokio::test]
async fn hands_over_bytes_that_match_the_pin() {
    let files = Arc::new(FakePinnedFiles::default());
    let pin = pin(b"\0asm grammar");
    files.serve(&pin.sha256, b"\0asm grammar");
    let response = fetch(&core(files), "g.wasm", pin).await;
    assert_eq!(
        response,
        Ok(Response::Grammars(GrammarsResponse::Grammar {
            base64: "AGFzbSBncmFtbWFy".into()
        }))
    );
}

#[tokio::test]
async fn refuses_bytes_that_do_not_match_the_pin() {
    let files = Arc::new(FakePinnedFiles::default());
    let pin = pin(b"\0asm grammar");
    files.serve(&pin.sha256, b"\0asm grammaR");
    let Err(error) = fetch(&core(files), "g.wasm", pin).await else {
        panic!("wrong bytes were handed over");
    };
    assert_eq!(error.code, ErrorCode::Internal);
    assert!(error.message.contains("pinned hash"), "{}", error.message);
}

#[tokio::test]
async fn names_outside_the_pins_are_never_fetched() {
    let files = Arc::new(FakePinnedFiles::default());
    let core = core(files.clone());
    let request: Request = serde_json::from_value(serde_json::json!({
        "method": "grammars.get",
        "params": {"file": "https://evil.test/x.wasm"}
    }))
    .unwrap_or_else(|e| panic!("{e}"));
    let Err(error) = core.handle(request).await else {
        panic!("an unknown file was served");
    };
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(files.asked(), 0);
}

#[tokio::test]
async fn offline_is_an_error_the_editor_can_retry() {
    let files = Arc::new(FakePinnedFiles::default());
    let core = core(files.clone());
    let request: Request = serde_json::from_value(serde_json::json!({
        "method": "grammars.get",
        "params": {"file": "swift/tree-sitter-swift.wasm"}
    }))
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(core.handle(request).await.is_err());
    assert_eq!(files.asked(), 1);
}
