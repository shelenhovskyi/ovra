//! Hints that a working session may be stuck (`docs/specs/stuck-and-resume.md`):
//! the same tool call with the same result again and again, a run of
//! failed tool calls, nothing from the agent for a long time, or many
//! steps and tokens while its files stay as they were (owner 2026-12-10:
//! "tokens go, the diff does not grow"). Only hints: Ovra never stops an
//! agent for them; a task's lead hears them, the person decides.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use tokio::time::Instant;

use crate::Core;
use crate::core::WeakCore;
use crate::protocol::agents::{AgentMessage, AgentStatus, AgentsEvent, Stuck, ToolCall};

/// The same call with the same result this many times is a loop.
const REPEATS: u32 = 3;
/// This many failed calls in a row.
const FAILURES: u32 = 5;
/// The latest finished calls looked at for repeats.
const WINDOW: usize = 12;
/// Nothing from a working agent for this long.
pub(crate) const SILENT: Duration = Duration::from_secs(10 * 60);
/// Steps since its files last changed that repeat a call it made since
/// then (the same tool with the same input, Ovra's tools aside) and make a
/// session that should change files look spinning. A step that reads or
/// runs something new is progress: a part that reads a long history is
/// not going in circles (owner, 2026-12-11).
const QUIET_STEPS: u32 = 30;
/// Tokens of its finished turns that made no new call since its files last
/// changed, as the agent counts them (context read again included), that
/// do the same across turns: a lead that sends a worker back again and
/// again.
const QUIET_TOKENS: u64 = 8_000_000;
/// Calls remembered since its files last changed, to tell a new one.
const SEEN: usize = 4096;
/// Ovra's own IDE tools: a coordinator that asks about its workers again
/// while it waits for them is not stuck.
const IDE_TOOLS: &str = "mcp__ovra__";

/// One session's watch over its current turn.
#[derive(Debug)]
pub(crate) struct Watch {
    /// Calls of this turn that have not finished, by id.
    calls: HashMap<String, (String, ToolCall, u64)>,
    /// The latest finished calls: what they called and got, hashed.
    done: VecDeque<(u64, String, ToolCall)>,
    /// Failed calls in a row, up to now.
    failing: u32,
    /// When the agent last showed anything.
    last: Instant,
    silent: bool,
    /// The hint clients were last told of.
    shown: Option<Stuck>,
    /// Whether its work is to change files: not a research session's, nor
    /// a lead's, which reads and directs.
    changes_files: bool,
    /// Calls of its own or its helpers' that change a file and have not
    /// finished, by id.
    edits: std::collections::HashSet<String>,
    /// Steps since its files last changed that repeat an earlier call,
    /// across turns.
    quiet_steps: u32,
    /// Tokens of finished turns that made no new call since its files
    /// last changed.
    quiet_tokens: u64,
    /// The calls (tool and input, hashed) made since its files last changed.
    seen: HashSet<u64>,
    /// Whether the current turn made a call not in `seen`.
    turn_new: bool,
    /// The hints its lead heard this turn, by [`key`]: each once.
    heard: HashSet<String>,
    /// Steps and tokens its lead last heard it spinning at: it hears again
    /// only when either doubles (owner, 2026-12-11: a note on every step).
    heard_spin: Option<(u32, u64)>,
}

/// A hint that changed ([`Watch::changed`]): what clients show, and
/// whether a task's lead hears it, once for each hint and not for each new
/// count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) stuck: Option<Stuck>,
    pub(crate) lead: bool,
}

/// Which hint `stuck` is, whatever its counts.
fn key(stuck: &Stuck) -> String {
    match stuck {
        Stuck::Repeating { name, call, .. } => format!("repeating {name} {call:?}"),
        Stuck::Failing { .. } => "failing".into(),
        Stuck::Silent { .. } => "silent".into(),
        Stuck::Spinning { .. } => "spinning".into(),
    }
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            calls: HashMap::new(),
            done: VecDeque::new(),
            failing: 0,
            last: Instant::now(),
            silent: false,
            shown: None,
            changes_files: false,
            edits: std::collections::HashSet::new(),
            quiet_steps: 0,
            quiet_tokens: 0,
            seen: HashSet::new(),
            turn_new: false,
            heard: HashSet::new(),
            heard_spin: None,
        }
    }
}

impl Watch {
    /// What the hint is now.
    pub(crate) fn hint(&self) -> Option<Stuck> {
        if self.silent {
            return Some(Stuck::Silent {
                minutes: u32::try_from(SILENT.as_secs() / 60).unwrap_or(u32::MAX),
            });
        }
        self.repeating()
            .or_else(|| {
                (self.failing >= FAILURES).then_some(Stuck::Failing {
                    times: self.failing,
                })
            })
            .or_else(|| self.spinning())
    }

    fn spinning(&self) -> Option<Stuck> {
        (self.changes_files
            && (self.quiet_steps >= QUIET_STEPS || self.quiet_tokens >= QUIET_TOKENS))
            .then_some(Stuck::Spinning {
                steps: self.quiet_steps,
                tokens: self.quiet_tokens,
            })
    }

    /// Whether the session's work is to change files ([`Self::spinning`]).
    pub(crate) fn changes_files(&mut self, changes: bool) {
        self.changes_files = changes;
    }

    /// Its files changed: the work moves on.
    pub(crate) fn files_changed(&mut self) {
        self.quiet_steps = 0;
        self.quiet_tokens = 0;
        self.seen.clear();
        self.heard_spin = None;
    }

    fn repeating(&self) -> Option<Stuck> {
        let mut counts: HashMap<u64, u32> = HashMap::new();
        let mut best: Option<(u32, &(u64, String, ToolCall))> = None;
        // The newest first, so that of equal counts the latest wins.
        for done in self.done.iter().rev() {
            let n = counts.entry(done.0).or_default();
            *n += 1;
            if *n >= REPEATS && best.is_none_or(|(times, _)| *n > times) {
                best = Some((*n, done));
            }
        }
        best.map(|(times, (_, name, call))| Stuck::Repeating {
            name: name.clone(),
            call: call.clone(),
            times,
        })
    }

    /// The hint, if it changed since clients were last told.
    pub(crate) fn changed(&mut self) -> Option<Change> {
        let hint = self.hint();
        if hint == self.shown {
            return None;
        }
        self.shown.clone_from(&hint);
        let lead = hint.as_ref().is_some_and(|h| self.news(h));
        Some(Change { stuck: hint, lead })
    }

    /// Whether the lead has not heard `hint` yet: each hint once a turn,
    /// spinning once until its counts double.
    fn news(&mut self, hint: &Stuck) -> bool {
        if let Stuck::Spinning { steps, tokens } = *hint {
            let again = self.heard_spin.is_none_or(|(s, t)| {
                steps >= s.max(QUIET_STEPS).saturating_mul(2)
                    || tokens >= t.max(QUIET_TOKENS).saturating_mul(2)
            });
            if again {
                self.heard_spin = Some((steps, tokens));
            }
            return again;
        }
        self.heard.insert(key(hint))
    }

    /// The agent showed something (a message, a piece of text).
    pub(crate) fn active(&mut self) {
        self.last = Instant::now();
        self.silent = false;
    }

    /// Takes in a message of the transcript.
    pub(crate) fn see(&mut self, message: &AgentMessage) {
        self.active();
        self.see_changes(message);
        match message {
            // The person's message starts a new turn.
            AgentMessage::UserText { .. } => self.reset(),
            AgentMessage::ToolUse {
                id,
                name,
                input,
                call,
                parent: None,
            } if !name.starts_with(IDE_TOOLS) => {
                let mut hash = DefaultHasher::new();
                name.hash(&mut hash);
                input.to_string().hash(&mut hash);
                self.calls
                    .insert(id.clone(), (name.clone(), call.clone(), hash.finish()));
            }
            AgentMessage::ToolResult {
                tool_use_id,
                output,
                is_error,
                parent: None,
            } => {
                let Some((name, call, hash)) = self.calls.remove(tool_use_id) else {
                    return;
                };
                self.failing = if *is_error { self.failing + 1 } else { 0 };
                let mut hash = {
                    let mut seeded = DefaultHasher::new();
                    hash.hash(&mut seeded);
                    seeded
                };
                output.hash(&mut hash);
                is_error.hash(&mut hash);
                self.done.push_back((hash.finish(), name, call));
                if self.done.len() > WINDOW {
                    self.done.pop_front();
                }
            }
            _ => {}
        }
    }

    /// Counts steps and tokens until a call that changes a file succeeds,
    /// its own or a helper's.
    fn see_changes(&mut self, message: &AgentMessage) {
        use crate::protocol::agents::ToolKind;
        match message {
            AgentMessage::ToolUse {
                id,
                name,
                input,
                call,
                ..
            } => {
                if matches!(
                    call.kind,
                    ToolKind::Edit | ToolKind::Delete | ToolKind::Move
                ) {
                    self.edits.insert(id.clone());
                }
                if !name.starts_with(IDE_TOOLS) {
                    let mut hash = DefaultHasher::new();
                    name.hash(&mut hash);
                    input.to_string().hash(&mut hash);
                    let hash = hash.finish();
                    if self.seen.contains(&hash) {
                        self.quiet_steps = self.quiet_steps.saturating_add(1);
                    } else {
                        self.turn_new = true;
                        if self.seen.len() < SEEN {
                            self.seen.insert(hash);
                        }
                    }
                }
            }
            AgentMessage::ToolResult {
                tool_use_id,
                is_error,
                ..
            } => {
                if self.edits.remove(tool_use_id) && !is_error {
                    self.files_changed();
                }
            }
            AgentMessage::TurnEnd { usage, .. } => {
                self.edits.clear();
                if !std::mem::take(&mut self.turn_new) {
                    self.quiet_tokens = self
                        .quiet_tokens
                        .saturating_add(usage.input_tokens.saturating_add(usage.output_tokens));
                }
            }
            _ => {}
        }
    }

    /// The session changed state: a turn that ends takes its hint along.
    pub(crate) fn status(&mut self, status: &AgentStatus) {
        self.active();
        if !matches!(
            status,
            AgentStatus::Working | AgentStatus::WaitingForApproval
        ) {
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.calls.clear();
        self.done.clear();
        self.failing = 0;
        self.heard.clear();
    }

    /// Marks it silent if it has been for [`SILENT`]; `Some` with the
    /// time to look again otherwise.
    pub(crate) fn silence(&mut self, now: Instant) -> Option<Instant> {
        if self.silent {
            return None;
        }
        let due = self.last + SILENT;
        if due <= now {
            self.silent = true;
            None
        } else {
            Some(due)
        }
    }
}

/// A session works: looks for silence while any does.
pub(crate) fn wake(core: &Core) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let sessions = core.sessions();
    {
        let mut running = super::lock(&sessions.silence_watch);
        if *running {
            return;
        }
        *running = true;
    }
    runtime.spawn(watch(core.downgrade()));
}

/// The files of `session`'s copy changed, by any means (a command too):
/// its watch counts afresh, and clients hear a hint that went.
pub(crate) fn files_changed(core: &Core, session: &crate::protocol::agents::SessionId) {
    let changed = core
        .sessions()
        .find(session, |s| s.files_changed())
        .ok()
        .flatten();
    if let Some(change) = changed {
        core.sink().emit(AgentsEvent::Stuck {
            session: session.clone(),
            stuck: change.stuck,
        });
    }
}

async fn watch(core: WeakCore) {
    loop {
        let Some(core) = core.upgrade() else {
            return;
        };
        let sessions = core.sessions();
        // Told once the flag is let go: telling a lead may wake it, and
        // waking takes the flag.
        let mut hints = Vec::new();
        let next = {
            // Under the flag `wake` takes, so a session that starts working
            // now either is seen here or starts a new watch.
            let mut running = super::lock(&sessions.silence_watch);
            let (changed, next) = sessions.silence(Instant::now());
            for (session, Change { stuck, lead }) in changed {
                if let Some(hint) = stuck.as_ref().filter(|_| lead) {
                    hints.push((session.clone(), hint.clone()));
                }
                core.sink().emit(AgentsEvent::Stuck { session, stuck });
            }
            if next.is_none() {
                *running = false;
                return;
            }
            next
        };
        for (session, hint) in hints {
            crate::orchestration::on_stuck(&core, &session, &hint);
        }
        drop(core);
        if let Some(next) = next {
            tokio::time::sleep_until(next).await;
        }
    }
}

#[cfg(test)]
mod tests;
