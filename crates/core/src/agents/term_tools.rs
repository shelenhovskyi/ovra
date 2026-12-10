//! Agents' terminals (`term_*` IDE tools): an agent starts an interactive
//! command (a REPL, a full-screen program, `flutter run`) in a terminal of
//! its own, types into it and reads its screen as text. The command is
//! decided and contained as the session's own shell call would be
//! (`Core::agent_command`); the person sees the terminal live and can take
//! it over, which refuses the agent's keys until they give it back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::terminals::{AgentTerminal, TermSize, TerminalId, TerminalsEvent};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{TermScreen, ToolCaller};

type Result<T> = std::result::Result<T, ProtocolError>;

/// How many terminals one session may have open.
const MAX_PER_SESSION: usize = 4;
/// The size an agent's terminal starts at; the person's view may change it.
const SIZE: TermSize = TermSize {
    cols: 120,
    rows: 40,
};
/// How long output must stop before a screen counts as settled.
const SETTLE: Duration = Duration::from_millis(300);
/// How often a wait looks at the screen.
const POLL: Duration = Duration::from_millis(100);
/// How long a send or an open waits for output to settle, unless told.
const DEFAULT_WAIT_MS: u64 = 2_000;
/// The longest wait and history, as `tools.json` says.
const MAX_WAIT_MS: u64 = 30_000;
const MAX_HISTORY: usize = 1_000;
/// The most bytes one send types.
const MAX_TYPED: usize = 16_000;

/// The agents' open terminals, by id, and those opened unasked only
/// because Claude's classifier judges what the agent types.
#[derive(Debug, Default)]
pub(crate) struct State(
    Mutex<BTreeMap<TerminalId, AgentTerminal>>,
    Mutex<BTreeSet<TerminalId>>,
);

impl State {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<TerminalId, AgentTerminal>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn classified(&self) -> MutexGuard<'_, BTreeSet<TerminalId>> {
        self.1.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether terminal `id` opened unasked, its keys judged by Claude's
    /// classifier.
    pub(super) fn unasked(&self, id: &TerminalId) -> bool {
        self.classified().contains(id)
    }
}

impl Core {
    /// `term_open`: starts `command` for the caller's session in a terminal
    /// of its own and answers with its id and first screen.
    pub async fn term_open(
        &self,
        caller: &ToolCaller,
        command: &str,
        description: &str,
    ) -> Result<String> {
        let (command, description) = (command.trim(), description.trim());
        if self.open_terminals(&caller.session) >= MAX_PER_SESSION {
            return Err(too_many());
        }
        let (line, _host, classified) = self
            .agent_command(caller, command, description, true)
            .await?;
        let id = self
            .terminal_service()
            .open_agent(line, SIZE, self.sink())?;
        if classified {
            self.term_state().classified().insert(id.clone());
        } else {
            self.term_state().classified().remove(&id);
        }
        // Others opened meanwhile: it does not stay.
        let kept = {
            let mut state = self.term_state().lock();
            let open = state
                .values()
                .filter(|t| t.session == caller.session)
                .count();
            let room = open < MAX_PER_SESSION;
            if room {
                state.insert(
                    id.clone(),
                    AgentTerminal {
                        id: id.clone(),
                        session: caller.session.clone(),
                        project: caller.project.clone(),
                        description: description.to_owned(),
                        command: command.to_owned(),
                        taken: false,
                    },
                );
            }
            room
        };
        if !kept {
            let _ = self.terminal_service().close(&id);
            return Err(too_many());
        }
        // The session stopped while the person was asked: it does not stay.
        // Checked after the insert, so a stop from now on closes it itself.
        let live = self
            .sessions()
            .find(&caller.session, |s| !s.stopping() && !s.status().is_ended())
            .unwrap_or(false);
        if !live {
            self.term_state().lock().remove(&id);
            let _ = self.terminal_service().close(&id);
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the session is not running",
            ));
        }
        self.terminals_changed();
        let screen = self.settled(&id, 0, DEFAULT_WAIT_MS).await?;
        Ok(answer(&id, &screen, "Started it"))
    }

    /// `term_send`: types `keys` (named keys, or text) into the caller's
    /// terminal, then answers with its screen once output settles.
    pub async fn term_send(
        &self,
        caller: &ToolCaller,
        id: &TerminalId,
        keys: &[String],
        literal: bool,
        wait_ms: Option<u64>,
    ) -> Result<String> {
        let typed = typed(keys, literal);
        if typed.is_empty() || typed.len() > MAX_TYPED {
            return Err(bad("the keys are empty or too long"));
        }
        self.typeable(
            caller,
            id,
            Some(&super::blocked::typed_key(id, keys, literal)),
        )?;
        self.terminal_service().input(id, &typed)?;
        let screen = self
            .settled(id, 0, wait_ms.unwrap_or(DEFAULT_WAIT_MS))
            .await?;
        Ok(answer(id, &screen, "Typed it"))
    }

    /// `term_screen`: what the caller's terminal shows, with `history`
    /// lines above it; `wait_ms` first waits for output to settle.
    pub async fn term_screen(
        &self,
        caller: &ToolCaller,
        id: &TerminalId,
        history: usize,
        wait_ms: u64,
    ) -> Result<String> {
        self.own_terminal(caller, id)?;
        let screen = self.settled(id, history.min(MAX_HISTORY), wait_ms).await?;
        Ok(answer(id, &screen, "Its screen"))
    }

    /// `term_close`: stops what runs in the caller's terminal and forgets it.
    pub async fn term_close(&self, caller: &ToolCaller, id: &TerminalId) -> Result<String> {
        self.own_terminal(caller, id)?;
        self.term_state().lock().remove(id);
        self.terminals_changed();
        // Already gone from the service is fine: it is closed.
        let _ = self.terminal_service().close(id);
        Ok(format!("Closed terminal {}.", id.0))
    }

    /// Every agent's open terminal (`terminals.agents`).
    pub(crate) fn agent_terminals(&self) -> Vec<AgentTerminal> {
        self.term_state().lock().values().cloned().collect()
    }

    /// The person takes an agent's terminal over, or gives it back
    /// (`terminals.take`).
    pub(crate) fn take_terminal(&self, id: &TerminalId, taken: bool) -> Result<()> {
        {
            let mut state = self.term_state().lock();
            let terminal = state.get_mut(id).ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("terminal {} is not an agent's", id.0),
                )
            })?;
            if terminal.taken == taken {
                return Ok(());
            }
            terminal.taken = taken;
        }
        self.terminals_changed();
        Ok(())
    }

    /// The person closed a terminal (`terminals.close`): an agent's one is
    /// forgotten too.
    pub(crate) fn terminal_closed(&self, id: &TerminalId) {
        if self.term_state().lock().remove(id).is_some() {
            self.terminals_changed();
        }
    }

    fn open_terminals(&self, session: &SessionId) -> usize {
        self.term_state()
            .lock()
            .values()
            .filter(|t| &t.session == session)
            .count()
    }

    /// The caller's terminal, unless the person took it over, or it opened
    /// unasked at Auto and the session no longer decides there.
    /// `sent`: the `term_send` call's record key (`blocked::typed_key`).
    pub(super) fn typeable(
        &self,
        caller: &ToolCaller,
        id: &TerminalId,
        sent: Option<&str>,
    ) -> Result<AgentTerminal> {
        let terminal = self.own_terminal(caller, id)?;
        let unasked = self.term_state().classified().contains(id);
        // Claude's classifier judges each `term_send` the agent makes, never
        // one its script (`run_code`) makes, nor one the CLI asked about.
        if unasked
            && (crate::code::from_code(&caller.session)
                || sent.is_some_and(|sent| {
                    super::AgentHost::new(
                        caller.session.clone(),
                        caller.project.clone(),
                        self.sessions().clone(),
                        self.sink(),
                    )
                    .take_prompted(sent)
                }))
        {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                "these keys were not typed: Claude's check did not pass them (a script's \
                 call, or one it asked about) and this terminal opened without asking; ask \
                 the person, or type them with term_send yourself",
            ));
        }
        if unasked && !super::long_runs::classified(self, &caller.session) {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "your access changed since this terminal opened; close it with term_close \
                 and open it again with term_open",
            ));
        }
        if terminal.taken {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the person took this terminal over; read it with term_screen and wait \
                 until they give it back",
            ));
        }
        Ok(terminal)
    }

    pub(super) fn own_terminal(
        &self,
        caller: &ToolCaller,
        id: &TerminalId,
    ) -> Result<AgentTerminal> {
        self.term_state()
            .lock()
            .get(id)
            .filter(|t| t.session == caller.session)
            .cloned()
            .ok_or_else(|| not_agents(id))
    }

    fn terminals_changed(&self) {
        self.sink().emit(TerminalsEvent::Agents {
            terminals: self.agent_terminals(),
        });
    }

    /// The screen once output stopped for [`SETTLE`], or after `wait_ms`
    /// at most, or once its command ended.
    async fn settled(&self, id: &TerminalId, history: usize, wait_ms: u64) -> Result<TermScreen> {
        let service = self.terminal_service();
        let mut screen = service.screen(id, history)?;
        let deadline =
            tokio::time::Instant::now() + Duration::from_millis(wait_ms.min(MAX_WAIT_MS));
        let mut quiet = Duration::ZERO;
        while screen.running && quiet < SETTLE && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(POLL).await;
            let next = service.screen(id, history)?;
            quiet = if next.seq == screen.seq {
                quiet + POLL
            } else {
                Duration::ZERO
            };
            screen = next;
        }
        Ok(screen)
    }
}

/// The person stopped `session`: its terminals close with it.
/// Whether `session`'s agent has terminals open.
pub(super) fn has_terminals(core: &Core, session: &SessionId) -> bool {
    core.term_state()
        .lock()
        .values()
        .any(|t| &t.session == session)
}

pub(crate) fn session_stopped(core: &Core, session: &SessionId) {
    let closed: Vec<TerminalId> = {
        let mut state = core.term_state().lock();
        let ids: Vec<_> = state
            .values()
            .filter(|t| &t.session == session)
            .map(|t| t.id.clone())
            .collect();
        for id in &ids {
            state.remove(id);
        }
        ids
    };
    if closed.is_empty() {
        return;
    }
    core.terminals_changed();
    for id in closed {
        let _ = core.terminal_service().close(&id);
    }
}

/// What the agent reads: the screen as untrusted text, since the
/// program writes it.
pub(super) fn answer(id: &TerminalId, screen: &TermScreen, done: &str) -> String {
    let state = if screen.running {
        "still runs"
    } else {
        "has ended"
    };
    let full = if screen.alternate {
        ", full-screen program"
    } else {
        ""
    };
    format!(
        "{done}. Terminal {} {state}{full}; cursor at row {}, column {} (from 0).\n{}",
        id.0,
        screen.cursor.0,
        screen.cursor.1,
        crate::untrusted::untrusted("terminal", &screen.text)
    )
}

/// What `keys` type: each a named key (`Enter`, `C-c`, `Up`) or text, or
/// all text when `literal`.
fn typed(keys: &[String], literal: bool) -> String {
    keys.iter()
        .map(|key| {
            if literal {
                key.clone()
            } else {
                named(key).unwrap_or_else(|| key.clone())
            }
        })
        .collect()
}

/// The bytes a named key sends in an xterm, or `None` for text.
fn named(key: &str) -> Option<String> {
    let fixed = match key {
        "Enter" => "\r",
        "Tab" => "\t",
        "BTab" => "\x1b[Z",
        "Escape" | "Esc" => "\x1b",
        "Backspace" | "BSpace" => "\x7f",
        "Space" => " ",
        "Up" => "\x1b[A",
        "Down" => "\x1b[B",
        "Right" => "\x1b[C",
        "Left" => "\x1b[D",
        "Home" => "\x1b[H",
        "End" => "\x1b[F",
        "PageUp" | "PPage" => "\x1b[5~",
        "PageDown" | "NPage" => "\x1b[6~",
        "Delete" | "DC" => "\x1b[3~",
        "Insert" | "IC" => "\x1b[2~",
        "F1" => "\x1bOP",
        "F2" => "\x1bOQ",
        "F3" => "\x1bOR",
        "F4" => "\x1bOS",
        "F5" => "\x1b[15~",
        "F6" => "\x1b[17~",
        "F7" => "\x1b[18~",
        "F8" => "\x1b[19~",
        "F9" => "\x1b[20~",
        "F10" => "\x1b[21~",
        "F11" => "\x1b[23~",
        "F12" => "\x1b[24~",
        _ => "",
    };
    if !fixed.is_empty() {
        return Some(fixed.to_owned());
    }
    let mut chars = key.chars();
    match (chars.next(), chars.next(), chars.next(), chars.next()) {
        // `C-c`: the letter's control code; `C-[` is Escape, `C-@` NUL.
        (Some('C'), Some('-'), Some(c), None)
            if c.is_ascii_alphabetic() || "@[\\]^_".contains(c) =>
        {
            let code = (c.to_ascii_uppercase() as u8) & 0x1f;
            Some(char::from(code).to_string())
        }
        // `M-x`: Escape, then the key.
        (Some('M'), Some('-'), Some(c), None) => Some(format!("\x1b{c}")),
        _ => None,
    }
}

fn too_many() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Conflict,
        format!("you have {MAX_PER_SESSION} terminals open; close one with term_close first"),
    )
}

fn not_agents(id: &TerminalId) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::NotFound,
        format!("terminal {} is not one of your open terminals", id.0),
    )
}

fn bad(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn named_keys_send_their_codes_and_anything_else_is_text() {
        let keys: Vec<String> = ["r", "Enter", "C-c", "M-x", "Up", "Enter please"]
            .iter()
            .map(|k| (*k).to_owned())
            .collect();
        assert_eq!(typed(&keys, false), "r\r\x03\x1bx\x1b[AEnter please");
        assert_eq!(typed(&keys[1..2], true), "Enter");
    }
}
