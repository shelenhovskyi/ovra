use ovra_core::fakes::FakeSandbox;
#[cfg(target_os = "linux")]
use ovra_core::fakes::wait;
use ovra_core::services::{NetStarted, SandboxStatus};

use super::*;

fn no_sandbox() -> FakeSandbox {
    FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "off".into(),
        },
        ..FakeSandbox::available()
    }
}

/// A data folder with an extension `acme.beat` whose interpreter `beat`
/// is installed in `<dir>/tools/bin`, and a home folder of its own.
struct Here {
    dir: tempfile::TempDir,
}

impl Here {
    fn new() -> Self {
        let here = Self {
            dir: tempfile::tempdir().expect("tmp"),
        };
        std::fs::create_dir_all(here.path("home")).expect("home");
        std::fs::create_dir_all(here.path("data/extensions/acme.beat/bin")).expect("ext");
        here.program("tools/bin/beat", "#!/bin/sh\nexit 0\n");
        here
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn program(&self, rel: &str, text: &str) -> PathBuf {
        let path = self.path(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, text).expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        path
    }

    fn path_var(&self) -> OsString {
        std::env::join_paths([self.path("tools/bin"), PathBuf::from("relative")]).expect("join")
    }

    fn job(&self) -> BackgroundJob {
        BackgroundJob {
            ext: "acme.beat".into(),
            folder: self.path("data/extensions/acme.beat"),
            data_dir: self.path("data/ext-data/acme.beat"),
            interpreter: "beat".into(),
            entry: "bin/beat.js".into(),
            input: b"[]".to_vec(),
            proxy: None,
            avoid: vec![self.path("data"), self.path("work/app")],
            unsandboxed: false,
        }
    }

    fn line(&self, sandbox: &FakeSandbox, job: &BackgroundJob) -> Result<CommandLine> {
        let outer = [
            "PATH",
            "HOME",
            "LANG",
            "GH_TOKEN",
            "ANTHROPIC_API_KEY",
            "HTTPS_PROXY",
        ]
        .map(OsString::from);
        let path = self.path_var();
        line(sandbox, job, Some(&path), &self.path("home"), outer)
    }
}

fn names(env: &[(OsString, Option<OsString>)]) -> Vec<(String, bool)> {
    env.iter()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.is_some()))
        .collect()
}

#[test]
fn in_the_sandbox_it_reads_its_interpreters_folder_and_reaches_only_its_proxy() {
    let here = Here::new();
    let sandbox = FakeSandbox::available();
    let mut job = here.job();
    job.proxy = Some(NetStarted {
        address: "/net/p.sock".into(),
        ca_bundle: None,
    });
    let line = here.line(&sandbox, &job).expect("line");
    let profiles = sandbox.exts.lock().expect("lock").clone();
    let tools = std::fs::canonicalize(here.path("tools")).expect("real");
    assert_eq!(
        profiles,
        [ExtProfile {
            folder: job.folder.clone(),
            read: vec![tools],
            data_dir: job.data_dir.clone(),
            hide: job.avoid.clone(),
            network: ProfileNetwork::Proxy {
                address: "/net/p.sock".into(),
                ca_bundle: None,
                variables: Vec::new(),
            },
        }]
    );
    assert!(job.data_dir.join("tmp").is_dir());
    assert_eq!(
        line.args,
        [job.folder.join("bin").join("beat.js").into_os_string()]
    );
    assert_eq!(line.cwd, job.data_dir);
    // The sandbox clears the rest; the line sets only its own folders.
    let set: Vec<String> = names(&line.env).into_iter().map(|(k, _)| k).collect();
    assert!(
        set.starts_with(&["HOME".into(), "TMPDIR".into()]),
        "{set:?}"
    );
}

#[test]
fn without_a_sandbox_it_runs_only_by_choice_and_with_a_cleared_environment() {
    let here = Here::new();
    let mut job = here.job();
    let refused = here.line(&no_sandbox(), &job).expect_err("refused");
    assert_eq!(refused.code, ErrorCode::Unavailable);
    assert!(refused.message.contains("Run without the sandbox"));
    job.unsandboxed = true;
    let line = here.line(&no_sandbox(), &job).expect("line");
    let mut env = names(&line.env);
    env.truncate(6);
    assert_eq!(
        env,
        [
            ("PATH".into(), false),
            ("HOME".into(), false),
            ("GH_TOKEN".into(), false),
            ("ANTHROPIC_API_KEY".into(), false),
            ("HTTPS_PROXY".into(), false),
            ("PATH".into(), true),
        ]
    );
    let path = line.env.iter().rev().find(|(k, _)| k == "PATH");
    let path = path.and_then(|(_, v)| v.clone());
    assert_eq!(path, Some(here.path("tools/bin").into_os_string()));
    let home = line.env.iter().rev().find(|(k, _)| k == "HOME");
    assert_eq!(
        home.and_then(|(_, v)| v.clone()),
        Some(job.data_dir.into_os_string())
    );
}

#[test]
fn an_interpreter_must_be_a_bare_name_installed_outside_what_it_must_not_read() {
    let here = Here::new();
    let sandbox = FakeSandbox::available();
    let mut job = here.job();
    for (interpreter, code) in [
        ("/bin/sh", ErrorCode::BadRequest),
        ("tools/bin/beat", ErrorCode::BadRequest),
        ("missing", ErrorCode::NotFound),
    ] {
        job.interpreter = interpreter.into();
        let err = here.line(&sandbox, &job).expect_err(interpreter);
        assert_eq!(err.code, code, "{interpreter}: {}", err.message);
    }
    job.interpreter = "beat".into();
    job.entry = "../escape.js".into();
    assert!(here.line(&sandbox, &job).is_err());
    // Installed in a project, in the home folder's keys, or in the home
    // folder itself.
    for (at, why) in [
        ("work/app/bin/beat", "a project's"),
        ("home/.ssh/bin/beat", "keys"),
        ("home/beat", "holds the home folder"),
    ] {
        let program = here.program(at, "");
        let home = here.path("home");
        let err = install_folder(&program, &home, &here.job().avoid).expect_err(at);
        assert!(err.message.contains(why), "{at}: {}", err.message);
    }
    assert!(sandbox.exts.lock().expect("lock").is_empty());
}

/// A project named through a link is still the project the real program is in.
#[cfg(unix)]
#[test]
fn a_project_named_through_a_link_still_refuses_its_interpreter() {
    let here = Here::new();
    let program = here.program("work/app/bin/beat", "");
    let link = here.path("linked-app");
    std::os::unix::fs::symlink(here.path("work/app"), &link).expect("link");
    let err = install_folder(&program, &here.path("home"), &[link]).expect_err("linked");
    assert!(err.message.contains("a project's"), "{}", err.message);
}

#[cfg(unix)]
#[tokio::test]
async fn a_run_reads_its_events_on_stdin_and_fails_on_a_bad_exit() {
    let here = Here::new();
    let out = here.path("out");
    let script = here.program(
        "run.sh",
        &format!("#!/bin/sh\ncat > {}\nexit \"$1\"\n", out.display()),
    );
    let line = |code: &str| CommandLine {
        program: script.clone(),
        args: vec![code.into()],
        env: Vec::new(),
        cwd: here.dir.path().to_path_buf(),
    };
    let timeout = Duration::from_secs(10);
    run(
        &line("0"),
        b"[{\"event\":\"task.ended\"}]".to_vec(),
        timeout,
    )
    .await
    .expect("ran");
    assert_eq!(
        std::fs::read_to_string(&out).expect("out"),
        "[{\"event\":\"task.ended\"}]"
    );
    let err = run(&line("3"), Vec::new(), timeout)
        .await
        .expect_err("exit");
    assert_eq!(err.message, "it exited with code 3");
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_run_is_cut_off_at_its_timeout() {
    let here = Here::new();
    let script = here.program("slow.sh", "#!/bin/sh\nexec sleep 30\n");
    let line = CommandLine {
        program: script,
        args: Vec::new(),
        env: Vec::new(),
        cwd: here.dir.path().to_path_buf(),
    };
    let err = run(&line, Vec::new(), Duration::from_secs(10))
        .await
        .expect_err("cut off");
    assert_eq!(err.message, "it was cut off after 10 s");
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_dropped_run_ends_what_its_command_started() {
    let here = Here::new();
    let gpid = here.path("gpid");
    let script = here.program(
        "spawn.sh",
        &format!(
            "#!/bin/sh\nsleep 30 &\necho $! > {g}.part\nmv {g}.part {g}\nexec sleep 30\n",
            g = gpid.display()
        ),
    );
    let line = CommandLine {
        program: script,
        args: Vec::new(),
        env: Vec::new(),
        cwd: here.dir.path().to_path_buf(),
    };
    let task = tokio::spawn(async move { run(&line, Vec::new(), Duration::from_secs(10)).await });
    wait::until("the server's group id written", || gpid.exists()).await;
    task.abort();
    let _ = task.await;
    let pid = std::fs::read_to_string(&gpid).expect("gpid");
    let stat = format!("/proc/{}/stat", pid.trim());
    // Killed: gone, or a zombie about to be reaped.
    wait::until("the killed server gone", || {
        let Ok(stat) = std::fs::read_to_string(&stat) else {
            return true;
        };
        let state = stat.rsplit(')').next().unwrap_or_default().trim_start();
        state.starts_with(['Z', 'X'])
    })
    .await;
}
