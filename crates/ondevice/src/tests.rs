//! The Rust side against a shell script that speaks the helper's lines.

use super::*;
use ovra_core::Core;
use ovra_services::protocol::Event;

const SCRIPT: &str = r#"#!/bin/sh
case "$1" in
can) echo '{"dictation":true,"model":false}' ;;
name) read -r job; case "$job" in *'"kinds":["bug"'*) echo '{"name":"Fix login","kind":"bug"}' ;; *) echo '{"error":"no kinds"}' ;; esac ;;
listen)
  echo '{"listening":true}'
  echo '{"heard":"fix"}'
  echo '{"heard":"fix it"}'
  read -r stop
  echo '{"heard":"fix it now"}'
  echo '{"done":true}' ;;
deaf) ;;
esac
"#;

fn service(dir: &Path, script: &str) -> SwiftOnDevice {
    SwiftOnDevice::with_helper(
        dir,
        Box::leak(script.as_bytes().to_vec().into_boxed_slice()),
    )
}

#[tokio::test]
async fn it_asks_the_helper_once_what_the_computer_can_do() {
    let dir = tempfile::tempdir().expect("dir");
    let here = service(dir.path(), SCRIPT);
    let can = here.can().await;
    assert!(can.dictation && !can.model);
    // Read once: a changed helper is not asked again.
    std::fs::write(dir.path().join("ondevice/ovra-ondevice"), "#!/bin/sh\n").expect("write");
    assert_eq!(here.can().await, can);
}

#[tokio::test]
async fn a_build_without_a_helper_can_do_nothing() {
    let dir = tempfile::tempdir().expect("dir");
    let here = SwiftOnDevice::with_helper(dir.path(), b"");
    assert_eq!(here.can().await, OnDeviceCan::default());
    let ask = NameAsk {
        instructions: String::new(),
        prompt: "x".into(),
        kinds: Vec::new(),
    };
    let asked = here.name_task(ask).await.map_err(|e| e.code);
    assert_eq!(asked, Err(ErrorCode::Unavailable));
}

#[tokio::test]
async fn the_model_names_a_task_from_json_on_stdin_and_a_changed_helper_is_written_again() {
    let dir = tempfile::tempdir().expect("dir");
    let here = service(dir.path(), SCRIPT);
    std::fs::create_dir_all(dir.path().join("ondevice")).expect("dir");
    std::fs::write(dir.path().join("ondevice/ovra-ondevice"), "changed").expect("write");
    let ask = |kinds: &[&str]| NameAsk {
        instructions: "Name it".into(),
        prompt: "<request>\nlogin breaks\n</request>".into(),
        kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
    };
    let named = here.name_task(ask(&["bug", "other"])).await.expect("named");
    assert_eq!(
        named,
        NamedTask {
            name: "Fix login".into(),
            kind: "bug".into()
        }
    );
    let refused = here.name_task(ask(&[])).await.expect_err("refused");
    assert_eq!(refused.message, "no kinds");
}

#[tokio::test]
async fn listening_passes_on_the_words_until_stopped() {
    let dir = tempfile::tempdir().expect("dir");
    let here = service(dir.path(), SCRIPT);
    let core = Core::builder("test").build();
    let mut rx = core.subscribe();
    here.listen(core.sink()).await.expect("listens");
    here.stop();
    let mut heard = Vec::new();
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::OnDevice(OnDeviceEvent::Heard { text })) => heard.push(text),
            Some(Event::OnDevice(OnDeviceEvent::Stopped { problem })) => {
                assert_eq!(problem, None);
                break;
            }
            Some(_) => {}
            None => panic!("closed"),
        }
    }
    assert_eq!(heard, ["fix", "fix it", "fix it now"]);
}

#[tokio::test]
async fn a_helper_that_cannot_listen_says_why() {
    let dir = tempfile::tempdir().expect("dir");
    let script = SCRIPT.replace(
        "  echo '{\"listening\":true}'",
        "  echo '{\"error\":\"Ovra may not use the microphone\"}'; exit 0",
    );
    let here = service(dir.path(), &script);
    let core = Core::builder("test").build();
    let e = here.listen(core.sink()).await.expect_err("refused");
    assert_eq!(e.message, "Ovra may not use the microphone");
}
