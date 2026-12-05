//! Formatter and linter runs on the real process path, against the fake
//! tool binary (`fake-tool`).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ovra_core::fakes::FakeSandbox;
use ovra_core::protocol::ErrorCode;
use ovra_core::protocol::projects::ProjectId;
use ovra_core::services::{LanguageServers, MAX_TOOL_OUTPUT, ToolRun};
use ovra_lsp::Servers;

const FAKE: &str = env!("CARGO_BIN_EXE_fake-tool");

/// The service, finding the fake as a bare name on `PATH`.
fn servers(dir: &Path) -> Servers {
    let bin = Path::new(FAKE).parent().expect("bin folder");
    ovra_core::child_path::set_login(bin.as_os_str().to_owned());
    let sandbox = Arc::new(FakeSandbox::available());
    Servers::with_known(sandbox, dir.join("lsp"), vec![])
}

fn run(root: &Path, mode: &str, input: String, timeout: Duration) -> ToolRun {
    ToolRun {
        project: ProjectId("p1".into()),
        root: root.into(),
        cache: "acme.fmt.formatter0".into(),
        program: "fake-tool".into(),
        args: vec![mode.into()],
        input,
        timeout,
    }
}

/// Waits until the fake that wrote its id to `pid` in `root` is gone:
/// reaped, or a zombie about to be.
#[cfg(target_os = "linux")]
async fn gone(root: &Path) {
    let Ok(pid) = std::fs::read_to_string(root.join("pid")) else {
        // Killed before it wrote it.
        return;
    };
    let stat = format!("/proc/{pid}/stat");
    loop {
        let Ok(stat) = std::fs::read_to_string(&stat) else {
            return;
        };
        let state = stat.rsplit(')').next().unwrap_or_default().trim_start();
        if state.starts_with(['Z', 'X']) {
            return;
        }
        tokio::task::yield_now().await;
    }
}

#[cfg(not(target_os = "linux"))]
async fn gone(_: &Path) {}

#[tokio::test]
async fn the_text_goes_in_on_stdin_and_only_stdout_comes_back() {
    let dir = tempfile::tempdir().expect("tmp");
    let servers = servers(dir.path());
    // More than a pipe holds, so it is fed while the tool reads.
    let input = "fn main() {}\n".repeat(20_000);
    let out = servers
        .run_tool(run(
            dir.path(),
            "echo",
            input.clone(),
            Duration::from_secs(2),
        ))
        .await
        .expect("ran");
    assert!(out.success && !out.cut);
    assert!(out.stdout == input.as_bytes(), "stdout is the input alone");
}

#[tokio::test]
async fn output_past_the_cap_is_cut_and_the_tool_killed() {
    let dir = tempfile::tempdir().expect("tmp");
    let servers = servers(dir.path());
    let out = servers
        .run_tool(run(dir.path(), "flood", "x".into(), Duration::from_secs(2)))
        .await
        .expect("ran");
    assert!(out.cut && !out.success);
    assert_eq!(out.stdout.len(), MAX_TOOL_OUTPUT);
    gone(dir.path()).await;
}

#[tokio::test]
async fn a_tool_that_hangs_is_killed_at_the_timeout() {
    let dir = tempfile::tempdir().expect("tmp");
    let servers = servers(dir.path());
    let error = servers
        .run_tool(run(
            dir.path(),
            "hang",
            "x".into(),
            Duration::from_millis(100),
        ))
        .await
        .expect_err("cut off");
    assert_eq!(error.code, ErrorCode::Unavailable);
    gone(dir.path()).await;
}
