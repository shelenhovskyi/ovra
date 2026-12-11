use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use crate::stdio::{Hello, QUIT, REPLACED};
use ovra_core::Core;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use super::peer::{Peer, allowed, cmdline, procargs};
use super::{
    CORE_FLAG, Expect, IDLE_EXIT, Private, bind, cut_log, line_max, may_end, open_log, serve_core,
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| panic!("{e:?}"))
}

fn hello() -> Hello {
    Hello {
        version: "1.2.3".into(),
        protocol: 1,
        os: "linux".into(),
        no_sandbox: None,
        started_ms: Some(5),
        build: None,
    }
}

#[test]
fn a_private_folder_is_made_0700_and_a_symlink_is_refused() {
    let dir = ok(tempfile::tempdir());
    let data = dir.path().join("data");
    ok(std::fs::create_dir(&data));
    ok(std::fs::set_permissions(
        &data,
        std::fs::Permissions::from_mode(0o755),
    ));
    let private = ok(Private::open(&data));
    let mode = ok(std::fs::metadata(&data)).permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
    let run = ok(private.child_run());
    drop(run);
    assert_eq!(
        ok(std::fs::metadata(data.join("run"))).permissions().mode() & 0o777,
        0o700
    );

    let elsewhere = dir.path().join("elsewhere");
    ok(std::fs::create_dir(&elsewhere));
    let link = dir.path().join("link");
    ok(std::os::unix::fs::symlink(&elsewhere, &link));
    assert!(Private::open(&link).is_err());
    // A planted `run` symlink is refused too.
    let other = dir.path().join("other");
    ok(std::fs::create_dir(&other));
    ok(std::os::unix::fs::symlink(&elsewhere, other.join("run")));
    assert!(ok(Private::open(&other)).child_run().is_err());
}

#[tokio::test]
async fn a_leftover_socket_is_replaced_and_anything_else_refused() {
    let dir = ok(tempfile::tempdir());
    let run = ok(ok(Private::open(dir.path())).child_run());
    let first = ok(bind(&run));
    drop(first);
    // Left behind with nobody listening.
    assert!(dir.path().join("run/core.sock").exists());
    let again = ok(bind(&run));
    let mode = ok(std::fs::symlink_metadata(dir.path().join("run/core.sock")))
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    drop(again);
    ok(std::fs::remove_file(dir.path().join("run/core.sock")));
    ok(std::fs::write(
        dir.path().join("run/core.sock"),
        "not a socket",
    ));
    assert!(bind(&run).is_err());
}

#[test]
fn a_core_alone_ends_only_after_the_quiet_while_with_nothing_running() {
    let now = tokio::time::Instant::now();
    let long_ago = now.checked_sub(IDLE_EXIT).unwrap_or(now);
    assert!(may_end(Some(long_ago), now, false));
    assert!(!may_end(Some(long_ago), now, true));
    assert!(!may_end(Some(now), now, false));
    assert!(!may_end(None, now, false));
}

#[test]
fn the_log_keeps_its_last_megabyte() {
    let dir = ok(tempfile::tempdir());
    let path = dir.path().join("core.log");
    let mut text = vec![b'a'; 1024 * 1024];
    text.extend_from_slice(b"the end");
    ok(std::fs::write(&path, &text));
    let file = ok(std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path));
    ok(cut_log(&file));
    let kept = ok(std::fs::read(&path));
    assert_eq!(kept.len(), 1024 * 1024);
    assert!(kept.ends_with(b"the end"));
}

struct Client {
    write: tokio::net::unix::OwnedWriteHalf,
    lines: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
}

impl Client {
    async fn connect(path: &std::path::Path) -> Self {
        let (read, write) = ok(UnixStream::connect(path).await).into_split();
        Self {
            write,
            lines: BufReader::new(read).lines(),
        }
    }

    async fn line(&mut self) -> String {
        let next = tokio::time::timeout(Duration::from_secs(2), self.lines.next_line()).await;
        ok(ok(next)).unwrap_or_default()
    }

    async fn send(&mut self, line: &str) {
        ok(self.write.write_all(format!("{line}\n").as_bytes()).await);
    }

    /// Reads up to the first line that is not an event.
    async fn answer(&mut self) -> String {
        loop {
            let line = self.line().await;
            if !line.starts_with(r#"{"event""#) {
                return line;
            }
        }
    }
}

#[tokio::test]
async fn a_new_client_takes_over_only_with_its_first_line_and_quit_ends_the_core() {
    let dir = ok(tempfile::tempdir());
    let run = ok(ok(Private::open(dir.path())).child_run());
    let listener = ok(bind(&run));
    let socket = dir.path().join("run/core.sock");
    let core = Core::builder("test").build();
    let served = tokio::spawn(serve_core(core, listener, hello(), Expect::SameUser, None));

    let mut first = Client::connect(&socket).await;
    assert!(first.line().await.contains(r#""started_ms":5"#));
    assert!(first.line().await.contains("info.ready"));
    first.send(r#"{"ping":{}}"#).await;

    // One that refuses the hello and leaves disturbs nobody.
    let mut passing = Client::connect(&socket).await;
    assert!(passing.line().await.starts_with(r#"{"hello""#));
    drop(passing);
    first.send(r#"{"id":1,"method":"projects.list"}"#).await;
    assert!(first.answer().await.starts_with(r#"{"id":1,"#));

    let mut second = Client::connect(&socket).await;
    assert!(second.line().await.starts_with(r#"{"hello""#));
    assert!(second.line().await.contains("info.ready"));
    // It missed what happened before: it reloads.
    assert!(second.line().await.contains("info.resync"));
    second.send(r#"{"ping":{}}"#).await;
    assert_eq!(first.answer().await, REPLACED);

    second.send(QUIT).await;
    assert!(ok(tokio::time::timeout(Duration::from_secs(2), served).await).is_ok());
}

fn peer(uid: u32, exe: &str, args: &[&str]) -> Peer {
    Peer {
        uid,
        exe: Some(exe.into()),
        // The program's name first, as the system gives it.
        args: std::iter::once(&"ovra")
            .chain(args)
            .map(Into::into)
            .collect(),
    }
}

#[test]
fn only_a_peer_of_the_cores_own_user_is_served() {
    let own = std::path::Path::new("/opt/ovra");
    for expect in [Expect::SameUser, Expect::Shell, Expect::Core] {
        let args: &[&str] = if expect == Expect::Core {
            &[CORE_FLAG]
        } else {
            &[]
        };
        assert!(allowed(&peer(1000, "/opt/ovra", args), 1000, own, expect).is_ok());
        assert!(allowed(&peer(1001, "/opt/ovra", args), 1000, own, expect).is_err());
        assert!(allowed(&peer(0, "/opt/ovra", args), 1000, own, expect).is_err());
        assert!(allowed(&peer(1000, "/opt/ovra", args), 0, own, expect).is_err());
    }
}

#[test]
fn the_windows_core_serves_only_ovras_own_window() {
    let own = std::path::Path::new("/opt/ovra");
    let shell =
        |exe: &str, args: &[&str]| allowed(&peer(1000, exe, args), 1000, own, Expect::Shell);
    assert!(shell("/opt/ovra", &[]).is_ok());
    // A deep link on Linux reaches the first launch as an argument.
    assert!(shell("/opt/ovra", &["ovra://task/1"]).is_ok());
    // Started at login (Open at login).
    assert!(shell("/opt/ovra", &["--at-login"]).is_ok());
    // Replaced by an update while it runs: still the installed program.
    // Only Linux marks such a program so; elsewhere the name is a stranger.
    assert_eq!(
        shell("/opt/ovra (deleted)", &[]).is_ok(),
        cfg!(target_os = "linux")
    );
    assert!(shell("/usr/bin/nc", &[]).is_err());
    assert!(shell("/opt/ovra-other", &[]).is_err());
    // Helper modes relay sockets; none of them passes as the window.
    for helper in [
        "--ovra-mcp-bridge",
        "--ovra-sandbox-bridge",
        "--ovra-sandbox-helper",
        CORE_FLAG,
        "-x",
    ] {
        assert!(shell("/opt/ovra", &[helper, "/tmp/s"]).is_err(), "{helper}");
    }
    // An empty program name must not hide a helper's flag.
    assert!(shell("/opt/ovra", &["", "--ovra-mcp-bridge", "/tmp/s"]).is_err());
    assert!(shell("/opt/ovra", &["/tmp/s", "--ovra-sandbox-bridge"]).is_err());
    let unknown = Peer {
        uid: 1000,
        exe: None,
        args: Vec::new(),
    };
    assert!(allowed(&unknown, 1000, own, Expect::Shell).is_err());
}

#[test]
fn the_window_attaches_only_to_ovras_own_core() {
    let own = std::path::Path::new("/opt/ovra");
    let core = |exe: &str, args: &[&str]| allowed(&peer(1000, exe, args), 1000, own, Expect::Core);
    assert!(core("/opt/ovra", &[CORE_FLAG, "/data"]).is_ok());
    assert_eq!(
        core("/opt/ovra (deleted)", &[CORE_FLAG]).is_ok(),
        cfg!(target_os = "linux")
    );
    assert!(core("/opt/ovra", &[]).is_err());
    assert!(core("/opt/ovra", &["--at-login"]).is_err());
    assert!(core("/opt/ovra", &["--ovra-mcp-bridge", CORE_FLAG]).is_err());
    assert!(core("/tmp/impostor", &[CORE_FLAG]).is_err());
    assert!(core("/opt/ovra", &[CORE_FLAG, "--ovra-mcp-bridge", "/s"]).is_err());
    // A mode is chosen by the first argument: this one runs as a window.
    assert!(core("/opt/ovra", &["/x", CORE_FLAG]).is_err());
    assert!(core("/opt/ovra", &[CORE_FLAG, "--at-login"]).is_err());
}

#[test]
fn macos_process_arguments_are_read_past_the_exec_path() {
    let mut raw = 3i32.to_ne_bytes().to_vec();
    raw.extend_from_slice(b"/Applications/Ovra.app/Contents/MacOS/ovra\0\0\0\0");
    raw.extend_from_slice(b"ovra\0--ovra-core\0/data\0HOME=/Users/me\0");
    assert_eq!(
        procargs(&raw),
        Some(vec!["ovra".into(), "--ovra-core".into(), "/data".into()])
    );
    let mut alone = 1i32.to_ne_bytes().to_vec();
    alone.extend_from_slice(b"/x/ovra\0ovra\0PATH=/bin\0");
    assert_eq!(procargs(&alone), Some(vec!["ovra".into()]));
    assert_eq!(procargs(&[1, 0]), None);
    // An empty argv[0] reads as padding; the helper's flag stays in the
    // list, which the checks read whole.
    let mut empty = 3i32.to_ne_bytes().to_vec();
    empty.extend_from_slice(b"/x/ovra\0\0\0\0--ovra-mcp-bridge\0/tmp/s\0PATH=/bin\0");
    let read = procargs(&empty).unwrap_or_default();
    assert!(read.iter().any(|a| a == "--ovra-mcp-bridge"), "{read:?}");
    let as_window = Peer {
        uid: 1,
        exe: Some("/x/ovra".into()),
        args: read,
    };
    assert!(
        allowed(
            &as_window,
            1,
            std::path::Path::new("/x/ovra"),
            Expect::Shell
        )
        .is_err()
    );
    let mut short = 4i32.to_ne_bytes().to_vec();
    short.extend_from_slice(b"/x/ovra\0ovra\0");
    assert_eq!(procargs(&short), None);
}

#[test]
fn linux_command_lines_keep_an_empty_program_name() {
    let args = |raw: &[u8]| cmdline(raw);
    let list = |items: &[&str]| {
        items
            .iter()
            .map(std::ffi::OsString::from)
            .collect::<Vec<_>>()
    };
    assert_eq!(args(b"/opt/ovra\0"), list(&["/opt/ovra"]));
    assert_eq!(
        args(b"/opt/ovra\0ovra://x\0"),
        list(&["/opt/ovra", "ovra://x"])
    );
    // An empty argv[0] does not shift a helper's flag out of sight.
    assert_eq!(
        args(b"\0--ovra-mcp-bridge\0/tmp/s\0"),
        list(&["", "--ovra-mcp-bridge", "/tmp/s"])
    );
    assert_eq!(args(b"ovra\0\0--x\0"), list(&["ovra", "", "--x"]));
    assert!(args(b"").is_empty());
}

#[tokio::test]
async fn a_peer_that_is_not_who_the_core_expects_is_closed_unread() {
    let dir = ok(tempfile::tempdir());
    let run = ok(ok(Private::open(dir.path())).child_run());
    let listener = ok(bind(&run));
    let socket = dir.path().join("run/core.sock");
    let served = tokio::spawn(serve_core(
        Core::builder("test").build(),
        listener,
        hello(),
        Expect::Core,
        None,
    ));
    // This test binary is not run as Ovra's core: closed before any hello.
    let stream = ok(UnixStream::connect(&socket).await);
    let mut lines = BufReader::new(stream).lines();
    assert_eq!(ok(lines.next_line().await), None);
    served.abort();
}

#[test]
fn the_log_is_this_users_own_file_and_nothing_planted() {
    let dir = ok(tempfile::tempdir());
    let data = ok(Private::open(dir.path()));
    let path = dir.path().join("core.log");
    ok(std::fs::write(&path, "old"));
    ok(std::fs::set_permissions(
        &path,
        std::fs::Permissions::from_mode(0o644),
    ));
    drop(ok(open_log(&data)));
    assert_eq!(
        ok(std::fs::metadata(&path)).permissions().mode() & 0o777,
        0o600
    );

    ok(std::fs::remove_file(&path));
    let elsewhere = dir.path().join("elsewhere");
    ok(std::fs::write(&elsewhere, "mine"));
    ok(std::os::unix::fs::symlink(&elsewhere, &path));
    assert!(open_log(&data).is_err());

    ok(std::fs::remove_file(&path));
    // rustix has no mknodat on macOS; mkfifo(1) is on every Unix.
    let made = ok(std::process::Command::new("mkfifo").arg(&path).status());
    assert!(made.success());
    assert!(open_log(&data).is_err());
}

#[tokio::test(start_paused = true)]
async fn a_core_nobody_attaches_to_ends_after_the_quiet_while() {
    let dir = ok(tempfile::tempdir());
    let run = ok(ok(Private::open(dir.path())).child_run());
    let listener = ok(bind(&run));
    let served = tokio::spawn(serve_core(
        Core::builder("test").build(),
        listener,
        hello(),
        Expect::SameUser,
        None,
    ));
    tokio::time::sleep(IDLE_EXIT - Duration::from_secs(60)).await;
    assert!(!served.is_finished());
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert!(served.await.is_ok());
}

#[test]
fn only_ovras_own_window_may_send_longer_lines() {
    assert_eq!(line_max(Expect::Shell), Some(crate::stdio::LOCAL_LINE_MAX));
    assert_eq!(line_max(Expect::SameUser), None);
    assert_eq!(line_max(Expect::Core), None);
}
