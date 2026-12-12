//! A task's lead keeps or discards its parts' work on the person's own
//! words (ADR 0030, `settle_review`). The core checks the words, not the
//! model: the person (never the lead, a part or Ovra, and never from a
//! paired phone, where Keep and Discard are not allowed) wrote in the
//! lead's conversation after each named item was ready, and those words
//! have not settled that way yet. One message settles the items one keep
//! call and one discard call name ("keep A, drop B"), each item once.
//! Keep and Discard then take the person's own paths, with their checks
//! and Undo; anything the person must look at stays theirs. The words are
//! their yes to protected files too; at Auto and above the lead settles
//! parts at Auto on its own (ADR 0030, amended 2026-12-08).

use std::sync::atomic::{AtomicU64, Ordering};

use super::{Result, behind, check, conflict, forbidden, not_found, review, tasks};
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
    /// A keep call took them already.
    kept: bool,
    /// A discard call took them already.
    discarded: bool,
    /// The items they settled, either way: an item undone after it never
    /// goes the other way on the same words.
    taken: Vec<crate::protocol::review::ReviewId>,
}

impl Heard {
    /// Whether a call that settles as `settle` took these words already.
    fn used(&self, settle: Settle) -> bool {
        match settle {
            Settle::Keep => self.kept,
            Settle::Discard => self.discarded,
        }
    }

    fn mark(&mut self, settle: Settle, used: bool) {
        match settle {
            Settle::Keep => self.kept = used,
            Settle::Discard => self.discarded = used,
        }
    }
}

static TICKS: AtomicU64 = AtomicU64::new(0);

/// The next moment of this run of Ovra: what happened later has a larger one.
pub(super) fn tick() -> u64 {
    TICKS.fetch_add(1, Ordering::Relaxed) + 1
}

/// When and where the person wrote a message: taken when they sent or
/// queued it, so words queued before a part's work was ready never count
/// as written after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Written {
    tick: u64,
    /// On a paired phone.
    phone: bool,
}

impl Written {
    /// Written now; `phone`: on a paired phone.
    pub(crate) fn now(phone: bool) -> Self {
        Self {
            tick: tick(),
            phone,
        }
    }
}

/// The person's `text`, as `written`, reached `session`'s transcript. Kept
/// when `session` leads a task.
pub(crate) fn person_wrote(core: &Core, session: &SessionId, text: &str, written: Written) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    // The person's own message to a part is a new start: its failed
    // attempts are forgotten (ADR 0042 decision 8, `parts`).
    state.failures.remove(session);
    if state
        .tasks
        .iter()
        .any(|t| !t.solo && &t.coordinator == session)
    {
        let heard = Heard {
            tick: written.tick,
            text: text.to_owned(),
            phone: written.phone,
            kept: false,
            discarded: false,
            taken: Vec::new(),
        };
        state.heard.insert(session.clone(), heard);
    }
}

/// An item to settle, with the fingerprint a Keep checks.
struct Ready {
    id: crate::protocol::review::ReviewId,
    fingerprint: Option<String>,
    /// It changes protected files, which the Keep then includes.
    protected: bool,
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
        // At Auto and above the lead reviews its parts' work itself, as
        // the person asked (2026-12-08): no words of theirs are needed, for
        // parts at Auto too (one capped lower needs the person's words),
        // and never past the person's own hand (an Undo, a comment).
        let at_auto = |session: &SessionId| {
            crate::agents::decides_at(self, session)
                >= Some(crate::protocol::policy::AccessLevel::Auto)
        };
        let alone = at_auto(&caller.session)
            && agents.iter().all(|agent| {
                at_auto(agent) && review::of_session(self, agent).is_some_and(|e| !e.manual)
            });
        let heard = if alone {
            None
        } else {
            Some(words(self, &caller.session, settle)?)
        };
        // Every check first, with nothing changed: a refused call, or one
        // that lost the words to another, leaves each part's copy as it was.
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
            if heard.as_ref().is_some_and(|h| entry.ready_tick >= h.tick) {
                return Err(refuse(
                    "its work was ready only after the person's latest words; ask them about it",
                ));
            }
            // The lead settles on the part's request: not while its turn
            // end is read, as it may yet lose it (ADR 0042 decision 8).
            if review::busy(self, agent) || super::parts::ending(self, agent) {
                return Err(conflict(format!(
                    "{}: it is still working; settle it once it finishes",
                    worker.name
                )));
            }
            let look = settles(self, &entry, settle, alone)
                .await?
                .map_err(refuse)?;
            ready.push((worker.name.clone(), entry.id, look));
        }
        let ids: Vec<_> = ready.iter().map(|(_, id, _)| id.clone()).collect();
        // The words settle these items once; on its own the lead uses none.
        let taken = heard.as_ref().map(|h| h.tick);
        if let Some(tick) = taken {
            take_words(self, &caller.session, tick, settle, &ids)?;
        }
        let give_back = |core: &Core| {
            if let Some(tick) = taken {
                give_back(core, &caller.session, tick, settle, &ids);
            }
        };
        let mut kept = Vec::new();
        for (name, id, look) in ready {
            let protected = look.protected;
            let merged = merged(self, &id, look)
                .await
                .and_then(|m| m.map_err(|why| forbidden(format!("{name}: {why}"))));
            let fingerprint = match merged {
                Ok(fingerprint) => fingerprint,
                Err(e) => {
                    // Parts merged before it only took the project's own
                    // changes, which merged cleanly, as Ovra's keep does.
                    give_back(self);
                    return Err(e);
                }
            };
            kept.push(Ready {
                id,
                fingerprint,
                protected,
            });
        }
        let mut items = Vec::new();
        for Ready {
            id,
            fingerprint,
            protected,
        } in kept
        {
            let words = Some(
                heard
                    .as_ref()
                    .map_or_else(|| review::LEAD_ALONE.to_owned(), |h| h.text.clone()),
            );
            let done = match settle {
                // The person's words, or the level they gave the task, are
                // their yes to its protected files too (2026-12-08).
                Settle::Keep => {
                    let choice = review::Keep {
                        commit: None,
                        fingerprint,
                        include_protected: protected,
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
                    give_back(self);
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
fn words(core: &Core, lead: &SessionId, settle: Settle) -> Result<Heard> {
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
        Some(h) if h.used(settle) => Err(forbidden(
            "the person's latest words settled work this way already; each message of theirs \
             settles the parts one keep call and one discard call name. Ask the person",
        )),
        Some(h) => Ok(h),
    }
}

/// Marks the words `tick` as used for `settle` on items `ids`, unless
/// another call took them first or they settled one of `ids` already.
fn take_words(
    core: &Core,
    lead: &SessionId,
    tick: u64,
    settle: Settle,
    ids: &[crate::protocol::review::ReviewId],
) -> Result<()> {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    match guard.heard.get_mut(lead) {
        Some(h) if h.tick == tick && ids.iter().any(|id| h.taken.contains(id)) => Err(forbidden(
            "the person's latest words settled that work already; ask the person",
        )),
        Some(h) if h.tick == tick && !h.used(settle) => {
            h.mark(settle, true);
            h.taken.extend_from_slice(ids);
            Ok(())
        }
        _ => Err(conflict(
            "the person's words changed or settled work meanwhile; read them again",
        )),
    }
}

fn give_back(
    core: &Core,
    lead: &SessionId,
    tick: u64,
    settle: Settle,
    ids: &[crate::protocol::review::ReviewId],
) {
    if let Some(h) = core.orchestration_state().lock().heard.get_mut(lead)
        && h.tick == tick
    {
        h.mark(settle, false);
        h.taken.retain(|id| !ids.contains(id));
    }
}

/// Why a file the project changed too keeps the item the person's.
const CLASH: &str =
    "files it changed changed in the project too; the person settles that in Review";

/// What a settle that may go on does before Keep or Discard.
struct Look {
    /// The fingerprint a Keep checks.
    fingerprint: Option<String>,
    /// It changes protected files.
    protected: bool,
    /// The project's changes to its files merge cleanly into the part's
    /// copy first.
    merge: bool,
}

/// Whether the lead may settle `entry` as `settle` says, changing nothing:
/// `Ok(Ok(_))` when it may, `Ok(Err(why))` when it stays the person's:
/// blocked files, git hooks or config, or, for a Keep, what holds Ovra's
/// own keep too (`auto_keep`): a check that has not passed on these very
/// files, warnings about weakened tests, files the project changed too
/// that do not merge.
async fn settles(
    core: &Core,
    entry: &review::Entry,
    settle: Settle,
    alone: bool,
) -> Result<std::result::Result<Look, &'static str>> {
    let (files, fingerprint, tree) = review::listed(core, entry, None).await?;
    if !files.iter().any(|f| f.by != ChangedBy::Outside) {
        return Ok(Err("it has no changes of its own"));
    }
    let mut item = review::item(core, entry).await?;
    // Blocked files never land; protected ones do on the person's yes.
    if files.iter().chain(&item.files).any(|f| f.blocked) {
        return Ok(Err(
            "it changes files Ovra never copies into the project; the person decides in Review",
        ));
    }
    let protected = files.iter().chain(&item.files).any(|f| f.protected);
    let git = !item.git_changes.is_empty() || item.git_unchecked;
    if git && !(alone && review::as_the_person(core, entry)) {
        return Ok(Err(
            "it changes git hooks or config; the person decides on those in Review",
        ));
    }
    let look = Look {
        fingerprint,
        protected,
        merge: false,
    };
    // Discarding brings nothing into the project: no check, warning or
    // clash to settle.
    if settle == Settle::Discard {
        return Ok(Ok(look));
    }
    let root = core.root(&entry.project)?;
    let passed = match check::defined(core.fs_service(), &root).await {
        Ok(false) => true,
        Ok(true) => match review::find(core, &entry.id)?.check {
            Some(c) => c.lets_keep(core, entry, tree.as_ref()).await,
            None => false,
        },
        Err(_) => false,
    };
    // The check before Keep, when the project sets one, found nothing in
    // these very files (ADR 0033).
    let passed = passed && super::checker::passed(core, entry, look.fingerprint.as_ref());
    // On its own the lead read the check and warnings itself.
    if !alone
        && (!passed || super::warnings::holding(&super::warnings::of(core, entry).await?).is_some())
    {
        return Ok(Err(
            "it has warnings or a check that has not passed; the person decides in Review",
        ));
    }
    // Where the work lands decides whether the folder matters to it.
    if super::land::wanted(core, entry).await.is_err() {
        return Ok(Err(
            "its pull request cannot be opened now; the person decides in Review",
        ));
    }
    if let Ok(main) = core.worktrees().look(root.clone()).await {
        behind::fill(core, entry, &mut item, &root, &main).await;
    }
    match item.behind.filter(|b| !b.clashes.is_empty()) {
        None => Ok(Ok(look)),
        Some(behind) if behind.merges => Ok(Ok(Look {
            merge: true,
            ..look
        })),
        Some(_) => Ok(Err(CLASH)),
    }
}

/// The fingerprint Keep checks once the project's changes merged into the
/// copy of item `id`, as Ovra's own keep does; only after the lead took
/// the person's words, so a refused call changes nothing.
async fn merged(
    core: &Core,
    id: &crate::protocol::review::ReviewId,
    look: Look,
) -> Result<std::result::Result<Option<String>, &'static str>> {
    if !look.merge {
        return Ok(Ok(look.fingerprint));
    }
    // Held only for what did not merge (the same lines go to the part's
    // agent to combine first), never because the fingerprint stayed: a
    // part that already holds the project's changes is the lead's to keep.
    match behind::merge_for_keep(core, id, look.fingerprint.clone(), look.protected, true).await? {
        behind::ForKeep::Ready(merged) => Ok(Ok(merged)),
        behind::ForKeep::Held(_) => Ok(Err(CLASH)),
    }
}
