//! Each task's numbers (`stats.tasks`, `docs/specs/task-numbers.md`): what
//! it spent and how it went, refreshed whenever its lead ends a turn and
//! kept after its sessions are forgotten, as the baseline that changes to
//! how tasks run are measured against. Keep and Discard are in the
//! activity log already, by session.

use std::collections::BTreeMap;

use super::tasks::Entry;
use crate::Core;
use crate::protocol::agents::{AgentMessage, MessageFrom, SessionId};
use crate::protocol::orchestration::TaskId;
use crate::protocol::projects::ProjectId;
use crate::protocol::stats::TaskNumbers;

/// Tasks whose numbers are kept; the oldest go first.
const KEPT: usize = 2_000;

/// How a task's note to its lead about one of its agents begins
/// ([`super::tasks::tell_coordinator`]).
const AGENT_NOTE: &str = "Ovra: Worker ";

/// Counts `session`'s task afresh, when it leads one.
pub(super) fn refresh(core: &Core, session: &SessionId) {
    let Some(task) = super::tasks::of_session(core, session) else {
        return;
    };
    let Ok(entry) = super::tasks::find(core, &task) else {
        return;
    };
    let numbers = count(core, &entry);
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    if state.numbers.get(&task) == Some(&numbers) {
        return;
    }
    state.numbers.insert(task, numbers);
    trim(&mut state.numbers);
    orchestration.save(&state);
}

/// Every task's numbers, of `project` or of all, oldest first; the tasks
/// still kept are counted afresh.
pub(crate) fn list(core: &Core, project: Option<&ProjectId>) -> Vec<TaskNumbers> {
    let leads: Vec<SessionId> = {
        let state = core.orchestration_state();
        let state = state.lock();
        state
            .tasks
            .iter()
            .filter_map(|t| t.sessions().next().cloned())
            .collect()
    };
    for lead in &leads {
        refresh(core, lead);
    }
    let state = core.orchestration_state();
    let state = state.lock();
    let mut all: Vec<TaskNumbers> = state
        .numbers
        .values()
        .filter(|n| project.is_none_or(|p| &n.project == p))
        .cloned()
        .collect();
    all.sort_by_key(|n| n.started_ms);
    all
}

fn trim(numbers: &mut BTreeMap<TaskId, TaskNumbers>) {
    while numbers.len() > KEPT {
        let Some(oldest) = numbers
            .values()
            .min_by_key(|n| n.started_ms)
            .map(|n| n.task.clone())
        else {
            return;
        };
        numbers.remove(&oldest);
    }
}

fn count(core: &Core, entry: &Entry) -> TaskNumbers {
    let lead = (!entry.solo).then_some(&entry.coordinator);
    let mut n = TaskNumbers {
        task: entry.id.clone(),
        project: entry.project.clone(),
        title: String::new(),
        solo: entry.solo,
        model: None,
        sessions: entry.sessions().cloned().collect(),
        started_ms: 0,
        last_ms: 0,
        busy_ms: 0,
        agents: u32::try_from(entry.workers.len()).unwrap_or(u32::MAX),
        turns: 0,
        tokens_in: 0,
        tokens_out: 0,
        helper_tokens: 0,
        cost_micro_usd: 0,
        handoffs_down: 0,
        handoffs_up: 0,
        rework: 0,
        person_messages: 0,
    };
    for (i, id) in entry.sessions().enumerate() {
        let Ok((info, messages)) = core.sessions().find(id, |s| (s.info(), s.all_messages()))
        else {
            continue;
        };
        if i == 0 {
            n.title = info.title.clone();
            n.model = info
                .model
                .and_then(|m| serde_json::to_value(m).ok())
                .and_then(|v| v.as_str().map(str::to_owned));
        }
        let usage = &info.usage;
        n.tokens_in += usage.input_tokens;
        n.tokens_out += usage.output_tokens;
        n.helper_tokens += usage.helper_tokens;
        n.cost_micro_usd += usage.cost_micro_usd.unwrap_or(0);
        let w = walk(&messages);
        n.turns += w.turns;
        n.person_messages += w.from_person;
        // The agent says how long its turns ran; older ones only show when
        // their messages came.
        n.busy_ms += if usage.busy_ms > 0 {
            usage.busy_ms
        } else {
            w.busy_ms
        };
        if Some(id) == lead {
            n.handoffs_up += w.agent_notes;
        } else {
            n.handoffs_down += w.from_lead;
            n.rework += w.later_by_lead + if lead.is_none() { w.later_by_person } else { 0 };
        }
        let first = [info.started_ms, w.first_ms.filter(|t| *t > 0)];
        let last = [info.active_ms, w.last_ms.filter(|t| *t > 0)];
        if let Some(start) = first.into_iter().flatten().min() {
            n.started_ms = if n.started_ms == 0 {
                start
            } else {
                n.started_ms.min(start)
            };
        }
        if let Some(end) = last.into_iter().flatten().max() {
            n.last_ms = n.last_ms.max(end);
        }
    }
    n
}

/// What one session's transcript shows.
#[derive(Debug, Default, PartialEq, Eq)]
struct Walk {
    turns: u32,
    busy_ms: u64,
    first_ms: Option<u64>,
    last_ms: Option<u64>,
    from_person: u32,
    from_lead: u32,
    agent_notes: u32,
    /// Turns the person or the lead started after the first one ended.
    later_by_person: u32,
    later_by_lead: u32,
}

fn walk(messages: &[AgentMessage]) -> Walk {
    let mut w = Walk::default();
    let mut in_user = false;
    let mut ended_once = false;
    let mut turn: Option<(u64, u64)> = None;
    let close = |w: &mut Walk, turn: &mut Option<(u64, u64)>| {
        if let Some((start, last)) = turn.take() {
            w.busy_ms += last.saturating_sub(start);
        }
    };
    for m in messages {
        let at = match m {
            AgentMessage::UserText { at_ms, .. } | AgentMessage::AssistantText { at_ms, .. } => {
                *at_ms
            }
            _ => None,
        };
        if let Some(at) = at {
            w.first_ms.get_or_insert(at);
            w.last_ms = Some(w.last_ms.map_or(at, |l| l.max(at)));
        }
        if let AgentMessage::UserText { text, from, .. } = m {
            match from {
                MessageFrom::Person => w.from_person += 1,
                MessageFrom::Coordinator => w.from_lead += 1,
                MessageFrom::Ovra if text.starts_with(AGENT_NOTE) => w.agent_notes += 1,
                _ => {}
            }
            if !in_user {
                w.turns += 1;
                close(&mut w, &mut turn);
                turn = at.map(|a| (a, a));
                if ended_once {
                    match from {
                        MessageFrom::Person => w.later_by_person += 1,
                        MessageFrom::Coordinator => w.later_by_lead += 1,
                        _ => {}
                    }
                }
            }
            in_user = true;
            continue;
        }
        in_user = false;
        if let (Some(at), Some((_, last))) = (at, turn.as_mut()) {
            *last = (*last).max(at);
        }
        if matches!(m, AgentMessage::TurnEnd { .. }) {
            ended_once = true;
            close(&mut w, &mut turn);
        }
    }
    close(&mut w, &mut turn);
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::agents::TurnUsage;

    fn user(text: &str, from: MessageFrom, at: u64) -> AgentMessage {
        AgentMessage::UserText {
            text: text.into(),
            from,
            at_ms: Some(at),
        }
    }

    fn said(at: u64) -> AgentMessage {
        AgentMessage::AssistantText {
            text: "ok".into(),
            parent: None,
            at_ms: Some(at),
        }
    }

    fn end() -> AgentMessage {
        AgentMessage::TurnEnd {
            usage: TurnUsage::default(),
            point: None,
        }
    }

    #[test]
    fn an_agent_sent_back_for_more_counts_as_rework_and_its_turns_as_busy_time() {
        let w = walk(&[
            user("Do the styles", MessageFrom::Coordinator, 1_000),
            said(5_000),
            end(),
            user("the button is still red", MessageFrom::Coordinator, 12_000),
            user("Ovra: a note", MessageFrom::Ovra, 12_000),
            said(19_000),
            end(),
        ]);
        assert_eq!(
            w,
            Walk {
                turns: 2,
                busy_ms: 11_000,
                first_ms: Some(1_000),
                last_ms: Some(19_000),
                from_person: 0,
                from_lead: 2,
                agent_notes: 0,
                later_by_person: 0,
                later_by_lead: 1,
            }
        );
    }

    #[test]
    fn the_lead_hears_of_its_agents_and_the_person_steps_in() {
        let w = walk(&[
            user("Fix the login page", MessageFrom::Person, 0),
            said(60),
            end(),
            user(
                "Ovra: Worker a asked for review.\nagent_id is a.",
                MessageFrom::Ovra,
                100,
            ),
            user("also check mobile", MessageFrom::Person, 100),
            said(220),
            end(),
        ]);
        assert_eq!(
            (w.turns, w.agent_notes, w.from_person, w.later_by_person),
            (2, 1, 2, 0)
        );
        assert_eq!(w.busy_ms, 180);
    }

    #[test]
    fn the_oldest_numbers_go_past_the_limit() {
        let one = |i: u64| TaskNumbers {
            task: TaskId(format!("t{i}")),
            project: ProjectId("p".into()),
            title: String::new(),
            solo: true,
            model: None,
            sessions: Vec::new(),
            started_ms: i,
            last_ms: i,
            busy_ms: 0,
            agents: 1,
            turns: 0,
            tokens_in: 0,
            tokens_out: 0,
            helper_tokens: 0,
            cost_micro_usd: 0,
            handoffs_down: 0,
            handoffs_up: 0,
            rework: 0,
            person_messages: 0,
        };
        let mut numbers: BTreeMap<TaskId, TaskNumbers> = (0..=KEPT as u64)
            .map(|i| (TaskId(format!("t{i}")), one(i)))
            .collect();
        trim(&mut numbers);
        assert_eq!(numbers.len(), KEPT);
        assert!(!numbers.contains_key(&TaskId("t0".into())));
    }
}
