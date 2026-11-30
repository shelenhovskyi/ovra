//! The interactive `claude` of a terminal session, as far as Ovra sees it
//! (`docs/specs/claude-terminal-fallback.md`): a prompt on its screen,
//! the hooks of its `--settings` run as Claude runs them, and a line or a
//! paste per prompt. A prompt whose last line is `run <command>` asks to
//! run that command; any other is answered `done <last line>`. The fixture variable set to `no-hooks` runs none.

use std::io::{BufRead, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

pub(crate) fn play(args: &[String]) -> Result<(), String> {
    let settings: Value = args
        .iter()
        .position(|a| a == "--settings")
        .and_then(|at| args.get(at + 1))
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or(Value::Null);
    let hooks = std::env::var("OVRA_FAKE_CLAUDE_FIXTURE").as_deref() != Ok("no-hooks");
    let hook = |event: &str, input: Value| -> Option<(i32, String, String)> {
        let command = settings
            .pointer(&format!("/hooks/{event}/0/hooks/0/command"))?
            .as_str()?;
        if !hooks {
            return None;
        }
        let mut input = input;
        input["hook_event_name"] = json!(event);
        let mut child = Command::new("sh")
            .args(["-c", command])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;
        child
            .stdin
            .take()?
            .write_all(input.to_string().as_bytes())
            .ok()?;
        let out = child.wait_with_output().ok()?;
        Some((
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ))
    };
    let mut screen = std::io::stdout().lock();
    let mut show = |text: &str| {
        let _ = write!(screen, "{text}\r\n");
        let _ = screen.flush();
    };
    hook("SessionStart", json!({"source": "startup"}));
    show("fake claude");
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let mut n = 0;
    while let Some(line) = lines.next() {
        n += 1;
        let mut text = line.map_err(|e| e.to_string())?;
        // A paste is one prompt, line breaks and all.
        if text.starts_with("\u{1b}[200~") {
            while !text.contains("\u{1b}[201~") {
                let Some(next) = lines.next() else { break };
                text.push('\n');
                text.push_str(&next.map_err(|e| e.to_string())?);
            }
        }
        let text = text.replace("\u{1b}[200~", "").replace("\u{1b}[201~", "");
        if text == "exit" {
            break;
        }
        hook("UserPromptSubmit", json!({"prompt": text}));
        // Ovra's notes come first; the person's prompt is the last line.
        let last = text.lines().last().unwrap_or_default();
        let answer = match last.strip_prefix("run ") {
            Some(command) => {
                let id = format!("toolu_{n}");
                let call = json!({"tool_name": "Bash", "tool_input": {"command": command},
                    "tool_use_id": id});
                match hook("PreToolUse", call) {
                    Some((2, _, why)) => format!("blocked: {}", why.trim()),
                    Some((_, out, _)) if out.contains("\"deny\"") => format!("denied {command}"),
                    Some((_, out, _)) if out.contains("\"ask\"") => format!("asks {command}"),
                    _ => {
                        hook(
                            "PostToolUse",
                            json!({"tool_name": "Bash", "tool_use_id": id,
                                "tool_response": {"stdout": "ran"}}),
                        );
                        format!("ran {command}")
                    }
                }
            }
            None => format!("done {last}"),
        };
        show(&answer);
        hook("Stop", json!({"last_assistant_message": answer}));
    }
    hook("SessionEnd", json!({"reason": "exit"}));
    Ok(())
}
