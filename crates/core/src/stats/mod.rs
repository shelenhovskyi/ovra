//! `stats.*` (`docs/specs/week-overview.md`): the week in numbers from git
//! and the activity log, and what the last two weeks suggest. Read only,
//! apart from `stats.allow`, which adds a rule the way "Always allow" does
//! (`policy::allow_offered`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::Core;
use crate::protocol::agents::{SandboxReport, SessionId, SessionMode, ToolCall, ToolKind};
use crate::protocol::audit::{
    AuditEntry, AuditEvent, AuditInput, AuditOrder, AuditRange, DecidedBy, MAX_AUDIT_PAGE,
    ReviewAction,
};
use crate::protocol::policy::PolicyRule;
use crate::protocol::projects::ProjectId;
use crate::protocol::stats::{
    ALLOW_MIN, AllowSuggestion, DayCount, FileCount, HEAT_DAYS, LOOK_BACK_DAYS, LookBack, LookNote,
    MAX_ALLOW, MAX_NOTES, MOST_CHANGED, NoteKind, StatsRequest, StatsResponse, Week,
};
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::GitActivity;

const DAY_MS: i64 = 86_400_000;
/// The most activity log entries one answer reads, newest first.
const MAX_ENTRIES: usize = 20_000;
/// The longest note `stats.look_back` returns, in characters.
const MAX_NOTE: usize = 500;
/// The files a discarded review's note names when its task is gone.
const NOTE_FILES: usize = 3;
/// The tool whose commands `stats.look_back` offers to always allow.
const SHELL_TOOL: &str = "Bash";

pub(crate) async fn handle(core: &Core, request: StatsRequest) -> Result<Response, ProtocolError> {
    let now = i64::try_from(crate::agents::now_ms()).unwrap_or(i64::MAX);
    match request {
        StatsRequest::Week {
            project,
            days,
            offset_min,
        } => {
            if days != 7 && days != 30 {
                return Err(bad("a week is 7 or 30 days"));
            }
            // Time zones lie within a day of UTC.
            let offset_min = offset_min.clamp(-24 * 60, 24 * 60);
            let root = core.root(&project)?;
            // A day more, for where the person's first day starts.
            let since = now - (i64::from(HEAT_DAYS) + 1) * DAY_MS;
            let git = core.git_service().activity(root, since / 1000).await;
            let (entries, capped) = entries(core, &project, since, |e| {
                matches!(e, AuditEvent::ReviewDecided { .. })
            })?;
            let mut week = week(
                git.as_ref().unwrap_or(&GitActivity::default()),
                &entries,
                now,
                days,
                offset_min,
            );
            week.no_git = git.is_err();
            week.truncated |= capped;
            Ok(Response::Stats(StatsResponse::Week(week)))
        }
        StatsRequest::Tasks { project } => Ok(Response::Stats(StatsResponse::Tasks(
            crate::orchestration::task_numbers(core, project.as_ref()),
        ))),
        StatsRequest::LookBack { project } => {
            let seen = Seen::read(core, &project, now)?;
            Ok(Response::Stats(StatsResponse::LookBack(
                seen.look_back(core),
            )))
        }
        StatsRequest::Allow { project, command } => {
            let seen = Seen::read(core, &project, now)?;
            let call = shell_call(&command);
            let rule = seen
                .offer(&command)
                .filter(|rule| seen.allowed(rule) >= ALLOW_MIN)
                .ok_or_else(|| bad("this command is not offered to always allow"))?;
            crate::policy::allow_offered(
                core,
                &project,
                SHELL_TOOL,
                &call,
                &seen.root,
                seen.sandbox.as_ref(),
                &rule,
            )?;
            Ok(Response::Ok(crate::protocol::OkResponse::Ok))
        }
    }
}

fn bad(why: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, why)
}

/// The project's activity log entries since `since_ms` whose event `keep`
/// takes, oldest first, and whether the log held more than Ovra reads: it
/// goes through at most [`MAX_ENTRIES`], the newest ones.
fn entries(
    core: &Core,
    project: &ProjectId,
    since_ms: i64,
    keep: impl Fn(&AuditEvent) -> bool,
) -> Result<(Vec<AuditEntry>, bool), ProtocolError> {
    let mut found: Vec<AuditEntry> = Vec::new();
    let mut before = None;
    let mut read = 0;
    let capped = loop {
        if read >= MAX_ENTRIES {
            break true;
        }
        let range = AuditRange {
            after: None,
            before,
            order: AuditOrder::NewestFirst,
            session: None,
        };
        let page = core.audit_log().list(project, range, MAX_AUDIT_PAGE)?;
        read += page.len();
        let full = page.len() == MAX_AUDIT_PAGE;
        before = page.last().map(|e| e.seq);
        let old = page.iter().any(|e| ms(e.at_ms) < since_ms);
        found.extend(
            page.into_iter()
                .filter(|e| ms(e.at_ms) >= since_ms && keep(&e.event)),
        );
        if old || !full {
            break false;
        }
    };
    found.reverse();
    Ok((found, capped))
}

fn ms(at_ms: u64) -> i64 {
    i64::try_from(at_ms).unwrap_or(i64::MAX)
}

/// The day `at_ms` falls on, counted from 1970-01-01, `offset_min` east of UTC.
fn day_of(at_ms: i64, offset_min: i32) -> i64 {
    (at_ms + i64::from(offset_min) * 60_000).div_euclid(DAY_MS)
}

/// A review's last decision, as the week counts it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Kept,
    Discarded,
    Neither,
}

fn outcome(action: ReviewAction) -> Option<Outcome> {
    match action {
        ReviewAction::Approved
        | ReviewAction::AutoKept
        | ReviewAction::PartlyApproved
        | ReviewAction::CoordinatorKept
        | ReviewAction::Taken => Some(Outcome::Kept),
        ReviewAction::Rejected | ReviewAction::CoordinatorDiscarded => Some(Outcome::Discarded),
        ReviewAction::UndoneKeep | ReviewAction::UndoneTake | ReviewAction::UndoneReject => {
            Some(Outcome::Neither)
        }
        // A hunk or a request for changes leaves the review open.
        ReviewAction::HunkDiscarded | ReviewAction::UndoneDiscard | ReviewAction::ChangesAsked => {
            None
        }
    }
}

/// `stats.week` from the commits and log entries (oldest first) of the
/// last [`HEAT_DAYS`] and a day.
fn week(
    git: &GitActivity,
    entries: &[AuditEntry],
    now_ms: i64,
    days: u32,
    offset_min: i32,
) -> Week {
    let today = day_of(now_ms, offset_min);
    let first = today - i64::from(days) + 1;
    let heat_first = today - i64::from(HEAT_DAYS) + 1;
    let mut heat: BTreeMap<i64, u32> = BTreeMap::new();
    let mut out = Week {
        truncated: git.truncated,
        ..Week::default()
    };
    let mut files: BTreeMap<&str, u32> = BTreeMap::new();
    for commit in &git.commits {
        let day = day_of(commit.time.saturating_mul(1000), offset_min);
        if (heat_first..=today).contains(&day) {
            *heat.entry(day).or_default() += 1;
        }
        if !(first..=today).contains(&day) {
            continue;
        }
        out.commits += 1;
        for file in &commit.files {
            *files.entry(file.path.as_str()).or_default() += 1;
            out.added += u64::from(file.added.unwrap_or(0));
            out.removed += u64::from(file.removed.unwrap_or(0));
        }
    }
    out.files = u32::try_from(files.len()).unwrap_or(u32::MAX);
    let mut most: Vec<(&str, u32)> = files.into_iter().collect();
    most.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    out.most_changed = most
        .into_iter()
        .take(MOST_CHANGED)
        .map(|(path, commits)| FileCount {
            path: path.to_owned(),
            commits,
        })
        .collect();
    // Each review's last decision, and the day of it.
    let mut last: HashMap<&str, (Outcome, i64)> = HashMap::new();
    for entry in entries {
        if let AuditEvent::ReviewDecided { review, action, .. } = &entry.event
            && let Some(outcome) = outcome(*action)
        {
            last.insert(&review.0, (outcome, day_of(ms(entry.at_ms), offset_min)));
        }
    }
    for (outcome, day) in last.into_values() {
        let in_range = (first..=today).contains(&day);
        match outcome {
            Outcome::Kept => {
                out.kept += u32::from(in_range);
                if (heat_first..=today).contains(&day) {
                    *heat.entry(day).or_default() += 1;
                }
            }
            Outcome::Discarded => out.discarded += u32::from(in_range),
            Outcome::Neither => {}
        }
    }
    let mut day = if heat.contains_key(&today) {
        today
    } else {
        today - 1
    };
    while heat.contains_key(&day) {
        out.streak += 1;
        day -= 1;
    }
    out.days = heat
        .into_iter()
        .map(|(day, count)| DayCount { day, count })
        .collect();
    out
}

/// A shell call of `command`, as "Always allow" sees an agent's.
fn shell_call(command: &str) -> ToolCall {
    ToolCall {
        kind: ToolKind::Execute,
        command: Some(command.to_owned()),
        ..ToolCall::default()
    }
}

/// What the last [`LOOK_BACK_DAYS`] of one project hold, with what "Always
/// allow" needs to offer rules for them now.
struct Seen {
    project: ProjectId,
    entries: Vec<AuditEntry>,
    root: std::path::PathBuf,
    policy: crate::protocol::policy::Policy,
    /// The sandbox the project's newest working session ran in.
    sandbox: Option<SandboxReport>,
}

impl Seen {
    fn read(core: &Core, project: &ProjectId, now_ms: i64) -> Result<Self, ProtocolError> {
        let since = now_ms - i64::from(LOOK_BACK_DAYS) * DAY_MS;
        // A cut log only makes the look back offer less.
        let (entries, _) = entries(core, project, since, |_| true)?;
        let sandbox = entries
            .iter()
            .rev()
            .find_map(|e| match &e.event {
                AuditEvent::SessionStarted { mode, sandbox, .. }
                    if *mode != SessionMode::Research =>
                {
                    Some(sandbox.clone())
                }
                _ => None,
            })
            .flatten();
        Ok(Self {
            project: project.clone(),
            entries,
            root: core.root(project)?,
            policy: core.project_store().policy(project)?,
            sandbox,
        })
    }

    /// The rule "Always allow" offers for `command` now: none when a
    /// project rule decides it or it would count only with saved answers.
    fn offer(&self, command: &str) -> Option<PolicyRule> {
        offer_for(&self.policy, command, &self.root, self.sandbox.as_ref())
    }

    /// How often the person allowed commands `rule` covers.
    fn allowed(&self, rule: &PolicyRule) -> u32 {
        let mut offers = HashMap::new();
        allowed_commands(&self.entries)
            .filter(|command| {
                let offered = offers
                    .entry(command.clone())
                    .or_insert_with(|| self.offer(command));
                offered.as_ref() == Some(rule)
            })
            .count()
            .try_into()
            .unwrap_or(u32::MAX)
    }

    fn look_back(&self, core: &Core) -> LookBack {
        let titles: HashMap<SessionId, String> = core
            .sessions()
            .list(&self.project)
            .into_iter()
            .map(|s| (s.id, s.title))
            .collect();
        look_back(&self.entries, &titles, |command| self.offer(command))
    }
}

fn offer_for(
    policy: &crate::protocol::policy::Policy,
    command: &str,
    root: &Path,
    sandbox: Option<&SandboxReport>,
) -> Option<PolicyRule> {
    let call = shell_call(command);
    if crate::policy::decide(policy, SHELL_TOOL, &call, root, sandbox).is_some() {
        return None;
    }
    let offered = crate::policy::offer::offer(policy, SHELL_TOOL, &call, root, sandbox);
    if offered.needs_saved_answers {
        return None;
    }
    offered.exact
}

fn by_person(by: &DecidedBy) -> bool {
    matches!(by, DecidedBy::Person | DecidedBy::Phone { .. })
}

/// The shell commands the person allowed by hand, oldest first; inputs the
/// log cut or redacted are left out.
fn allowed_commands(entries: &[AuditEntry]) -> impl Iterator<Item = String> {
    entries.iter().filter_map(|e| match &e.event {
        AuditEvent::ToolDecided {
            tool,
            input: AuditInput::Json { text },
            allowed: true,
            by,
            ..
        } if tool == SHELL_TOOL && by_person(by) => command_of(text),
        _ => None,
    })
}

/// The `command` of a logged shell input, unless the log cut or redacted it.
fn command_of(text: &str) -> Option<String> {
    // Parsed whole: a cut input is no JSON and is left out.
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let command = value.get("command")?.as_str()?.trim();
    (!command.is_empty() && !command.contains(crate::audit::REDACTED)).then(|| command.to_owned())
}

/// `stats.look_back` from the entries of the last [`LOOK_BACK_DAYS`],
/// oldest first; `titles` names sessions, `offer` gives the rule "Always
/// allow" would add for a command now.
fn look_back(
    entries: &[AuditEntry],
    titles: &HashMap<SessionId, String>,
    offer: impl Fn(&str) -> Option<PolicyRule>,
) -> LookBack {
    // By the rule offered: how often, and the newest command it covers.
    let mut offers: HashMap<String, Option<PolicyRule>> = HashMap::new();
    let mut groups: Vec<(PolicyRule, u32, String)> = Vec::new();
    for command in allowed_commands(entries) {
        let offered = offers
            .entry(command.clone())
            .or_insert_with(|| offer(&command));
        let Some(rule) = offered else {
            continue;
        };
        match groups.iter_mut().find(|(r, ..)| r == rule) {
            Some(group) => {
                group.1 += 1;
                group.2 = command;
            }
            None => groups.push((rule.clone(), 1, command)),
        }
    }
    groups.retain(|(_, times, _)| *times >= ALLOW_MIN);
    // Most allowed first; a stable sort keeps the earlier one first in a tie.
    groups.sort_by_key(|g| std::cmp::Reverse(g.1));
    let allow = groups
        .into_iter()
        .take(MAX_ALLOW)
        .map(|(rule, times, command)| AllowSuggestion {
            command,
            times,
            rule,
        })
        .collect();
    let notes = entries
        .iter()
        .rev()
        .filter_map(|e| note(e, titles))
        .take(MAX_NOTES)
        .collect();
    LookBack { allow, notes }
}

fn note(entry: &AuditEntry, titles: &HashMap<SessionId, String>) -> Option<LookNote> {
    let (kind, text) = match &entry.event {
        AuditEvent::ReviewDecided {
            action: ReviewAction::ChangesAsked,
            note: Some(note),
            ..
        } => (NoteKind::Changes, note.clone()),
        AuditEvent::ToolDecided {
            tool,
            input,
            allowed: false,
            by,
            note: Some(note),
            ..
        } if by_person(by) => {
            let what = match input {
                AuditInput::Json { text } if tool == SHELL_TOOL => {
                    command_of(text).map_or_else(|| tool.clone(), |c| format!("{tool} `{c}`"))
                }
                AuditInput::File { path, .. } => format!("{tool} {path}"),
                AuditInput::Json { .. } => tool.clone(),
            };
            (NoteKind::Denied, format!("{what}: {note}"))
        }
        AuditEvent::ReviewDecided {
            action: ReviewAction::Rejected,
            files,
            ..
        } => {
            let title = entry.session.as_ref().and_then(|s| titles.get(s));
            let text = match title {
                Some(title) => title.clone(),
                None => {
                    let named: BTreeSet<&str> =
                        files.iter().take(NOTE_FILES).map(String::as_str).collect();
                    format!(
                        "Changes to {}",
                        named.into_iter().collect::<Vec<_>>().join(", ")
                    )
                }
            };
            (NoteKind::Discarded, text)
        }
        _ => return None,
    };
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(LookNote {
        kind,
        text: text.chars().take(MAX_NOTE).collect(),
    })
}

#[cfg(test)]
mod tests;
