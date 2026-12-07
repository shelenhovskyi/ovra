//! One log for a task (`docs/specs/logs.md`): the lines its servers, page
//! consoles, long runs, simulators and containers write, numbered in the
//! order Ovra got them, kept per session in a ring.
//!
//! A source joins with [`Logs::add`] and then either pushes its lines
//! ([`Logs::push`]) or hands over a [`Pull`] that the log asks for new
//! lines right before anyone reads (a page's console, a run's log file).
//! Other areas plug in here: the simulator, containers, extensions.

mod containers;
pub(crate) mod sources;
#[cfg(test)]
mod tests;
mod tool;

use std::collections::{BTreeMap, VecDeque};
use std::fmt::Debug;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::logs::{
    LogEntry, LogLevel, LogQuery, LogSource, LogSourceKind, LogsPage, LogsRequest, LogsResponse,
};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError, Response};

type Result<T> = std::result::Result<T, ProtocolError>;

/// Text kept per session (or per project, for its own sources); small in
/// tests, so filling a ring is cheap.
#[cfg(not(test))]
const MAX_RING_BYTES: usize = 4 << 20;
#[cfg(test)]
const MAX_RING_BYTES: usize = 64 << 10;
/// Text kept in all; past it the least recently written ring loses lines.
const MAX_BYTES: usize = 48 << 20;
/// What a line takes besides its text and source id.
const ENTRY_BYTES: usize = 64;
/// A longer line is cut, so one line cannot push out all others.
const MAX_LINE_BYTES: usize = 16 * 1024;
/// Most lines one page holds, and how many without a `limit`.
pub(crate) const MAX_PAGE: usize = 500;
pub(crate) const DEFAULT_PAGE: usize = 100;

/// A source's new lines, asked for right before the log is read. Each keeps
/// its own place in what it reads, so it hands over a line once.
pub(crate) trait Pull: Send + Sync + Debug {
    /// Lines written since the last call; `None` as the level lets the log
    /// guess it from the text.
    fn pull(&self, core: &Core) -> Vec<(Option<LogLevel>, String)>;
}

/// A source as it joins.
#[derive(Debug, Clone)]
pub(crate) struct NewSource {
    pub(crate) project: ProjectId,
    /// The session whose work it is; `None` for the project's own.
    pub(crate) session: Option<SessionId>,
    pub(crate) kind: LogSourceKind,
    /// Unique among sources of `kind`, such as a server's id.
    pub(crate) key: String,
    pub(crate) label: String,
}

impl NewSource {
    fn id(&self) -> String {
        let kind = match self.kind {
            LogSourceKind::Server => "server",
            LogSourceKind::Browser => "browser",
            LogSourceKind::Run => "run",
            LogSourceKind::Device => "device",
            LogSourceKind::Container => "container",
            LogSourceKind::Trace => "trace",
            LogSourceKind::Extension => "ext",
        };
        format!("{kind}:{}", self.key)
    }
}

type Owner = (ProjectId, Option<SessionId>);

#[derive(Debug)]
struct Source {
    info: LogSource,
    project: ProjectId,
    pull: Option<Arc<dyn Pull>>,
}

#[derive(Debug, Default)]
struct Ring {
    lines: VecDeque<LogEntry>,
    bytes: usize,
}

#[derive(Debug, Default)]
struct Inner {
    last: u64,
    sources: Vec<Source>,
    rings: BTreeMap<Owner, Ring>,
    bytes: usize,
    /// Lines kept per source; an ended source goes with its last line.
    kept: BTreeMap<String, usize>,
}

#[derive(Debug, Default)]
pub(crate) struct Logs {
    inner: Mutex<Inner>,
    /// Woken by every new line, for readers that wait.
    added: tokio::sync::Notify,
    /// Projects whose containers are watched, or were refused.
    containers: Mutex<BTreeMap<ProjectId, containers::Watch>>,
}

impl Logs {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a source, or takes one of the same kind and key back up (a
    /// restarted server): its lines stay. Answers its id.
    pub(crate) fn add(&self, source: NewSource, pull: Option<Arc<dyn Pull>>) -> String {
        let id = source.id();
        let mut inner = self.lock();
        let info = LogSource {
            id: id.clone(),
            kind: source.kind,
            label: source.label,
            session: source.session,
            ended: false,
        };
        match inner.sources.iter_mut().find(|s| s.info.id == id) {
            // A live source keeps its place in what it pulls (a page whose
            // title changed); one that ended starts anew.
            Some(known) => {
                if known.info.ended || known.pull.is_none() {
                    known.pull = pull;
                }
                known.info = info;
            }
            None => inner.sources.push(Source {
                info,
                project: source.project,
                pull,
            }),
        }
        id
    }

    /// Adds `text`'s lines to source `id`, each of `level` or, without one,
    /// of the level its words say. Nothing for an unknown source.
    pub(crate) fn push(&self, id: &str, level: Option<LogLevel>, text: &str) {
        let added = {
            let mut inner = self.lock();
            let mut added = false;
            for line in text.lines() {
                added |= inner.append(id, level, line);
            }
            added
        };
        if added {
            self.added.notify_waiters();
        }
    }

    /// Source `id` writes no more; its lines stay. A pulled one keeps its
    /// pull until the next read takes what it wrote last.
    pub(crate) fn end(&self, id: &str) {
        let mut inner = self.lock();
        if let Some(source) = inner.sources.iter_mut().find(|s| s.info.id == id) {
            source.info.ended = true;
        }
        Self::tidy(&mut inner);
    }

    /// Drops ended sources that have no line left and nothing to pull.
    fn tidy(inner: &mut Inner) {
        let kept = std::mem::take(&mut inner.kept);
        inner
            .sources
            .retain(|s| !s.info.ended || s.pull.is_some() || kept.contains_key(&s.info.id));
        inner.kept = kept;
    }

    /// Asks the pulled sources of `owners` for their new lines.
    fn pull(&self, core: &Core, owners: &Owners) {
        let pulls: Vec<(String, Arc<dyn Pull>)> = self
            .lock()
            .sources
            .iter()
            .filter(|s| owners.has(&s.project, s.info.session.as_ref()))
            .filter_map(|s| Some((s.info.id.clone(), s.pull.clone()?)))
            .collect();
        self.take(core, pulls);
    }

    /// Asks source `id`, if pulled, for its new lines.
    pub(crate) fn pull_source(&self, core: &Core, id: &str) {
        let pull = self
            .lock()
            .sources
            .iter()
            .find(|s| s.info.id == id)
            .and_then(|s| s.pull.clone());
        if let Some(pull) = pull {
            self.take(core, vec![(id.to_owned(), pull)]);
        }
    }

    fn take(&self, core: &Core, pulls: Vec<(String, Arc<dyn Pull>)>) {
        for (id, pull) in pulls {
            for (level, text) in pull.pull(core) {
                self.push(&id, level, &text);
            }
            let mut inner = self.lock();
            if let Some(source) = inner.sources.iter_mut().find(|s| s.info.id == id)
                && source.info.ended
            {
                source.pull = None;
            }
            Self::tidy(&mut inner);
        }
    }

    /// A page of `owners`' lines as `query` asks.
    fn page(&self, owners: &Owners, query: &LogQuery) -> LogsPage {
        let inner = self.lock();
        let limit = query.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);
        let grep = query
            .grep
            .as_deref()
            .filter(|g| !g.is_empty())
            .map(str::to_lowercase);
        let matches = |e: &LogEntry| {
            query.source.as_ref().is_none_or(|s| &e.source == s)
                && query.level.is_none_or(|l| e.level >= l)
                && grep
                    .as_ref()
                    .is_none_or(|g| e.text.to_lowercase().contains(g))
        };
        let mut lines: Vec<&LogEntry> = inner
            .rings
            .iter()
            .filter(|((project, session), _)| owners.has(project, session.as_ref()))
            .flat_map(|(_, ring)| ring.lines.iter())
            .filter(|e| query.since.is_none_or(|since| e.n > since))
            .filter(|e| matches(e))
            .collect();
        lines.sort_unstable_by_key(|e| e.n);
        let mut next = inner.last;
        let entries: Vec<LogEntry> = match query.since {
            Some(_) if lines.len() > limit => {
                lines.truncate(limit);
                next = lines.last().map_or(next, |e| e.n);
                lines.into_iter().cloned().collect()
            }
            Some(_) => lines.into_iter().cloned().collect(),
            None => lines[lines.len().saturating_sub(limit)..]
                .iter()
                .map(|e| (*e).clone())
                .collect(),
        };
        // Live sources, and ended ones that still have lines here.
        let sources = inner
            .sources
            .iter()
            .filter(|s| owners.has(&s.project, s.info.session.as_ref()))
            .filter(|s| !s.info.ended || inner.kept.contains_key(&s.info.id))
            .map(|s| s.info.clone())
            .collect();
        LogsPage {
            sources,
            entries,
            next,
        }
    }
}

impl Inner {
    fn append(&mut self, id: &str, level: Option<LogLevel>, line: &str) -> bool {
        let Some(source) = self.sources.iter().find(|s| s.info.id == id) else {
            return false;
        };
        let text = clean(line);
        if text.trim().is_empty() {
            return false;
        }
        let owner = (source.project.clone(), source.info.session.clone());
        self.last += 1;
        let entry = LogEntry {
            n: self.last,
            source: id.to_owned(),
            at_ms: crate::agents::now_ms(),
            level: level.unwrap_or_else(|| guess_level(&text)),
            text,
        };
        let size = cost(&entry);
        *self.kept.entry(entry.source.clone()).or_default() += 1;
        let mut dropped = Vec::new();
        let ring = self.rings.entry(owner).or_default();
        ring.bytes += size;
        ring.lines.push_back(entry);
        self.bytes += size;
        while ring.bytes > MAX_RING_BYTES {
            let Some(old) = ring.lines.pop_front() else {
                break;
            };
            ring.bytes -= cost(&old);
            self.bytes -= cost(&old);
            dropped.push(old.source);
        }
        while self.bytes > MAX_BYTES {
            // The ring whose newest line is oldest gives up its oldest.
            let Some(ring) = self
                .rings
                .values_mut()
                .filter(|r| !r.lines.is_empty())
                .min_by_key(|r| r.lines.back().map_or(0, |e| e.n))
            else {
                break;
            };
            let Some(old) = ring.lines.pop_front() else {
                break;
            };
            ring.bytes -= cost(&old);
            self.bytes -= cost(&old);
            dropped.push(old.source);
        }
        for source in dropped {
            self.forget_line(&source);
        }
        true
    }
}

impl Inner {
    /// A line of `source` left the log; an ended source with none left
    /// goes from the list.
    fn forget_line(&mut self, source: &str) {
        let left = match self.kept.get_mut(source) {
            Some(n) => {
                *n = n.saturating_sub(1);
                *n
            }
            None => return,
        };
        if left == 0 {
            self.kept.remove(source);
            // One still to be asked for its last lines stays.
            self.sources
                .retain(|s| s.info.id != source || !s.info.ended || s.pull.is_some());
        }
    }
}

/// What a kept line takes: its text, its source's id and the rest of the
/// entry, so many short lines count for what they hold.
fn cost(entry: &LogEntry) -> usize {
    entry.text.len() + entry.source.len() + ENTRY_BYTES
}

/// Whose lines a reader sees: some sessions of a project, and maybe the
/// project's own.
#[derive(Debug)]
pub(crate) struct Owners {
    project: ProjectId,
    /// `None`: all of the project's.
    sessions: Option<Vec<SessionId>>,
    /// With `sessions`: the project's own sources too.
    own: bool,
}

impl Owners {
    /// Everything of `project`, for tests that have no core.
    #[cfg(test)]
    pub(crate) fn all_of(project: &ProjectId) -> Self {
        Self {
            project: project.clone(),
            sessions: None,
            own: true,
        }
    }

    pub(crate) fn has(&self, project: &ProjectId, session: Option<&SessionId>) -> bool {
        if project != &self.project {
            return false;
        }
        match (&self.sessions, session) {
            (None, _) => true,
            (Some(_), None) => self.own,
            (Some(sessions), Some(s)) => sessions.contains(s),
        }
    }
}

/// The owners of everything in `project`.
pub(crate) fn project_owners(core: &Core, project: &ProjectId) -> Result<Owners> {
    core.root(project)?;
    Ok(Owners {
        project: project.clone(),
        sessions: None,
        own: true,
    })
}

/// The owners of `session`'s task: its sessions, and the project's own
/// sources when one of them works in the main checkout (where the
/// project's own servers run).
pub(crate) fn task_owners(core: &Core, project: &ProjectId, session: &SessionId) -> Result<Owners> {
    let found = core
        .sessions()
        .find(session, |s| s.info().project.clone())?;
    if &found != project {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("session {} not found", session.0),
        ));
    }
    let sessions = crate::orchestration::with_task_sessions(core, session, <[SessionId]>::to_vec);
    let own = sessions.iter().any(|s| {
        core.sessions()
            .find(s, |s| s.info().mode != SessionMode::Isolated)
            .unwrap_or(false)
    });
    Ok(Owners {
        project: project.clone(),
        sessions: Some(sessions),
        own,
    })
}

/// Whose lines an agent reads: a task's lead the whole task's (as
/// `task_owners`), any other session its own, and the project's own
/// sources only when it works in the main checkout itself, as with
/// `server_logs` and `browser_console`.
fn agent_owners(core: &Core, project: &ProjectId, session: &SessionId) -> Result<Owners> {
    if crate::orchestration::leads_a_task(core, session) {
        return task_owners(core, project, session);
    }
    let (found, mode) = core
        .sessions()
        .find(session, |s| (s.info().project.clone(), s.info().mode))?;
    if &found != project {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("session {} not found", session.0),
        ));
    }
    Ok(Owners {
        project: project.clone(),
        sessions: Some(vec![session.clone()]),
        own: mode != SessionMode::Isolated,
    })
}

impl Core {
    /// The lines `session` (an agent) may read, after asking the pulled
    /// sources for theirs.
    pub(crate) fn agent_logs_page(
        &self,
        project: &ProjectId,
        session: &SessionId,
        query: &LogQuery,
    ) -> Result<LogsPage> {
        let owners = agent_owners(self, project, session)?;
        if owners.own {
            containers::watch(self, project);
        }
        self.logs().pull(self, &owners);
        Ok(self.logs().page(&owners, query))
    }

    /// The lines of `session`'s task, or of the whole project without one,
    /// after asking the pulled sources for theirs.
    pub(crate) fn logs_page(
        &self,
        project: &ProjectId,
        session: Option<&SessionId>,
        query: &LogQuery,
    ) -> Result<LogsPage> {
        let owners = match session {
            // The person reads the project's own lines on the Coordinator
            // page alone, so a task's never mix in what it did not start.
            Some(session) => Owners {
                own: false,
                ..task_owners(self, project, session)?
            },
            None => project_owners(self, project)?,
        };
        if owners.own {
            containers::watch(self, project);
        }
        self.logs().pull(self, &owners);
        Ok(self.logs().page(&owners, query))
    }
}

pub(crate) fn handle(core: &Core, request: LogsRequest) -> Result<Response> {
    match request {
        LogsRequest::Read {
            project,
            session,
            query,
        } => core
            .logs_page(&project, session.as_ref(), &query)
            .map(|page| Response::Logs(LogsResponse::Page(page))),
    }
}

/// `line` without terminal escapes, control or text-hiding characters, cut
/// to [`MAX_LINE_BYTES`].
fn clean(line: &str) -> String {
    let mut text: String = crate::servers::strip_ansi(line)
        .chars()
        .filter(|c| *c == '\t' || !crate::untrusted::hides_text(*c))
        .collect();
    if text.len() > MAX_LINE_BYTES {
        let mut cut = MAX_LINE_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
    }
    text
}

/// The level a line's own words give: what tools print before an error or
/// a warning, never a word inside a sentence ("0 errors").
pub(crate) fn guess_level(text: &str) -> LogLevel {
    const ERRORS: [&str; 9] = [
        "error:",
        "error[",
        "[error]",
        "panicked at",
        "traceback (most recent call last)",
        "uncaught ",
        "unhandled ",
        "fatal:",
        "exception:",
    ];
    const WARNINGS: [&str; 3] = ["warning:", "warn:", "[warn"];
    let head: String = text.trim_start().chars().take(200).collect();
    let lower = head.to_lowercase();
    let first = lower
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .unwrap_or("");
    if head.contains("ERROR")
        || head.contains("FATAL")
        || matches!(first, "error" | "fatal")
        || ERRORS.iter().any(|m| lower.contains(m))
    {
        LogLevel::Error
    } else if head.contains("WARN")
        || matches!(first, "warn" | "warning")
        || WARNINGS.iter().any(|m| lower.contains(m))
    {
        LogLevel::Warning
    } else if head.contains("DEBUG") || matches!(first, "debug" | "trace") {
        LogLevel::Debug
    } else {
        LogLevel::Info
    }
}
