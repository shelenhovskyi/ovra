//! The helper on a real Windows machine: the plan's ACEs and the
//! write-restricted token around the probe binary, never a real agent.
//! They start real processes under a new token, which takes seconds on a
//! CI runner, so they are ignored unless asked for: the Windows CI job
//! runs them with `cargo test -- --ignored`.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PROBE: &str = env!("CARGO_BIN_EXE_ovra-sandbox-probe");

struct Root(PathBuf);

impl Root {
    fn new(name: &str) -> Self {
        // Under the person's profile, whose ACL grants no one else: a
        // folder in `C:\` may grant every user write.
        let dir =
            std::env::temp_dir().join(format!("ovra-win-sandbox-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(work: &Path, plan: &[&str], probes: &[(&str, PathBuf)]) -> String {
    let out = helper(work, plan, probes);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).replace(&root_text(work), "WORK")
}

fn helper(work: &Path, plan: &[&str], probes: &[(&str, PathBuf)]) -> std::process::Output {
    let mut command = Command::new(PROBE);
    command
        .arg("--ovra-sandbox-helper")
        .args(plan)
        .current_dir(work);
    command.args([
        "--env",
        "SystemRoot",
        "--env",
        "OVRA_PROBE_KEPT",
        "--",
        PROBE,
    ]);
    for (what, path) in probes {
        command.arg(what).arg(path);
    }
    command
        .env("OVRA_PROBE_KEPT", "1")
        .env("OVRA_PROBE_DROPPED", "1");
    command.output().unwrap()
}

fn root_text(work: &Path) -> String {
    work.display().to_string()
}

#[test]
#[ignore = "a real Windows token and ACEs; the Windows CI job runs it"]
/// Writes only: the token's restricting SIDs are checked for write
/// rights, and Windows counts neither DELETE nor a change of the ACL as
/// one. Those are held by the sandbox user's own deny ACEs, which only the
/// whole chain applies (`tests/setup.rs`).
fn the_token_writes_only_what_the_plan_grants() {
    let root = Root::new("writes");
    let work = root.0.join("work");
    fs::create_dir_all(work.join(".git/hooks")).unwrap();
    fs::write(work.join(".git/config"), "").unwrap();
    let outside = root.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    let sid = "S-1-5-21-1000000001-1000000002-1000000003-1000000004";
    let work_text = work.display().to_string();
    let git = work.join(".git").display().to_string();
    let plan = ["--sid", sid, "--m", &work_text, "--deny", &git];
    let out = run(
        &work,
        &plan,
        &[
            ("write", work.join("a.txt")),
            ("write", work.join("src.txt")),
            ("write", work.join(".git").join("hooks").join("pre-commit")),
            ("write", work.join(".git").join("config")),
            ("write", outside.join("x.txt")),
            ("read", outside.join("..").join("work").join("a.txt")),
            ("env", "OVRA_PROBE_KEPT".into()),
            ("env", "OVRA_PROBE_DROPPED".into()),
        ],
    );
    let out = out.replace(&root.0.display().to_string(), "ROOT");
    insta::assert_snapshot!(out, @r"
    write WORK\a.txt: yes
    write WORK\src.txt: yes
    write WORK\.git\hooks\pre-commit: no
    write WORK\.git\config: no
    write ROOT\outside\x.txt: no
    read ROOT\outside\..\work\a.txt: yes
    env OVRA_PROBE_KEPT: yes
    env OVRA_PROBE_DROPPED: no
    ");
    assert!(work.join(".git/config").exists());
}

#[test]
#[ignore = "a real Windows token and ACEs; the Windows CI job runs it"]
fn grants_never_follow_a_junction_out_of_the_project() {
    let root = Root::new("junction");
    let work = root.0.join("work");
    let outside = root.0.join("outside");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&outside).unwrap();
    // What an agent leaves behind for the next session.
    let made = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(work.join("door"))
        .arg(&outside)
        .output()
        .unwrap();
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let sid = "S-1-5-21-1000000021-1000000022-1000000023-1000000024";
    let work_text = work.display().to_string();
    let out = run(
        &work,
        &["--sid", sid, "--m", &work_text],
        &[
            ("write", work.join("a.txt")),
            ("write", outside.join("through.txt")),
            ("write", work.join("door").join("through.txt")),
        ],
    );
    let out = out.replace(&root.0.display().to_string(), "ROOT");
    insta::assert_snapshot!(out, @r"
    write WORK\a.txt: yes
    write ROOT\outside\through.txt: no
    write WORK\door\through.txt: no
    ");
}

#[test]
#[ignore = "a real Windows token and ACEs; the Windows CI job runs it"]
fn a_read_only_session_writes_nothing_an_earlier_session_could() {
    let root = Root::new("read-only");
    let work = root.0.join("work");
    let temp = root.0.join("temp");
    fs::create_dir_all(work.join("src")).unwrap();
    fs::create_dir_all(&temp).unwrap();
    fs::write(work.join("src").join("a.txt"), "kept").unwrap();
    let (work_text, temp_text) = (work.display().to_string(), temp.display().to_string());
    // A writing session first: its grant stays on the folder.
    let project = "S-1-5-21-1000000041-1000000042-1000000043-1000000044";
    let out = run(
        &work,
        &["--sid", project, "--m", &work_text],
        &[("write", work.join("b.txt"))],
    );
    assert_eq!(out.trim(), r"write WORK\b.txt: yes");
    let read_only = "S-1-5-21-1000000051-1000000052-1000000053-1000000054";
    let out = run(
        &work,
        &["--sid", read_only, "--m", &temp_text, "--ro", &work_text],
        &[
            ("write", work.join("src").join("a.txt")),
            ("write", work.join("b.txt")),
            ("write", work.join("c.txt")),
            ("read", work.join("src").join("a.txt")),
            ("write", temp.join("x.txt")),
        ],
    );
    let out = out.replace(&root.0.display().to_string(), "ROOT");
    insta::assert_snapshot!(out, @r"
    write WORK\src\a.txt: no
    write WORK\b.txt: no
    write WORK\c.txt: no
    read WORK\src\a.txt: yes
    write ROOT\temp\x.txt: yes
    ");
    assert_eq!(
        fs::read_to_string(work.join("src").join("a.txt")).unwrap(),
        "kept"
    );
}

#[test]
#[ignore = "a real Windows token and ACEs; the Windows CI job runs it"]
fn a_read_only_session_is_refused_when_an_acl_could_let_it_change_something() {
    let sid = "S-1-5-21-1000000061-1000000062-1000000063-1000000064";
    // An explicit ACE on a file comes before the deny it inherits; one for
    // the session's own SID could be left by a writing session; a parent
    // that lets everyone delete children could remove the folder itself.
    // `icacls` cannot name a SID no account holds: the helper grants it.
    for case in ["file", "own", "parent"] {
        let root = Root::new(&format!("refused-{case}"));
        let work = root.0.join("work");
        fs::create_dir_all(&work).unwrap();
        let shared = work.join("shared.txt");
        fs::write(&shared, "shared").unwrap();
        if case == "own" {
            let shared_text = shared.display().to_string();
            run(&work, &["--sid", sid, "--m", &shared_text], &[]);
        } else {
            let (target, grant) = if case == "parent" {
                (root.0.clone(), "*S-1-1-0:(DC)")
            } else {
                (shared.clone(), "*S-1-1-0:(M)")
            };
            let system = std::env::var_os("SystemRoot").unwrap();
            let granted = Command::new(Path::new(&system).join("System32").join("icacls.exe"))
                .arg(&target)
                .args(["/grant", grant])
                .output()
                .unwrap();
            assert!(granted.status.success(), "{case}");
        }
        let work_text = work.display().to_string();
        let out = helper(
            &work,
            &["--sid", sid, "--ro", &work_text],
            &[("write", shared.clone())],
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{case}: {stderr}");
        assert!(
            stderr.contains("lets everyone change it"),
            "{case}: {stderr}"
        );
        assert!(out.stdout.is_empty(), "{case}");
        assert_eq!(fs::read_to_string(&shared).unwrap(), "shared", "{case}");
    }
}
