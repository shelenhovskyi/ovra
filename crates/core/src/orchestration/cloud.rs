//! Parts in Claude's cloud (ADR 0035, `docs/specs/cloud-parts.md`). A
//! part whose template runs `claude_cloud` gets its own copy as every part
//! does; Ovra pushes the copy's base to `origin` on the copy's branch, the
//! person's `claude --cloud` starts a session there, and a watcher brings
//! the session's work back from the `claude/…` branch it pushes, found by
//! the session id in its commits. A commit trailer ends the part's turn.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;

use crate::Core;
use crate::agents::AgentHost;
use crate::path::RelPath;
use crate::protocol::agents::{AgentMessage, AgentStatus, SessionId, TurnUsage};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{AgentSpec, CloudSend, CloudStart, Result, RunningAgent};

/// The branches cloud sessions push.
const BRANCHES: &str = "claude/";
const REMOTE: &str = "origin";
/// How long the watcher waits between looks: soon after a start or a
/// message, then less often; it gives up after [`GIVE_UP`].
const FIRST: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(120);
const SLOW: Duration = Duration::from_secs(300);
const SLOW_AFTER: Duration = Duration::from_secs(30 * 60);
const GIVE_UP: Duration = Duration::from_secs(12 * 60 * 60);
/// Unknown branches a look fetches at most, to find the session's.
const MAX_CANDIDATES: usize = 30;
/// The longest question Ovra passes on from a commit message.
const MAX_QUESTION: usize = 4_000;

/// What the cloud session is asked to do on top of its part's prompt.
const NOTE: &str = "<ovra-note>\nYou are one part of a larger task, working in a cloud session. \
Commit your work and push it. End the message of your last commit with one line: \
`Ovra-Part: done` when the part is finished, or `Ovra-Part: question` when you need an answer \
first, with the question in that commit's message above the line. Then stop: answers come as \
new messages.\n</ovra-note>";

/// What the cloud session's last commit says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Said {
    Done,
    /// The question, from the message above the trailer.
    Question(String),
    /// No trailer: it is still working.
    Working,
}

/// Whether `message` is a commit of cloud session `id`.
pub(super) fn of_session(message: &str, id: &str) -> bool {
    let want = format!("https://claude.ai/code/{id}");
    message.lines().any(|line| {
        line.trim()
            .strip_prefix("Claude-Session:")
            .is_some_and(|url| url.trim() == want)
    })
}

/// What the trailer of `message` says.
pub(super) fn said(message: &str) -> Said {
    let mut lines: Vec<&str> = message.lines().collect();
    let Some(at) = lines
        .iter()
        .rposition(|l| l.trim().starts_with("Ovra-Part:"))
    else {
        return Said::Working;
    };
    let value = lines[at].trim()["Ovra-Part:".len()..]
        .trim()
        .to_ascii_lowercase();
    lines.truncate(at);
    match value.as_str() {
        "done" => Said::Done,
        "question" => {
            // The question is the message without its title and trailers.
            let body: Vec<&str> = lines
                .iter()
                .skip(1)
                .copied()
                .filter(|l| !is_trailer(l))
                .collect();
            let text = body.join("\n").trim().to_owned();
            let text = if text.is_empty() {
                lines.first().copied().unwrap_or_default().trim().to_owned()
            } else {
                text
            };
            Said::Question(text.chars().take(MAX_QUESTION).collect())
        }
        _ => Said::Working,
    }
}

fn is_trailer(line: &str) -> bool {
    let line = line.trim();
    ["Co-Authored-By:", "Claude-Session:", "Signed-off-by:"]
        .iter()
        .any(|t| line.starts_with(t))
}

/// A running cloud part, as the sessions hold it.
#[derive(Debug)]
struct CloudPart {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    core: crate::core::WeakCore,
    host: AgentHost,
    cwd: PathBuf,
    executable: Option<PathBuf>,
    config_dir: Option<PathBuf>,
    /// The session's id once `claude --cloud` printed it.
    id: Mutex<Option<String>>,
    /// Messages that came before the id.
    waiting: Mutex<Vec<String>>,
    /// A message went in: look again soon.
    wake: Notify,
    stopped: AtomicBool,
}

/// Starts a cloud part for `spec`, a worker's session in its own copy.
pub(crate) fn start(
    core: &Core,
    mut spec: AgentSpec,
    host: AgentHost,
) -> Result<Box<dyn RunningAgent>> {
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|_| ProtocolError::new(ErrorCode::Unavailable, "cloud parts need a runtime"))?;
    let shared = Arc::new(Shared {
        core: core.downgrade(),
        host,
        cwd: spec.cwd.clone(),
        executable: spec.executable.clone(),
        config_dir: spec.config_dir.clone(),
        id: Mutex::new(None),
        waiting: Mutex::new(Vec::new()),
        wake: Notify::new(),
        stopped: AtomicBool::new(false),
    });
    let resume = spec.resume.take();
    spec.prompt = format!("{}\n\n{NOTE}", spec.prompt);
    let (core, run) = (core.downgrade(), shared.clone());
    runtime.spawn(async move {
        let Some(core) = core.upgrade() else {
            return;
        };
        if let Err(err) = run_part(&core, &run, spec, resume).await {
            run.host.status(AgentStatus::Failed {
                message: err.message,
            });
        }
    });
    Ok(Box::new(CloudPart { shared }))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The project, branch and base snapshot of a part of a task with a lead;
/// never a solo task's one worker (ADR 0035).
fn part_of(core: &Core, session: &SessionId) -> Option<(ProjectId, String, String)> {
    let guard = core.orchestration_state().lock();
    guard.tasks.iter().filter(|t| !t.solo).find_map(|t| {
        let worker = t.workers.iter().find(|w| &w.session == session)?;
        let prep = t.prep.iter().find(|p| &p.session == session)?;
        Some((
            t.project.clone(),
            worker.branch.clone(),
            prep.base().to_owned(),
        ))
    })
}

/// Refused unless the project's switch is on and its `origin` is still on
/// github.com: the switch may have gone off since the part was planned.
async fn may_leave(core: &Core, project: &ProjectId, cwd: PathBuf) -> Result<()> {
    let on = core
        .project_store()
        .agent_settings()?
        .cloud
        .contains(project);
    if !on {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "parts in the cloud are off for this project",
        ));
    }
    crate::team::on_github(core, cwd).await
}

async fn run_part(
    core: &Core,
    part: &Shared,
    spec: AgentSpec,
    resume: Option<String>,
) -> Result<()> {
    let session = part.host.session().clone();
    part.host.status(AgentStatus::Working);
    let (project, branch, base) = part_of(core, &session).ok_or_else(|| {
        ProtocolError::new(
            ErrorCode::NotFound,
            "a cloud part runs only as a task's part",
        )
    })?;
    may_leave(core, &project, part.cwd.clone()).await?;
    let forge = core.forge();
    // Branches already there are not this session's.
    let mut known: BTreeSet<String> = BTreeSet::new();
    let id = match resume {
        Some(id) => {
            send(core, part, &id, spec.prompt).await?;
            id
        }
        None => {
            known = forge
                .heads(part.cwd.clone(), REMOTE.into(), BRANCHES.into())
                .await?
                .into_iter()
                .map(|(_, commit)| commit)
                .collect();
            push_base(core, part, &branch, &base).await?;
            let started = core
                .agents_ctx()
                .runtime
                .cloud_start(CloudStart {
                    cwd: part.cwd.clone(),
                    executable: part.executable.clone(),
                    config_dir: part.config_dir.clone(),
                    prompt: spec.prompt,
                })
                .await?;
            part.host.agent_session(started.id.clone());
            part.host.message(AgentMessage::AssistantText {
                at_ms: None,
                text: format!("Working in the cloud: [open the session]({})", started.url),
                parent: None,
            });
            started.id
        }
    };
    *lock(&part.id) = Some(id.clone());
    let waiting = std::mem::take(&mut *lock(&part.waiting));
    for text in waiting {
        send(core, part, &id, text).await?;
    }
    watch(core, part, &id, &base, known).await
}

/// Puts the copy's base on `origin` as its branch, which the cloud clones.
async fn push_base(core: &Core, part: &Shared, branch: &str, base: &str) -> Result<()> {
    let forge = core.forge();
    let pushed = forge
        .push(
            part.cwd.clone(),
            REMOTE.into(),
            base.into(),
            branch.into(),
            None,
        )
        .await;
    match pushed {
        Ok(()) => Ok(()),
        // Pushed before (a retry): fine while it is where Ovra put it.
        Err(err) if err.code == ErrorCode::Conflict => {
            let at = forge
                .fetch(part.cwd.clone(), REMOTE.into(), branch.into())
                .await?;
            if at == base { Ok(()) } else { Err(err) }
        }
        Err(err) => Err(err),
    }
}

async fn send(core: &Core, part: &Shared, id: &str, text: String) -> Result<()> {
    core.agents_ctx()
        .runtime
        .cloud_send(CloudSend {
            executable: part.executable.clone(),
            config_dir: part.config_dir.clone(),
            id: id.to_owned(),
            text,
        })
        .await
}

/// Looks for the session's branch and brings in what it pushes, until the
/// part stops or [`GIVE_UP`] passes without a word.
async fn watch(
    core: &Core,
    part: &Shared,
    id: &str,
    base: &str,
    mut known: BTreeSet<String>,
) -> Result<()> {
    let forge = core.forge();
    let mut mine: Option<String> = None;
    let mut taken = base.to_owned();
    let mut quiet = Duration::ZERO;
    let mut wait = FIRST;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => quiet += wait,
            () = part.wake.notified() => quiet = Duration::ZERO,
        }
        if part.stopped.load(Ordering::Relaxed) || ended(core, part) {
            return Ok(());
        }
        if quiet >= GIVE_UP {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "no word from the cloud session for 12 hours; open it to see why",
            ));
        }
        wait = if quiet >= SLOW_AFTER { SLOW } else { EVERY };
        let Ok(heads) = forge
            .heads(part.cwd.clone(), REMOTE.into(), BRANCHES.into())
            .await
        else {
            continue;
        };
        if mine.is_none() {
            mine = find(core, part, id, &heads, &mut known).await;
        }
        let Some(branch) = &mine else { continue };
        let Some((_, head)) = heads.iter().find(|(b, _)| b == branch) else {
            continue;
        };
        if *head == taken {
            continue;
        }
        let Ok(head) = forge
            .fetch(part.cwd.clone(), REMOTE.into(), branch.clone())
            .await
        else {
            continue;
        };
        bring_in(core, part, &taken, &head).await?;
        taken = head.clone();
        quiet = Duration::ZERO;
        let message = forge
            .message(part.cwd.clone(), head)
            .await
            .unwrap_or_default();
        match said(&message) {
            Said::Working => {}
            Said::Done => turn_end(part, None),
            Said::Question(question) => turn_end(part, Some(question)),
        }
    }
}

/// The branch among `heads` whose commits name session `id`.
async fn find(
    core: &Core,
    part: &Shared,
    id: &str,
    heads: &[(String, String)],
    known: &mut BTreeSet<String>,
) -> Option<String> {
    let forge = core.forge();
    let fresh: Vec<&(String, String)> = heads
        .iter()
        .filter(|(_, c)| !known.contains(c))
        .take(MAX_CANDIDATES)
        .collect();
    for (branch, commit) in fresh {
        known.insert(commit.clone());
        let Ok(at) = forge
            .fetch(part.cwd.clone(), REMOTE.into(), branch.clone())
            .await
        else {
            continue;
        };
        let message = forge
            .message(part.cwd.clone(), at)
            .await
            .unwrap_or_default();
        if of_session(&message, id) {
            return Some(branch.clone());
        }
    }
    None
}

/// Writes the files that changed from `from` to `to` into the part's copy.
async fn bring_in(core: &Core, part: &Shared, from: &str, to: &str) -> Result<()> {
    let worktrees = core.worktrees();
    let deltas = worktrees
        .diff(part.cwd.clone(), from.into(), to.into())
        .await?;
    let mut paths = BTreeSet::new();
    for delta in deltas {
        paths.extend(delta.from);
        paths.insert(delta.path);
    }
    // What a sandboxed part here may not write (agent settings, hooks, CI)
    // does not come in from the cloud either.
    let (held, paths): (Vec<String>, Vec<String>) = paths
        .into_iter()
        .partition(|p| crate::protected::is_protected(p));
    let paths: Vec<RelPath> = paths
        .into_iter()
        .filter_map(|p| RelPath::parse(&p).ok())
        .collect();
    if !held.is_empty() {
        part.host.message(AgentMessage::AssistantText {
            at_ms: None,
            text: format!(
                "Left out what the cloud changed in protected files: {}. It stays on the cloud \
                 session's branch.",
                held.join(", ")
            ),
            parent: None,
        });
    }
    if paths.is_empty() {
        return Ok(());
    }
    let taken = worktrees.take(to.into(), part.cwd.clone(), paths).await?;
    if !taken.skipped.is_empty() {
        part.host.message(AgentMessage::AssistantText {
            at_ms: None,
            text: format!(
                "Left out what the cloud pushed to: {} (not a plain file here).",
                taken.skipped.join(", ")
            ),
            parent: None,
        });
    }
    Ok(())
}

fn turn_end(part: &Shared, question: Option<String>) {
    let text = question.unwrap_or_else(|| "Done in the cloud.".into());
    part.host.message(AgentMessage::AssistantText {
        at_ms: None,
        text,
        parent: None,
    });
    part.host.message(AgentMessage::TurnEnd {
        usage: TurnUsage::default(),
        point: None,
    });
    part.host.status(AgentStatus::Idle);
}

fn ended(core: &Core, part: &Shared) -> bool {
    core.sessions()
        .find(part.host.session(), |s| s.status().is_ended())
        .unwrap_or(true)
}

/// The message to a stopping session.
const STOP: &str = "Stop now: commit and push what you have, and end the commit's message with \
`Ovra-Part: done`.";

impl RunningAgent for CloudPart {
    fn send(&self, text: String) -> Result<()> {
        let part = self.shared.clone();
        let Some(id) = lock(&part.id).clone() else {
            lock(&part.waiting).push(text);
            return Ok(());
        };
        let core = part
            .core
            .upgrade()
            .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "Ovra is closing"))?;
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| ProtocolError::new(ErrorCode::Unavailable, "no runtime"))?;
        part.host.status(AgentStatus::Working);
        runtime.spawn(async move {
            match send(&core, &part, &id, text).await {
                Ok(()) => part.wake.notify_one(),
                Err(err) => part.host.status(AgentStatus::Failed {
                    message: err.message,
                }),
            }
        });
        Ok(())
    }

    fn stop(&self) {
        let part = self.shared.clone();
        part.stopped.store(true, Ordering::Relaxed);
        part.wake.notify_one();
        let id = lock(&part.id).clone();
        if let (Some(id), Some(core), Ok(runtime)) = (
            id,
            part.core.upgrade(),
            tokio::runtime::Handle::try_current(),
        ) {
            let to = part.clone();
            runtime.spawn(async move {
                let _ = send(&core, &to, &id, STOP.into()).await;
            });
        }
        part.host.status(AgentStatus::Stopped);
    }
}
