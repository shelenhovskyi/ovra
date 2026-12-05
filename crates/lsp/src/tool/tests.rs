use std::path::PathBuf;
use std::sync::Arc;

use ovra_core::fakes::FakeSandbox;
use ovra_core::protocol::projects::ProjectId;

use super::*;

fn run(program: &str) -> ToolRun {
    ToolRun {
        project: ProjectId("p1".into()),
        root: ovra_core::test_path!("/work/a").into(),
        cache: "acme.fmt.formatter0".into(),
        program: program.into(),
        args: vec!["--stdin-filepath".into(), "/work/a/x.ts".into()],
        input: "x".into(),
        timeout: Duration::from_secs(5),
    }
}

/// A folder on `PATH` holding an executable `fmt` that is never run.
fn installed(dir: &Path) -> OsString {
    let program = dir.join("fmt");
    std::fs::write(&program, "").expect("write");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&program, mode).expect("chmod");
    }
    std::env::join_paths([dir]).expect("join")
}

#[test]
fn nothing_runs_without_a_sandbox() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = installed(dir.path());
    let sandbox = FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "off".into(),
        },
        ..FakeSandbox::available()
    };
    let caches = dir.path().join("lsp");
    let error = line(&sandbox, &caches, &run("fmt"), Some(&path)).expect_err("refused");
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert!(sandbox.servers.lock().expect("lock").is_empty());
    assert!(!caches.exists());
}

#[test]
fn a_tool_runs_in_the_server_profile_with_its_own_cache() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = installed(dir.path());
    let sandbox = Arc::new(FakeSandbox::available());
    let caches = dir.path().join("lsp");
    let line = line(sandbox.as_ref(), &caches, &run("fmt"), Some(&path)).expect("line");
    let cache: PathBuf = caches.join("p1").join("acme.fmt.formatter0");
    let profiles = sandbox.servers.lock().expect("lock").clone();
    assert_eq!(
        profiles,
        [ServerProfile {
            project: run("fmt").root,
            cache_dir: cache.clone(),
            read: vec![],
            hide: Vec::new(),
            network: ProfileNetwork::Blocked,
        }]
    );
    assert_eq!(line.program, dir.path().join("fmt"));
    assert_eq!(line.args, ["--stdin-filepath", "/work/a/x.ts"]);
    assert_eq!(line.cwd, run("fmt").root);
    assert!(cache.join("tmp").is_dir());

    for (program, code) in [
        ("other", ErrorCode::NotFound),
        ("/bin/fmt", ErrorCode::BadRequest),
        ("sub/fmt", ErrorCode::BadRequest),
    ] {
        let error = super::line(sandbox.as_ref(), &caches, &run(program), Some(&path))
            .expect_err("refused");
        assert_eq!(error.code, code, "{program}");
    }
    let mut bad = run("fmt");
    bad.cache = "../x".into();
    let error = super::line(sandbox.as_ref(), &caches, &bad, Some(&path)).expect_err("refused");
    assert_eq!(error.code, ErrorCode::BadRequest);
}

#[tokio::test]
async fn output_past_the_cap_is_cut() {
    let (out, cut) = capped(&b"abcdef"[..], 4).await.expect("read");
    assert_eq!((out.as_slice(), cut), (&b"abcd"[..], true));
    let (out, cut) = capped(&b"abcd"[..], 4).await.expect("read");
    assert_eq!((out.as_slice(), cut), (&b"abcd"[..], false));
}

#[test]
fn a_tool_never_reads_the_projects_secrets() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = installed(dir.path());
    let project = dir.path().join("project");
    std::fs::create_dir_all(project.join("src")).expect("mkdir");
    std::fs::write(project.join(".env"), "TOKEN=1").expect("write");
    std::fs::write(project.join("src/a.ts"), "").expect("write");
    let sandbox = Arc::new(FakeSandbox::available());
    let mut tool = run("fmt");
    tool.root = project.clone();
    line(
        sandbox.as_ref(),
        &dir.path().join("lsp"),
        &tool,
        Some(&path),
    )
    .expect("line");
    let profiles = sandbox.servers.lock().expect("lock").clone();
    assert_eq!(profiles[0].hide, [project.join(".env")]);
}
