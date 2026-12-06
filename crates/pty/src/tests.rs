use std::path::{Path, PathBuf};

use ovra_core::Core;
use ovra_core::protocol::terminals::{TermSize, TerminalId, TerminalsEvent};
use ovra_core::protocol::{ErrorCode, Event};
use ovra_core::services::TerminalService;
use tokio::sync::broadcast::Receiver;

use super::Pty;

const SIZE: TermSize = TermSize { cols: 80, rows: 24 };

fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .unwrap_or_else(|e| panic!("{e}"))
}

/// The next output or exit of `id`; `terminals.command` is left out.
async fn next(rx: &mut Receiver<Event>, id: &TerminalId) -> TerminalsEvent {
    loop {
        match next_any(rx, id).await {
            TerminalsEvent::Command { .. } => {}
            e => return e,
        }
    }
}

/// The next `terminals.*` event for `id`.
async fn next_any(rx: &mut Receiver<Event>, id: &TerminalId) -> TerminalsEvent {
    loop {
        match rx.recv().await {
            Ok(Event::Terminals(e)) => {
                if let TerminalsEvent::Output { id: of, .. }
                | TerminalsEvent::Exited { id: of, .. }
                | TerminalsEvent::Command { id: of, .. } = &e
                    && of == id
                {
                    return e;
                }
            }
            Ok(_) => {}
            Err(e) => panic!("{e}"),
        }
    }
}

/// Collects output until it contains `needle`; returns all of it.
async fn output_until(rx: &mut Receiver<Event>, id: &TerminalId, needle: &str) -> String {
    let mut text = String::new();
    while !text.contains(needle) {
        match next(rx, id).await {
            TerminalsEvent::Output { data, .. } => text += &data,
            exited => panic!("{exited:?} before {needle:?} in {text:?}"),
        }
    }
    text
}

/// Skips output until the terminal's foreground command changes; returns its line.
#[cfg(unix)]
async fn command(rx: &mut Receiver<Event>, id: &TerminalId) -> Option<String> {
    loop {
        match next_any(rx, id).await {
            TerminalsEvent::Command { command, .. } => return command.map(|c| c.line),
            TerminalsEvent::Output { .. } => {}
            exited => panic!("{exited:?} before a command"),
        }
    }
}

/// Skips output until the terminal exits; returns the exit code.
async fn exit_code(rx: &mut Receiver<Event>, id: &TerminalId) -> Option<i32> {
    loop {
        if let TerminalsEvent::Exited { code, .. } = next(rx, id).await {
            return code;
        }
    }
}

#[cfg(unix)]
fn shell() -> Pty {
    Pty::with_program(&["/bin/sh"])
}

#[tokio::test]
async fn runs_a_program_streams_its_output_and_reports_the_exit_code() {
    #[cfg(unix)]
    let pty = Pty::with_program(&["/bin/sh", "-c", "printf 'h%s\\n' i; exit 3"]);
    #[cfg(windows)]
    let pty = Pty::with_program(&["cmd.exe", "/c", "echo hi& exit 3"]);
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let id = pty.open(here(), SIZE, core.sink()).expect("open");
    // ConPTY asks for the cursor position (portable-pty sets
    // PSEUDOCONSOLE_INHERIT_CURSOR) and shows nothing until it gets an
    // answer; xterm.js answers in the app, the test does it here.
    #[cfg(windows)]
    let mut text = {
        let text = output_until(&mut rx, &id, "\x1b[6n").await;
        pty.input(&id, "\x1b[1;1R")
            .expect("answer the cursor query");
        text
    };
    #[cfg(unix)]
    let mut text = String::new();
    // Stages go to stderr, which nextest shows when it kills a hung test.
    if !text.contains("hi") {
        text += &output_until(&mut rx, &id, "hi").await;
    }
    eprintln!("output so far: {text:?}");
    assert_eq!(exit_code(&mut rx, &id).await, Some(3));
    eprintln!("exited");
    let ended = pty.input(&id, "x").expect_err("ended");
    assert_eq!(ended.code, ErrorCode::NotFound);
    // The output stays readable until the terminal is closed.
    let (text, seq) = pty.scrollback(&id).expect("scrollback");
    assert!(text.contains("hi") && seq >= 1, "{text:?} {seq}");
    pty.close(&id).expect("close an ended terminal");
    let gone = pty.scrollback(&id).expect_err("closed");
    assert_eq!(gone.code, ErrorCode::NotFound);
}

#[cfg(unix)]
#[tokio::test]
async fn shell_starts_in_the_project_and_follows_resizes() {
    let pty = shell();
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let id = pty.open(here(), SIZE, core.sink()).expect("open");

    // Markers are split so the echoed command line does not match them.
    pty.input(&id, "echo \"<$(pwd)>\"\r").expect("input");
    output_until(&mut rx, &id, &format!("<{}>", here().display())).await;

    pty.resize(
        &id,
        TermSize {
            cols: 100,
            rows: 30,
        },
    )
    .expect("resize");
    pty.input(&id, "echo \"[$(stty size)]\"\r").expect("input");
    output_until(&mut rx, &id, "[30 100]").await;

    pty.input(&id, "exit 0\r").expect("input");
    assert_eq!(exit_code(&mut rx, &id).await, Some(0));
}

#[cfg(unix)]
#[tokio::test]
async fn keeps_multibyte_text_whole() {
    let pty = shell();
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let id = pty.open(here(), SIZE, core.sink()).expect("open");
    // Octal escapes keep the echoed command line ASCII.
    pty.input(&id, "printf '<\\303\\251\\342\\202\\254>\\n'\r")
        .expect("input");
    let text = output_until(&mut rx, &id, "<é€>").await;
    assert!(!text.contains('\u{fffd}'), "{text:?}");
    pty.close(&id).expect("close");
    exit_code(&mut rx, &id).await;
}

#[cfg(unix)]
#[tokio::test]
async fn close_ends_the_shell_and_forgets_the_terminal() {
    let pty = shell();
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let first = pty.open(here(), SIZE, core.sink()).expect("open");
    let second = pty.open(here(), SIZE, core.sink()).expect("open");
    assert_eq!((first.0.as_str(), second.0.as_str()), ("t1", "t2"));
    assert_eq!(pty.running(), 2);

    pty.close(&first).expect("close");
    assert_eq!(pty.running(), 1);
    // Killed by SIGHUP, so no exit code.
    assert_eq!(exit_code(&mut rx, &first).await, None);
    let gone = pty.close(&first).expect_err("closed");
    assert_eq!(gone.code, ErrorCode::NotFound);

    // The other terminal is untouched.
    pty.input(&second, "echo \"<$((1+1))>\"\r").expect("input");
    output_until(&mut rx, &second, "<2>").await;
    pty.close(&second).expect("close");
    exit_code(&mut rx, &second).await;
}

#[test]
fn refuses_a_missing_folder_and_unknown_ids() {
    let pty = Pty::new();
    let core = Core::new("test");
    let missing = here().join("no-such-folder");
    let err = pty.open(missing, SIZE, core.sink()).expect_err("missing");
    assert_eq!(err.code, ErrorCode::NotFound);
    let unknown = TerminalId("t9".into());
    let codes = [
        pty.input(&unknown, "x").err().map(|e| e.code),
        pty.resize(&unknown, SIZE).err().map(|e| e.code),
        pty.close(&unknown).err().map(|e| e.code),
        pty.scrollback(&unknown).err().map(|e| e.code),
    ];
    assert_eq!(codes, [Some(ErrorCode::NotFound); 4]);
}

#[cfg(unix)]
#[tokio::test]
async fn opens_through_the_core_in_the_project_root() {
    use std::sync::Arc;

    use ovra_core::protocol::{Request, Response};

    let core = Core::builder("test")
        .projects(Arc::new(ovra_core::fakes::MemoryProjects::default()))
        .terminals(Arc::new(shell()))
        .build();
    let mut rx = core.subscribe();
    let root = here();
    let add = serde_json::json!({"method": "projects.add", "params": {"root": root}});
    let open = serde_json::json!({"method": "terminals.open",
        "params": {"project": "p1", "size": {"cols": 80, "rows": 24}}});
    let mut responses = Vec::new();
    for json in [add, open] {
        let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
        responses.push(
            core.handle(request)
                .await
                .unwrap_or_else(|e| panic!("{e:?}")),
        );
    }
    let Some(Response::Terminals(opened)) = responses.pop() else {
        panic!("{responses:?}");
    };
    let id = serde_json::to_value(&opened).unwrap_or_else(|e| panic!("{e}"))["data"]["id"]
        .as_str()
        .map(|s| TerminalId(s.to_owned()))
        .unwrap_or_else(|| panic!("{opened:?}"));

    let input = serde_json::json!({"method": "terminals.input",
        "params": {"id": id, "data": "echo \"<$(pwd)>\"; exit 5\r"}});
    let request: Request = serde_json::from_value(input).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    output_until(&mut rx, &id, &format!("<{}>", root.display())).await;
    assert_eq!(exit_code(&mut rx, &id).await, Some(5));
}

#[cfg(unix)]
#[tokio::test]
async fn a_flood_reaches_a_subscriber_whole() {
    // Far more than one read (16 KiB) and one event (64 KiB), and still
    // quick through a slow terminal driver.
    const LINES: usize = 50_000;
    // A marker after the flood shows that everything before it arrived.
    let pty = shell();
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let id = pty.open(here(), SIZE, core.sink()).expect("open");
    pty.input(&id, "yes | head -n 50000; echo \"<$((1+1))>\"\r")
        .expect("input");
    let (mut text, mut last) = (String::new(), 0);
    while !text.contains("<2>") {
        // `next` fails the test if this subscriber fell behind.
        match next(&mut rx, &id).await {
            TerminalsEvent::Output { data, seq, .. } => {
                assert_eq!(seq, last + 1);
                last = seq;
                text += &data;
            }
            exited => panic!("{exited:?}"),
        }
    }
    // macOS's terminal driver sometimes writes "y\r\r\n" for a line (seen
    // in CI on about 0.1% of the lines), so carriage returns are ignored.
    let lines = text.replace('\r', "").matches("y\n").count();
    assert_eq!(lines, LINES, "{} bytes in {last} events", text.len());
    // The shell's prompt may already follow the marker; the scrollback
    // covers exactly the events up to its `seq`.
    let (kept, seq) = pty.scrollback(&id).expect("scrollback");
    while last < seq {
        match next(&mut rx, &id).await {
            TerminalsEvent::Output { data, seq, .. } => {
                assert_eq!(seq, last + 1);
                last = seq;
                text += &data;
            }
            exited => panic!("{exited:?}"),
        }
    }
    assert_eq!(seq, last);
    assert!(text.ends_with(&kept));
    pty.close(&id).expect("close");
    exit_code(&mut rx, &id).await;
}

#[test]
fn ids_of_one_run_share_a_suffix_another_run_does_not_know() {
    let pty = Pty::new();
    let first = pty
        .open(here(), SIZE, Core::new("test").sink())
        .expect("open");
    assert!(first.0.starts_with("t1-") && first.0.len() > 3, "{first:?}");
    // A front end that kept the id of an earlier run's first terminal.
    let earlier = TerminalId("t1".into());
    assert_eq!(
        pty.scrollback(&earlier).expect_err("unknown").code,
        ErrorCode::NotFound
    );
    pty.close(&first).expect("close");
    // The pid and the time stay apart, so two runs cannot run together.
    let parts: Vec<&str> = first.0.split('-').collect();
    assert_eq!(parts.len(), 3, "{first:?}");
    assert_eq!(
        u32::from_str_radix(parts[1], 16).ok(),
        Some(std::process::id())
    );
}

#[cfg(unix)]
#[tokio::test]
async fn runs_a_command_without_a_shell_with_its_own_variables() {
    let pty = Pty::default();
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let command = ovra_core::services::CommandLine {
        program: PathBuf::from("/bin/sh"),
        args: vec![
            "-c".into(),
            "printf '%s|%s|%s' \"$1\" \"$OVRA_A\" \"${HOME:-none}\"".into(),
            "sh".into(),
            "a b;c".into(),
        ],
        env: vec![("OVRA_A".into(), Some("set".into())), ("HOME".into(), None)],
        cwd: here(),
    };
    let id = pty.open_command(command, SIZE, core.sink()).expect("open");
    let text = output_until(&mut rx, &id, "none").await;
    assert!(text.contains("a b;c|set|none"), "{text:?}");
    assert_eq!(exit_code(&mut rx, &id).await, Some(0));
}

#[cfg(unix)]
#[tokio::test]
async fn tells_which_command_runs_in_the_foreground_and_when_it_ends() {
    // An interactive shell gives each command its own process group.
    let pty = Pty::with_program(&["/bin/sh", "-i"]);
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let id = pty.open(here(), SIZE, core.sink()).expect("open");
    output_until(&mut rx, &id, "$ ").await;
    assert!(pty.commands().is_empty(), "at the prompt");
    // `cat` waits for input: it runs until it reads the end of input.
    pty.input(&id, "cat -u\r").expect("type");
    let line = command(&mut rx, &id).await;
    assert_eq!(line.as_deref(), Some("cat -u"));
    let now = pty.commands();
    assert_eq!(now.len(), 1);
    assert_eq!((&now[0].id, now[0].now.line.as_str()), (&id, "cat -u"));
    pty.input(&id, "\x04").expect("end of input");
    assert_eq!(command(&mut rx, &id).await, None);
    assert!(pty.commands().is_empty(), "back at the prompt");
    pty.close(&id).expect("close");
}

#[cfg(unix)]
#[tokio::test]
async fn an_agents_terminal_shows_its_screen_as_text_without_ovras_variables() {
    let pty = Pty::default();
    let core = Core::new("test");
    let mut rx = core.subscribe();
    // A full-screen program draws on its own screen; `cat` then echoes keys.
    let command = ovra_core::services::CommandLine {
        program: PathBuf::from("/bin/sh"),
        args: vec![
            "-c".into(),
            // Cargo sets it for this process; the agent's command must not see it.
            "printf 'one\\ntwo\\n\\033[?1049h\\033[Htop %s' \"${CARGO_MANIFEST_DIR:-clean}\"; cat"
                .into(),
        ],
        env: Vec::new(),
        cwd: here(),
    };
    let id = pty.open_agent(command, SIZE, core.sink()).expect("open");
    output_until(&mut rx, &id, "clean").await;
    let screen = pty.screen(&id, 10).expect("screen");
    assert_eq!(screen.text, "top clean");
    assert!(screen.alternate && screen.running);
    assert_eq!(screen.cursor, (0, 9));
    pty.input(&id, "hi\r").expect("type");
    output_until(&mut rx, &id, "hi").await;
    let screen = pty.screen(&id, 0).expect("screen");
    assert!(screen.text.starts_with("top clean"), "{screen:?}");
    pty.resize(&id, TermSize { cols: 40, rows: 5 })
        .expect("resize");
    pty.close(&id).expect("close");
    // A person's terminal keeps no screen.
    let shell = pty.open(here(), SIZE, core.sink()).expect("open");
    assert_eq!(
        pty.screen(&shell, 0).expect_err("no screen").code,
        ErrorCode::Unavailable
    );
    pty.close(&shell).expect("close");
}

#[cfg(unix)]
#[tokio::test]
async fn an_agents_terminal_gives_rows_that_scrolled_off() {
    let pty = Pty::default();
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let line = ovra_core::services::CommandLine {
        program: PathBuf::from("/bin/sh"),
        args: vec!["-c".into(), "seq 1 30; echo done".into()],
        env: Vec::new(),
        cwd: here(),
    };
    let id = pty.open_agent(line, SIZE, core.sink()).expect("open");
    output_until(&mut rx, &id, "done").await;
    exit_code(&mut rx, &id).await;
    let screen = pty.screen(&id, 5).expect("screen");
    assert!(!screen.running);
    let rows: Vec<&str> = screen.text.lines().collect();
    // More than the 24 rows on screen: 5 above them. Whether the
    // cursor's row under "done" is on screen yet decides the first.
    assert!(rows.len() > 24, "{rows:?}");
    assert!(matches!(rows.first().copied(), Some("4" | "5")), "{rows:?}");
    assert_eq!(rows.last().copied(), Some("done"));
    pty.close(&id).expect("close");
}
