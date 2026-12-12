//! `push`: a worker asks Ovra to publish its changes to a branch on a
//! remote (`docs/specs/agent-push.md`, ADR 0010 as amended). Ovra picks
//! the worker's changes onto the branch as one commit by the person, puts
//! it to the person on an approval card unless a `Push` rule decides, and
//! pushes it with the person's `git` through the forge: never forced,
//! without hooks, and with protected files only at Bypass or in Claude's
//! auto mode.

use super::{Result, conflict, forbidden, publish, review};
use crate::Core;
use crate::agents::{AgentHost, ToolRequest};
use crate::policy::{self, PUSH_TOOL};
use crate::protocol::agents::{Agreed, SessionId, SessionMode, ToolCall};
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::git::TASK_TRAILER;
use crate::protocol::orchestration::{PushPlan, PushedFile};
use crate::protocol::permissions::Decision;
use crate::protocol::policy::{AccessLevel, PolicyAction};
use crate::protocol::review::ReviewState;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{ToolCaller, ToolRole};

/// The longest title line of a pushed commit.
const MAX_TITLE: usize = 72;
/// The longest commit message.
const MAX_MESSAGE: usize = 20_000;
/// How the activity log names a push to the task's own branch that its
/// level let go out without asking.
const OWN_BRANCH_RULE: &str = "The task's own branch";
/// The same for another branch of the repository at Auto: Claude Code's
/// auto mode pushes there unasked too (ADR 0032, amendment 2026-12-08).
const AUTO_BRANCH_RULE: &str = "Auto level";

/// Whether `session`'s task runs at Bypass, or at Auto in Claude's auto
/// mode, where this computer gives that level: there the agent could run the same git itself, so a
/// protected file goes out with the rest, as in Claude Code alone.
fn acts_as_person(core: &Core, session: &SessionId) -> bool {
    core.sessions()
        .find(session, |s| (s.info().access, s.auto_mode()))
        .ok()
        .is_some_and(|(level, auto_mode)| {
            level.is_some_and(|l| {
                // Auto only for Claude in its auto mode: another agent has
                // no classifier of its own (ADR 0032).
                (l == AccessLevel::Bypass || (l == AccessLevel::Auto && auto_mode))
                    && core.allows_level(l)
            })
        })
}

/// A worker's push, kept on its item: what went where, from which
/// snapshot of its worktree.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct AgentPush {
    pub(super) remote: String,
    pub(super) branch: String,
    pub(super) commit: String,
    pub(super) snapshot: String,
}

impl AgentPush {
    /// The snapshot to pick from onto `head` of `remote`/`branch`: this
    /// push's when the branch is still where it left it.
    pub(super) fn start_for(&self, remote: &str, branch: &str, head: &str) -> Option<String> {
        (self.remote == remote && self.branch == branch && self.commit == head)
            .then(|| self.snapshot.clone())
    }
}

/// What a worker's `push` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushArgs {
    pub message: String,
    /// Default the worker's own branch.
    pub branch: Option<String>,
    /// Default `origin`.
    pub remote: Option<String>,
    /// What a new branch starts from.
    pub base: Option<String>,
}

/// What a push sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pushed {
    pub remote: String,
    pub branch: String,
    pub commit: String,
    /// Where a new branch started, `None` when the branch existed.
    pub base: Option<String>,
}

impl Core {
    /// `push`: the caller's changes as one commit on `branch` of `remote`,
    /// after the person's Allow or a `Push` rule. Workers only.
    pub async fn push_work(&self, caller: &ToolCaller, args: PushArgs) -> Result<Pushed> {
        if caller.role != ToolRole::Worker {
            return Err(forbidden(
                "a coordinator has no changes of its own; a worker pushes its work",
            ));
        }
        push(self, caller, args).await
    }
}

/// The commit message as given, checked: a title line of at most
/// [`MAX_TITLE`] characters, then an optional body. A longer title is
/// cut at a word, and the whole of it opens the body, so that no call
/// fails for a few words too many.
pub(super) fn commit_message(message: &str) -> Result<String> {
    let message = message.trim();
    let title = message.lines().next().unwrap_or_default().trim();
    let bad = |why: &str| Err(ProtocolError::new(ErrorCode::BadRequest, why));
    if title.is_empty() {
        return bad("the commit message needs a title line");
    }
    let long;
    let message = if title.chars().count() > MAX_TITLE {
        let body = message.split_once('\n').map_or("", |(_, b)| b.trim());
        let short = super::board::fitted_line(title, MAX_TITLE);
        long = if body.is_empty() {
            format!("{short}\n\n{title}")
        } else {
            format!("{short}\n\n{title}\n\n{body}")
        };
        long.as_str()
    } else {
        message
    };
    if message.len() > MAX_MESSAGE {
        return bad("the commit message is too long");
    }
    // What the card shows must be what the commit says: no escapes, no
    // text that runs backwards.
    if message.chars().any(crate::untrusted::hides_text) {
        return bad("the commit message holds control or text-direction characters");
    }
    // The trailer promises a person's review (AI_POLICY.md); the commit
    // is signed as the person.
    // git reads a trailer's key up to the `:`, spaces before it allowed
    // (`Reviewed-by : Name`).
    let claims_review = message.lines().any(|line| {
        line.split_once(':').is_some_and(|(key, _)| {
            let key = key.trim().to_ascii_lowercase();
            key == "reviewed-by" || key == "signed-off-by"
        })
    });
    if claims_review {
        return bad("the commit message may not carry Reviewed-by or Signed-off-by trailers");
    }
    // Ovra names the task that wrote a commit; an agent may not claim it.
    if message
        .lines()
        .any(|line| trailer_key(line).is_some_and(is_task_key))
    {
        return bad("the commit message may not carry an Ovra-Task trailer; Ovra adds it");
    }
    Ok(message.to_owned())
}

/// The key of a trailer line, as git reads it: up to the `:`, spaces
/// before it allowed.
fn trailer_key(line: &str) -> Option<&str> {
    let (key, _) = line.split_once(':')?;
    let key = key.trim();
    (!key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then_some(key)
}

fn is_task_key(key: &str) -> bool {
    key.eq_ignore_ascii_case(TASK_TRAILER)
}

/// The commit message of a task's changes Ovra commits (Keep, Upload, an
/// agent's push): `message` with the `Ovra-Task` trailer naming `task`,
/// so the editor can say which task wrote a line. It joins a trailer
/// block the message ends with, or starts one.
pub(super) fn with_task_trailer(message: &str, task: &SessionId) -> String {
    let message = message.trim_end();
    let last = message.rsplit_once("\n\n").map(|(_, last)| last);
    let joins = last.is_some_and(|last| last.lines().all(|l| trailer_key(l).is_some()));
    let gap = if joins { "\n" } else { "\n\n" };
    format!("{message}{gap}{TASK_TRAILER}: {}", task.0)
}

/// `message` naming the task of `session`: the session it goes by, its
/// coordinator's, or its own (one agent alone, or in the person's folder).
pub(super) fn signed(core: &Core, session: &SessionId, message: &str) -> String {
    let task =
        super::tasks::of_worker(core, session).map_or_else(|| session.clone(), |t| t.coordinator);
    with_task_trailer(message, &task)
}

async fn push(core: &Core, caller: &ToolCaller, args: PushArgs) -> Result<Pushed> {
    let entry = review::of_session(core, &caller.session)
        .filter(|e| e.mode == SessionMode::Isolated)
        .ok_or_else(|| forbidden("only a worker in its own worktree can push its work"))?;
    if !matches!(entry.state, ReviewState::Open | ReviewState::Published) {
        return Err(conflict(
            "the person already decided on this work; it is not pushed from here",
        ));
    }
    let (entry, worker, root) = publish::worker_item(core, &entry.id)?;
    let remote = crate::pr::remote_name(args.remote)?;
    let branch = match args.branch {
        Some(branch) => crate::pr::ref_name(&branch)?,
        None => worker.branch.clone(),
    };
    let message = commit_message(&args.message)?;
    if let Some(owner) = taken_branch(core, &entry, &remote, &branch) {
        return Err(forbidden(format!(
            "{remote}/{branch} is {owner}; push to your own branch ({}) or another one",
            worker.branch
        )));
    }

    let worktrees = core.worktrees();
    let snapshot = worktrees.snapshot(entry.workspace.dir.clone()).await?;
    let (files, _, _) = review::listed(core, &entry, Some(&snapshot)).await?;
    let marked: Vec<&str> = files
        .iter()
        .filter(|f| f.protected)
        .map(|f| f.path.as_str())
        .collect();
    let free = acts_as_person(core, &caller.session);
    if !marked.is_empty() && !free {
        return Err(forbidden(format!(
            "these changes include protected files ({}), which only the person publishes: \
             ask for review and let them open a pull request",
            marked.join(", ")
        )));
    }
    publish::no_placeholders(core, &entry, &snapshot).await?;

    let forge = core.forge();
    let tracked = publish::tracked(core, root.clone(), &remote).await;
    let fetched = forge.fetch(root.clone(), remote.clone(), branch.clone());
    let (onto, expect, base) = match fetched.await {
        Ok(head) => (head.clone(), Some(head), None),
        Err(e) if e.code == ErrorCode::NotFound => {
            let base = match args.base {
                Some(base) => crate::pr::ref_name(&base)?,
                None => tracked.clone().unwrap_or_else(|| "main".to_owned()),
            };
            let head = forge.fetch(root.clone(), remote.clone(), base.clone());
            (head.await?, None, Some(base))
        }
        Err(e) => return Err(e),
    };
    let against = format!("{remote}/{}", base.as_deref().unwrap_or(&branch));
    // A pull request's branch moves only from the head Ovra last pushed
    // there: every commit on it stays one Ovra pushed, which is what the
    // merge agreement's risk rule reads, and nothing goes on a merge the
    // server is set to finish.
    super::land::open_for_more(core, &entry.session, &remote, &branch)?;
    let own_pr = entry
        .pull_request
        .as_ref()
        .filter(|pr| pr.remote == remote && pr.branch == branch);
    if own_pr.is_some_and(|pr| pr.pushed != onto) {
        return Err(conflict(format!(
            "someone pushed to {remote}/{branch} since Ovra did; Ovra does not build on \
             their work: ask the person"
        )));
    }
    // On top of its own last push, only what changed since goes in: the
    // head already holds the rest, and picking it again would conflict.
    // The same for the item's pull request as the person last pushed it.
    let published = || own_pr.and_then(|_| entry.published_from.clone());
    let start = entry
        .agent_pushed
        .as_ref()
        .and_then(|p| p.start_for(&remote, &branch, &onto))
        .or_else(published)
        .unwrap_or_else(|| entry.workspace.base.clone());
    let commit = publish::pick(
        core,
        root.clone(),
        onto.clone(),
        start,
        snapshot.clone(),
        signed(core, &entry.session, &message),
        &against,
    )
    .await?;
    let deltas = worktrees.diff(root.clone(), onto.clone(), commit.clone());
    let deltas = deltas.await?;
    // The commit holds the worker's files only, but what goes out is
    // checked on its own: below Auto a protected file never leaves
    // through the tool.
    if let Some(d) = deltas
        .iter()
        .filter(|_| !free)
        .find(|d| crate::protected::changes(&d.path, d.from.as_deref()))
    {
        return Err(forbidden(format!(
            "the push would change the protected file {}, which only the person publishes",
            d.path
        )));
    }
    card_safe(&deltas)?;
    let host = forge.status(root.clone(), remote.clone()).await.ok();
    // A remote git cannot read a host from may be a folder on this
    // computer: nothing a card can name.
    let Some(host) = host.and_then(|h| h.host) else {
        return Err(forbidden(format!(
            "{remote} is not a remote with a host in its URL; Ovra pushes only to those"
        )));
    };
    let plan = PushPlan {
        own_branch: branch == worker.branch,
        remote: remote.clone(),
        host: Some(host),
        // The item's pull request counts as shared: people may have read
        // or approved it, and auto-merge may be on.
        protected_branch: policy::protected_branch(&branch, tracked.as_deref())
            || entry
                .pull_request
                .as_ref()
                .is_some_and(|pr| pr.remote == remote && pr.branch == branch),
        branch: branch.clone(),
        new_branch: base.is_some(),
        base: base.clone(),
        onto,
        commit: commit.clone(),
        message,
        files: deltas
            .into_iter()
            .map(|d| PushedFile {
                path: d.path,
                kind: d.kind,
                from: d.from,
                additions: d.additions,
                deletions: d.deletions,
            })
            .collect(),
    };
    approved(core, caller, &plan).await?;
    // The card may have waited: work the person kept or discarded
    // meanwhile is not pushed from here.
    let still_open = review::of_session(core, &caller.session).is_some_and(|e| {
        e.id == entry.id && matches!(e.state, ReviewState::Open | ReviewState::Published)
    });
    if !still_open {
        return Err(conflict(
            "the person decided on this work while the push waited; nothing was pushed",
        ));
    }
    // The task's pull request may have been set to merge, or moved, while
    // the card waited: claimed until the new head is saved, so no merge
    // starts meanwhile.
    let claim = super::land::begin_push(core, &caller.session, &remote, &branch)?;
    if let Some(expect) = claim.as_ref().and_then(|c| c.expect.as_ref())
        && expect != &plan.onto
    {
        return Err(conflict(format!(
            "someone pushed to {remote}/{branch} since Ovra did; Ovra does not build on their \
             work: ask the person"
        )));
    }

    forge
        .push(root, remote.clone(), commit.clone(), branch.clone(), expect)
        .await
        .map_err(|e| match e.code {
            ErrorCode::Conflict => conflict(format!(
                "{remote}/{branch} changed since this push was prepared; nothing was pushed. \
                 Call push again to build on it"
            )),
            _ => e,
        })?;
    let pushed = AuditEvent::BranchPushed {
        review: entry.id.clone(),
        remote: remote.clone(),
        branch: branch.clone(),
        commit: commit.clone(),
    };
    crate::audit::record(core, &entry.project, Some(&entry.session), pushed);
    let last = AgentPush {
        remote: remote.clone(),
        branch: branch.clone(),
        commit: commit.clone(),
        snapshot: snapshot.clone(),
    };
    // The item's pull request follows its branch, so the person's next
    // Update builds on this push instead of failing on the lease. Only the
    // lease follows: what the person reviewed stays where it was, so the
    // review still shows what went out without them.
    let pr_branch = entry
        .pull_request
        .as_ref()
        .is_some_and(|pr| pr.remote == remote && pr.branch == branch);
    let updated = review::update(core, &entry.id, |e| {
        e.agent_pushed = Some(last);
        if let Some(pr) = e.pull_request.as_mut().filter(|_| pr_branch) {
            pr.pushed = commit.clone();
        }
    });
    // The agent's commit is new work on the task's pull request: the
    // merge agreement waits until the task settles done again.
    if let Some(claim) = claim {
        if let Err(e) = claim.landed(&commit) {
            tracing::warn!("the task's pull request head was not saved: {e}");
        }
        super::land::works_again(core, claim.task());
    }
    // The push went out either way: an item removed meanwhile has nothing
    // left to record it on.
    if let (true, Ok(entry)) = (pr_branch, &updated) {
        publish::emit(core, entry);
    }
    let what = format!("pushed its work to {remote}/{branch}");
    super::tasks::tell_coordinator(core, &entry.session, &what);
    Ok(Pushed {
        remote,
        branch,
        commit,
        base,
    })
}

/// After a Keep that committed what the agent's `request_review` asked
/// (`docs/specs/task-git.md`): pushes the folder's branch as it is to the
/// same branch on its upstream's remote (else the one `git.publish` would
/// use), under the `Push` rules and card, asked through the worker's
/// session. Runs on its own: a card may wait. The task's coordinator
/// hears how it ended.
pub(super) fn after_keep(core: &Core, id: &crate::protocol::review::ReviewId) {
    let Ok(entry) = review::find(core, id) else {
        return;
    };
    let core = core.clone();
    tokio::spawn(async move {
        let said = match folder_push(&core, &entry).await {
            Ok(said) => said,
            Err(e) => format!("Ovra did not push the kept commit: {}", e.message),
        };
        if let Some(task) = super::tasks::of_worker(&core, &entry.session) {
            super::board::record(&core, &task.id, said.clone());
        }
        super::tasks::tell_coordinator(&core, &entry.session, &said);
    });
}

async fn folder_push(core: &Core, entry: &review::Entry) -> Result<String> {
    let root = core.root(&entry.project)?;
    let status = core.git_service().status(root.clone()).await?;
    let status = status.ok_or_else(|| conflict("the project is not a git repository"))?;
    let (Some(branch), Some(head)) = (status.branch.clone(), status.head.clone()) else {
        return Err(conflict("the project folder is on no branch"));
    };
    // The branch goes out only while the Keep's commit is its head: nothing
    // the person committed or switched to since.
    let kept = entry.wants.as_ref().and_then(|w| w.committed.clone());
    let Some(kept) = kept else {
        return Err(conflict(
            "the Keep committed nothing, so nothing was pushed",
        ));
    };
    if head != kept {
        return Err(conflict(format!(
            "{branch} moved on since the Keep's commit, so nothing was pushed"
        )));
    }
    let tracked_before = status.upstream.is_some();
    let (remote, target) = match status.upstream.as_deref().and_then(|u| u.split_once('/')) {
        Some((remote, target)) => (remote.to_owned(), target.to_owned()),
        None => {
            let remote = status
                .publish_to
                .clone()
                .ok_or_else(|| conflict("the project has no remote to push to"))?;
            (remote, branch.clone())
        }
    };
    let remote = crate::pr::remote_name(Some(remote))?;
    let target = crate::pr::ref_name(&target)?;
    let forge = core.forge();
    let (onto, expect) = match forge
        .fetch(root.clone(), remote.clone(), target.clone())
        .await
    {
        Ok(at) => (at.clone(), Some(at)),
        Err(e) if e.code == ErrorCode::NotFound => (head.clone(), None),
        Err(e) => return Err(e),
    };
    if expect.as_deref() == Some(head.as_str()) {
        let tracks = track(core, root, tracked_before, &branch, &remote, &head).await;
        return Ok(format!(
            "{remote}/{target} already has the kept commit.{tracks}"
        ));
    }
    let deltas = match expect {
        Some(_) => {
            core.worktrees()
                .diff(root.clone(), onto.clone(), head.clone())
                .await?
        }
        None => Vec::new(),
    };
    card_safe(&deltas)?;
    let host = forge.status(root.clone(), remote.clone()).await.ok();
    let Some(host) = host.and_then(|h| h.host) else {
        return Err(forbidden(format!(
            "{remote} is not a remote with a host in its URL; Ovra pushes only to those"
        )));
    };
    let tracked = publish::tracked(core, root.clone(), &remote).await;
    let message = entry
        .wants
        .as_ref()
        .map(|w| w.commit.clone())
        .unwrap_or_default();
    let plan = PushPlan {
        own_branch: false,
        remote: remote.clone(),
        host: Some(host),
        protected_branch: policy::protected_branch(&target, tracked.as_deref()),
        branch: target.clone(),
        new_branch: expect.is_none(),
        base: None,
        onto,
        commit: head.clone(),
        message,
        files: deltas
            .into_iter()
            .map(|d| PushedFile {
                path: d.path,
                kind: d.kind,
                from: d.from,
                additions: d.additions,
                deletions: d.deletions,
            })
            .collect(),
    };
    let caller = ToolCaller {
        session: entry.session.clone(),
        project: entry.project.clone(),
        role: ToolRole::Worker,
    };
    approved(core, &caller, &plan).await?;
    // The Keep may have been undone while the card waited.
    let now = core.git_service().status(root.clone()).await?;
    if now.and_then(|s| s.head) != Some(head.clone()) {
        return Err(conflict(format!(
            "{branch} moved on while the card waited, so nothing was pushed"
        )));
    }
    forge
        .push(
            root.clone(),
            remote.clone(),
            head.clone(),
            target.clone(),
            expect,
        )
        .await
        .map_err(|e| match e.code {
            ErrorCode::Conflict => conflict(format!(
                "{remote}/{target} has commits the project folder lacks; nothing was pushed. \
                 Merge {remote}/{target} into {branch} first (a worker's merge tool), then push"
            )),
            _ => e,
        })?;
    let pushed = AuditEvent::BranchPushed {
        review: entry.id.clone(),
        remote: remote.clone(),
        branch: target.clone(),
        commit: head.clone(),
    };
    crate::audit::record(core, &entry.project, Some(&entry.session), pushed);
    let short: String = head.chars().take(12).collect();
    let tracks = track(core, root, tracked_before, &branch, &remote, &head).await;
    Ok(format!(
        "Ovra pushed the kept commit {short} of {branch} to {remote}/{target}.{tracks}"
    ))
}

/// Makes `branch`, unless it is `tracked` already, track the branch of its name on
/// `remote` that holds `head`, as `git push -u` would, so nobody is left to
/// connect the two by hand; what to say of it, nothing when it did not.
async fn track(
    core: &Core,
    root: std::path::PathBuf,
    tracked: bool,
    branch: &str,
    remote: &str,
    head: &str,
) -> String {
    if tracked {
        return String::new();
    }
    let set = core
        .git_service()
        .set_upstream(root, branch.to_owned(), remote.to_owned(), head.to_owned())
        .await;
    match set {
        Ok(()) => format!(" {branch} now tracks {remote}/{branch}."),
        Err(_) => String::new(),
    }
}

/// The card lists the paths one a line: none may fake or turn a row.
fn card_safe(deltas: &[crate::services::Delta]) -> Result<()> {
    names_safe(
        deltas
            .iter()
            .flat_map(|d| std::iter::once(&d.path).chain(d.from.as_ref())),
    )
}

/// Refuses a name with a line break, a tab or hidden text in it.
pub(super) fn names_safe<'a>(names: impl IntoIterator<Item = &'a String>) -> Result<()> {
    let bad = |c: char| c == '\n' || c == '\r' || c == '\t' || crate::untrusted::hides_text(c);
    if let Some(name) = names.into_iter().find(|n| n.chars().any(bad)) {
        return Err(forbidden(format!(
            "a file name has control or text-direction characters ({name:?}); \
             rename it, or ask for review"
        )));
    }
    Ok(())
}

/// Whose `branch` on `remote` is, when it is another worker's branch or
/// the branch of another item's pull request: never pushed to from here.
fn taken_branch(core: &Core, entry: &review::Entry, remote: &str, branch: &str) -> Option<String> {
    let state = core.orchestration_state().lock();
    let worker = state
        .tasks
        .iter()
        .flat_map(|t| &t.workers)
        .find(|w| w.session != entry.session && w.branch == branch);
    if let Some(worker) = worker {
        return Some(format!("worker {}'s branch", worker.name));
    }
    state
        .reviews
        .iter()
        .filter(|r| r.session != entry.session)
        .filter_map(|r| r.pull_request.as_ref())
        .find(|pr| pr.remote == remote && pr.branch == branch)
        .map(|pr| format!("the branch of pull request #{}", pr.number))
}

/// Decides `plan` by the project's `Push` rules, else asks the person and
/// waits; `Ok` when it may go out.
async fn approved(core: &Core, caller: &ToolCaller, plan: &PushPlan) -> Result<()> {
    let tool = ToolRequest {
        name: PUSH_TOOL.to_owned(),
        input: serde_json::to_value(plan)
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, format!("push plan: {e}")))?,
        call: ToolCall::default(),
        written: None,
    };
    let (access, agreed) = core
        .sessions()
        .find(&caller.session, |s| {
            let info = s.info();
            (info.access, info.agreed)
        })
        .map_err(|_| conflict("the session ended"))?;
    let target = crate::policy::push_target(plan);
    // An unreadable policy decides nothing: the person is asked.
    let read = core.project_store().policy(&caller.project);
    let decided = read
        .as_ref()
        .ok()
        .and_then(|p| policy::decide_push(p, &target));
    let ask_rule = matches!(decided, Some((PolicyAction::Ask, _)));
    let record = |allowed: bool, by: DecidedBy| {
        crate::audit::tool_decided(
            core,
            &caller.project,
            Some(&caller.session),
            &tool,
            allowed,
            by,
            crate::audit::Detail::default(),
        )
    };
    match decided {
        Some((PolicyAction::Deny, rule)) => {
            let _ = record(false, DecidedBy::Policy { rule: rule.clone() }).await;
            return Err(forbidden(format!(
                "the project's policy refuses this push ({rule}); ask the person if it is needed"
            )));
        }
        Some((PolicyAction::Auto, rule)) => {
            let _ = record(true, DecidedBy::Policy { rule }).await;
            return Ok(());
        }
        _ => {}
    }
    // The task's own branch, from Auto up, or where the person agreed
    // this task pushes its parts' own branches (`docs/specs/agreements.md`),
    // with or without a sandbox: a deny or ask rule still holds, and a
    // shared branch, another branch or a pull request's asks as before.
    // A remote machine asks: its git pushes with that machine's login.
    let free = read.is_ok() && !ask_rule && !core.on_remote_machine();
    let own = free && !target.protected;
    let level = access.filter(|a| (AccessLevel::Auto..AccessLevel::Bypass).contains(a));
    // At Auto any branch of the repository but one named as a deploy
    // target, as Claude Code's auto mode pushes (the default branch too).
    // The item's pull request still asks: people may have approved it, and
    // auto-merge may be on.
    let reviewed = review::of_session(core, &caller.session)
        .and_then(|e| e.pull_request)
        .is_some_and(|pr| pr.remote == plan.remote && pr.branch == plan.branch);
    let auto = level.filter(|_| {
        free && !reviewed
            && acts_as_person(core, &caller.session)
            && !policy::deploy_branch(&plan.branch)
    });
    let by = match (level, auto) {
        (Some(level), _) if own => Some((OWN_BRANCH_RULE, Some(level))),
        (_, Some(level)) => Some((AUTO_BRANCH_RULE, Some(level))),
        _ => agreed
            .contains(&Agreed::PushBranch)
            .then_some((crate::policy::AGREED_RULE, None)),
    };
    if let (true, Some((rule, level))) = (own || auto.is_some(), by) {
        let _ = crate::audit::tool_decided(
            core,
            &caller.project,
            Some(&caller.session),
            &tool,
            true,
            DecidedBy::Policy {
                rule: rule.to_owned(),
            },
            crate::audit::Detail { level, note: None },
        )
        .await;
        return Ok(());
    }
    // Bypass (ADR 0024): nothing asks, a push neither; but only once the
    // person's deny rules could be read.
    if read.is_ok() && access == Some(AccessLevel::Bypass) && core.allows_level(AccessLevel::Bypass)
    {
        let rule = crate::policy::access::BYPASS_RULE.to_owned();
        let _ = crate::audit::tool_decided(
            core,
            &caller.project,
            Some(&caller.session),
            &tool,
            true,
            DecidedBy::Policy { rule },
            crate::audit::Detail {
                level: Some(AccessLevel::Bypass),
                note: None,
            },
        )
        .await;
        return Ok(());
    }
    let host = AgentHost::new(
        caller.session.clone(),
        caller.project.clone(),
        core.sessions().clone(),
        core.sink(),
    );
    let title = format!("Push to {}/{}", plan.remote, plan.branch);
    let always = |_: Option<&std::path::Path>, _: Option<&_>| policy::always_push(&target).into();
    let answer = host.ask_person(&tool, Some(title), None, always).await;
    if answer.decision == Decision::Allow {
        return Ok(());
    }
    let why = answer
        .message
        .filter(|m| !m.trim().is_empty())
        .map(|m| format!(": {m}"))
        .unwrap_or_default();
    Err(forbidden(format!(
        "the person did not allow this push{why}; nothing was pushed"
    )))
}

#[cfg(test)]
mod tests;
