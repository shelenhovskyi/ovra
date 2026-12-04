//! A task's lead keeps or discards its parts' work on the person's own
//! words (ADR 0030, `settle_review`). The core checks the words, not the
//! model: the person (never the lead, a part or Ovra, and never from a
//! paired phone, where Keep and Discard are not allowed) wrote in the
//! lead's conversation after each named item was ready, and those words
//! have not settled anything yet. One message settles the items one call
//! names. Keep and Discard then take the person's own paths, with their
//! checks and Undo; anything the person must look at stays theirs.

use std::sync::atomic::{AtomicU64, Ordering};

use super::{Result, behind, conflict, forbidden, not_found, review, tasks};
use crate::Core;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::review::{ChangedBy, ReviewItem, ReviewState};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{ToolCaller, ToolRole};

/// What the lead does with its parts' work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settle {
    Keep,
    Discard,
}

/// The person's latest words a task's lead heard.
#[derive(Debug, Clone)]
pub(super) struct Heard {
    tick: u64,
    text: String,
    /// Written on a paired phone.
    phone: bool,
    /// They settled items already.
    used: bool,
}

static TICKS: AtomicU64 = AtomicU64::new(0);

/// The next moment of this run of Ovra: what happened later has a larger one.
pub(super) fn tick() -> u64 {
    TICKS.fetch_add(1, Ordering::Relaxed) + 1
}

/// The person's `text` reached `session`'s transcript; `phone`: written on
/// a paired phone. Kept when `session` leads a task.
pub(crate) fn person_wrote(core: &Core, session: &SessionId, text: &str, phone: bool) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    if state
        .tasks
        .iter()
        .any(|t| !t.solo && &t.coordinator == session)
    {
        let heard = Heard {
            tick: tick(),
            text: text.to_owned(),
            phone,
            used: false,
        };
        state.heard.insert(session.clone(), heard);
    }
}

/// An item that may be settled, with the fingerprint a Keep checks.
struct Ready {
    id: crate::protocol::review::ReviewId,
    fingerprint: Option<String>,
}

impl Core {
    /// `settle_review`: keeps or discards the work of the caller's parts
    /// `agents` as the person's latest words in its conversation asked.
    pub async fn settle_review(
        &self,
        caller: &ToolCaller,
        agents: &[SessionId],
        settle: Settle,
    ) -> Result<Vec<ReviewItem>> {
        if caller.role != ToolRole::Coordinator {
            return Err(forbidden("only the task's coordinator settles reviews"));
        }
        let task = tasks::of_coordinator(self, &caller.session)?;
        if agents.is_empty() {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "name the parts whose work to settle (agent_ids)",
            ));
        }
        let heard = words(self, &caller.session)?;
        let mut ready = Vec::new();
        for agent in agents {
            let worker = task
                .workers
                .iter()
                .find(|w| &w.session == agent)
                .ok_or_else(|| not_found(format!("part {} in this task", agent.0)))?;
            let refuse = |why: &str| forbidden(format!("{}: {why}", worker.name));
            if !worker.repos.is_empty() {
                return Err(refuse(
                    "its work spans repositories; the person keeps or discards it in Review",
                ));
            }
            let entry = review::of_session(self, agent)
                .filter(|e| {
                    e.project == task.project
                        && e.mode == SessionMode::Isolated
                        && e.state == ReviewState::Open
                        && e.requested
                })
                .ok_or_else(|| refuse("it has no work waiting for review"))?;
            if entry.ready_tick >= heard.tick {
                return Err(refuse(
                    "its work was ready only after the person's latest words; ask them about it",
                ));
            }
            if review::busy(self, agent) {
                return Err(conflict(format!(
                    "{}: it is still working; settle it once it finishes",
                    worker.name
                )));
            }
            let fingerprint = settles(self, &entry, settle).await?.map_err(refuse)?;
            ready.push(Ready {
                id: entry.id,
                fingerprint,
            });
        }
        take_words(self, &caller.session, heard.tick)?;
        let mut items = Vec::new();
        for Ready { id, fingerprint } in ready {
            let words = Some(heard.text.clone());
            let done = match settle {
                Settle::Keep => {
                    let choice = review::Keep {
                        commit: None,
                        fingerprint,
                        include_protected: false,
                        auto: false,
                        words,
                    };
                    review::keep(self, &id, choice).await
                }
                Settle::Discard => review::discard(self, &id, words).await,
            };
            match done {
                Ok((item, _, _)) => items.push(item),
                Err(e) if items.is_empty() => {
                    // Nothing was settled: the words still stand.
                    give_back(self, &caller.session, heard.tick);
                    return Err(e);
                }
                Err(e) => {
                    let settled: Vec<&str> = items.iter().map(|i| i.id.0.as_str()).collect();
                    return Err(ProtocolError::new(
                        e.code,
                        format!("{} (settled before it: {})", e.message, settled.join(", ")),
                    ));
                }
            }
        }
        Ok(items)
    }
}

/// The person's words that may settle items now.
fn words(core: &Core, lead: &SessionId) -> Result<Heard> {
    let heard = core.orchestration_state().lock().heard.get(lead).cloned();
    match heard {
        None => Err(forbidden(
            "only the person's own words in this conversation let you keep or discard a part's \
             work, and none came after it was ready; ask the person",
        )),
        Some(h) if h.phone => Err(forbidden(
            "the person's latest words came from their phone, where Keep and Discard are not \
             allowed; ask them to decide on the computer",
        )),
        Some(h) if h.used => Err(forbidden(
            "the person's latest words settled work already; each message of theirs settles \
             only the parts one call names. Ask the person",
        )),
        Some(h) => Ok(h),
    }
}

/// Marks the words `tick` as used, unless another call took them first.
fn take_words(core: &Core, lead: &SessionId, tick: u64) -> Result<()> {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    match guard.heard.get_mut(lead) {
        Some(h) if h.tick == tick && !h.used => {
            h.used = true;
            Ok(())
        }
        _ => Err(conflict(
            "the person's words changed or settled work meanwhile; read them again",
        )),
    }
}

fn give_back(core: &Core, lead: &SessionId, tick: u64) {
    if let Some(h) = core.orchestration_state().lock().heard.get_mut(lead)
        && h.tick == tick
    {
        h.used = false;
    }
}

/// Whether the lead may settle `entry` as `settle` says: `Ok(Ok(_))` with
/// the fingerprint a Keep checks, `Ok(Err(why))` when it stays the
/// person's: protected files, git hooks or config, or, for a Keep, files
/// the project changed too that do not merge.
async fn settles(
    core: &Core,
    entry: &review::Entry,
    settle: Settle,
) -> Result<std::result::Result<Option<String>, &'static str>> {
    let (files, fingerprint, _) = review::listed(core, entry, None).await?;
    if !files.iter().any(|f| f.by != ChangedBy::Outside) {
        return Ok(Err("it has no changes of its own"));
    }
    let mut item = review::item(core, entry).await?;
    if files
        .iter()
        .chain(&item.files)
        .any(|f| f.protected || f.blocked)
    {
        return Ok(Err(
            "it changes protected files; the person decides on those in Review",
        ));
    }
    if !item.git_changes.is_empty() || item.git_unchecked {
        return Ok(Err(
            "it changes git hooks or config; the person decides on those in Review",
        ));
    }
    // Discarding brings nothing into the project: no clash to settle.
    if settle == Settle::Discard {
        return Ok(Ok(fingerprint));
    }
    let root = core.root(&entry.project)?;
    if let Ok(main) = core.worktrees().look(root.clone()).await {
        behind::fill(core, entry, &mut item, &root, &main).await;
    }
    let clash = "files it changed changed in the project too; the person settles that in Review";
    let Some(behind) = item.behind.filter(|b| !b.clashes.is_empty()) else {
        return Ok(Ok(fingerprint));
    };
    if !behind.merges {
        return Ok(Err(clash));
    }
    // As Ovra's own keep: only once the project's changes merged cleanly.
    let merged = behind::merge_for_keep(core, &entry.id, fingerprint.clone(), false).await?;
    if merged == fingerprint {
        return Ok(Err(clash));
    }
    Ok(Ok(merged))
}
