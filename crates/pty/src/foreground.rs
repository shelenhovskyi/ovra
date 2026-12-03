//! What a terminal's shell runs in the foreground (Unix): a command typed
//! at its prompt that has not ended yet, like `just e2e` or a dev server.
//!
//! The pseudo-terminal knows its foreground process group. While that is
//! the shell's own, the shell waits at its prompt; any other group is a
//! command it started. A thread per terminal looks once a second and emits
//! `terminals.command` when that changes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ovra_core::protocol::terminals::{CommandNow, TerminalId, TerminalsEvent};
use ovra_core::services::EventSink;

use crate::{Terminal, lock};

/// How often each terminal's foreground is looked at.
pub(crate) const EVERY: Duration = Duration::from_secs(1);
/// Longest command line kept; the rest is cut.
const MAX_LINE: usize = 300;

/// Watches terminal `id`, whose shell is process `shell`, until its shell ends.
pub(crate) fn watch(
    terminals: Arc<Mutex<HashMap<TerminalId, Terminal>>>,
    id: TerminalId,
    shell: u32,
    sink: EventSink,
    every: Duration,
) {
    thread::spawn(move || {
        let mut seen: Option<i32> = None;
        loop {
            thread::sleep(every);
            let leader = {
                let terminals = lock(&terminals);
                let Some(session) = terminals.get(&id).and_then(|t| t.session.as_ref()) else {
                    break;
                };
                session.master.process_group_leader()
            };
            let other = leader.filter(|&group| u32::try_from(group).ok() != Some(shell));
            if other == seen {
                continue;
            }
            seen = other;
            let command = other.map(|group| CommandNow {
                line: command_line(group),
                since_ms: now_ms(),
            });
            match lock(&terminals).get_mut(&id) {
                Some(t) if t.session.is_some() => t.command.clone_from(&command),
                _ => break,
            }
            sink.emit(TerminalsEvent::Command {
                id: id.clone(),
                command,
            });
        }
    });
}

/// The command line of process `pid`: from `/proc` on Linux, else from `ps`.
fn command_line(pid: i32) -> String {
    let from_proc = std::fs::read(format!("/proc/{pid}/cmdline"))
        .ok()
        .map(|raw| {
            raw.split(|b| *b == 0)
                .filter(|arg| !arg.is_empty())
                .map(String::from_utf8_lossy)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty());
    let line = from_proc.or_else(|| {
        std::process::Command::new("/bin/ps")
            .args(["-o", "command=", "-p", &pid.to_string()])
            .output()
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    });
    cut(line.unwrap_or_default())
}

fn cut(mut line: String) -> String {
    if line.len() > MAX_LINE {
        let mut end = MAX_LINE;
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        line.truncate(end);
        line.push('…');
    }
    line
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::cut;

    #[test]
    fn a_long_line_is_cut_on_a_character() {
        assert_eq!(cut("just e2e".into()), "just e2e");
        let long = "é".repeat(200);
        let short = cut(long);
        assert!(short.ends_with('…') && short.len() <= 300 + '…'.len_utf8());
    }
}
