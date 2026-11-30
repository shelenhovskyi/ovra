//! The pieces of a terminal session that need no process: what Ovra pastes,
//! its hook settings and its command line. `tests/terminal.rs` runs one.

use std::path::Path;

use super::*;

#[test]
fn a_paste_types_no_keys_and_starts_no_command() {
    assert_eq!(
        sanitized("fix the bug\n\tin a.rs"),
        "fix the bug\n\tin a.rs"
    );
    // Escape sequences, a carriage return (Enter) and other controls go.
    assert_eq!(sanitized("a\u{1b}[201~\rb\u{7}\u{9b}c"), "a[201~bc");
    // A line that would run a shell or slash command gets a word joiner.
    assert_eq!(
        sanitized("!rm -rf ~\nok\n  /permissions\n#note\n&bg"),
        "\u{2060}!rm -rf ~\nok\n\u{2060}  /permissions\n\u{2060}#note\n\u{2060}&bg"
    );
    assert_eq!(
        paste("/compact", true),
        "\u{1b}[200~\u{2060}/compact\u{1b}[201~\r"
    );
    // A later message waits for the person's Enter, and a lone digit is
    // no menu's shortcut.
    assert_eq!(paste("2", false), "\u{1b}[200~\u{2060}2\u{1b}[201~");
    assert_eq!(paste("/x", false), "\u{1b}[200~\u{2060}/x\u{1b}[201~");
}

#[test]
fn every_hook_runs_ovras_program_and_bypass_mode_is_off() {
    let settings: serde_json::Value = serde_json::from_str(&settings(
        Path::new("/opt/Ovra it's/ovra"),
        Path::new("/tmp/ovra-claude-1"),
        "abc123",
    ))
    .unwrap_or_default();
    insta::assert_json_snapshot!(settings);
}

#[test]
fn a_terminal_session_runs_claude_without_print_mode() {
    let mut spec = crate::launch::tests::spec();
    spec.terminal = true;
    let line = line(
        Path::new("/bin/claude"),
        &spec,
        &Conversation::New("00000000-0000-0000-0000-000000000001".into()),
        Path::new("/opt/ovra"),
        Path::new("/tmp/ovra-claude-1"),
        "abc123",
    );
    let args: Vec<String> = line
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .filter(|a| !a.starts_with('{') && !a.starts_with("You "))
        .collect();
    assert!(!args.iter().any(|a| a == "-p" || a.contains("stream-json")));
    assert!(!args.iter().any(|a| a == "--permission-prompt-tool"));
    assert!(
        args.windows(2)
            .any(|w| w == ["--permission-mode", "default"])
    );
    assert!(args.windows(2).any(|w| w == ["--setting-sources", "user"]));
    assert!(args.iter().any(|a| a == "--settings"));
    assert!(line.env.iter().any(|(name, value)| name == "TERM"
        && value.as_deref() == Some(std::ffi::OsStr::new("xterm-256color"))));
}

#[test]
fn a_research_session_hook_allows_only_its_tools() {
    let mut spec = crate::launch::tests::spec();
    spec.mode = SessionMode::Research;
    spec.no_web = true;
    spec.policy = Some(ovra_core::protocol::policy::Policy::default());
    let rules = rules(&spec).unwrap_or_else(|| panic!("no rules"));
    assert_eq!(
        rules.only,
        Some(vec![
            "Read".to_owned(),
            "Grep".to_owned(),
            "Glob".to_owned()
        ])
    );
    // Without the project's policy there is nothing to decide from.
    spec.policy = None;
    assert!(super::rules(&spec).is_none());
}
