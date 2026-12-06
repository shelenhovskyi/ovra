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
        unsandboxed: false,
    }
}

fn no_sandbox() -> FakeSandbox {
    FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "off".into(),
        },
        ..FakeSandbox::available()
    }
}

/// Ovra's environment as `line` sees it in these tests.
fn outer() -> Vec<OsString> {
    ["PATH", "HOME", "GITHUB_TOKEN", "SSH_AUTH_SOCK"]
        .map(OsString::from)
        .to_vec()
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
fn without_a_sandbox_only_a_run_the_core_allowed_runs() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = installed(dir.path());
    let sandbox = no_sandbox();
    let caches = dir.path().join("lsp");
    let error = line(&sandbox, &caches, &run("fmt"), Some(&path), outer()).expect_err("refused");
    assert_eq!(error.code, ErrorCode::Unavailable);
    assert_eq!(
        error.message,
        "fmt runs only with the sandbox or with Run without the sandbox on"
    );
    assert!(!caches.exists());

    let mut allowed = run("fmt");
    allowed.unsandboxed = true;
    let line = line(&sandbox, &caches, &allowed, Some(&path), outer()).expect("line");
    assert!(sandbox.servers.lock().expect("lock").is_empty());
    assert_eq!(line.program, dir.path().join("fmt"));
    assert_eq!(line.args, ["--stdin-filepath", "/work/a/x.ts"]);
    assert_eq!(line.cwd, allowed.root);
    let cache: PathBuf = caches.join("p1").join("acme.fmt.formatter0");
    let env: Vec<(String, Option<PathBuf>)> = line
        .env
        .iter()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.as_ref().map(PathBuf::from),
            )
        })
        .collect();
    // Ovra's tokens and sockets are removed, its caches point at its own.
    assert_eq!(
        env,
        [
            ("GITHUB_TOKEN".into(), None),
            ("SSH_AUTH_SOCK".into(), None),
            ("XDG_CACHE_HOME".into(), Some(cache.join("cache"))),
            ("TMPDIR".into(), Some(cache.join("tmp"))),
        ]
    );
    // The same rules as in the sandbox.
    for (program, code) in [
        ("other", ErrorCode::NotFound),
        ("/bin/fmt", ErrorCode::BadRequest),
        ("sub/fmt", ErrorCode::BadRequest),
    ] {
        let mut bad = run(program);
        bad.unsandboxed = true;
        let error = super::line(&sandbox, &caches, &bad, Some(&path), outer()).expect_err(program);
        assert_eq!(error.code, code, "{program}");
    }
}

#[test]
fn a_sandbox_is_used_even_where_running_without_one_is_allowed() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = installed(dir.path());
    let sandbox = FakeSandbox::available();
    let mut allowed = run("fmt");
    allowed.unsandboxed = true;
    let caches = dir.path().join("lsp");
    let line = line(&sandbox, &caches, &allowed, Some(&path), outer()).expect("line");
    assert_eq!(sandbox.servers.lock().expect("lock").len(), 1);
    assert!(line.env.iter().all(|(_, v)| v.is_some()), "nothing removed");
}

#[test]
fn a_tool_runs_in_the_server_profile_with_its_own_cache() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = installed(dir.path());
    let sandbox = Arc::new(FakeSandbox::available());
    let caches = dir.path().join("lsp");
    let line = line(sandbox.as_ref(), &caches, &run("fmt"), Some(&path), outer()).expect("line");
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
        let error = super::line(
            sandbox.as_ref(),
            &caches,
            &run(program),
            Some(&path),
            outer(),
        )
        .expect_err("refused");
        assert_eq!(error.code, code, "{program}");
    }
    let mut bad = run("fmt");
    bad.cache = "../x".into();
    let error =
        super::line(sandbox.as_ref(), &caches, &bad, Some(&path), outer()).expect_err("refused");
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
    let caches = dir.path().join("lsp");
    let sandbox = Arc::new(FakeSandbox::available());
    let mut tool = run("fmt");
    tool.root = project.clone();
    // Even a run allowed without a sandbox hides them when there is one.
    tool.unsandboxed = true;
    line(sandbox.as_ref(), &caches, &tool, Some(&path), outer()).expect("line");
    let profiles = sandbox.servers.lock().expect("lock").clone();
    assert_eq!(profiles[0].hide, [project.join(".env")]);

    // Without one nothing can hide them: the allowed run is built without
    // the sandbox, which would refuse a profile with files to hide.
    let off = no_sandbox();
    let line = line(&off, &caches, &tool, Some(&path), outer()).expect("line");
    assert!(off.servers.lock().expect("lock").is_empty());
    assert_eq!(line.program, dir.path().join("fmt"));
    assert_eq!(line.cwd, project);
}
