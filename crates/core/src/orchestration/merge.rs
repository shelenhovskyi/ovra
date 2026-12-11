//! `merge`: a worker asks Ovra to merge one branch into a local branch of
//! the project (`docs/specs/task-git.md`). Ovra makes the merge commit with
//! the person's `git`, without hooks; conflicts are written into the
//! worker's worktree for it to resolve, and once it did, Ovra commits the
//! merge with its files and puts the worktree back as it was.

use super::{Result, conflict, forbidden, push, review};
use crate::Core;
use crate::agents::{AgentHost, ToolRequest};
use crate::path::RelPath;
use crate::protocol::agents::{SessionMode, ToolCall};
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::permissions::Decision;
use crate::protocol::policy::AccessLevel;
use crate::protocol::review::ReviewState;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{MergeOutcome, Resolve, ToolCaller, ToolRole};

/// The pseudo-tool a merge is put to the person under, at the levels that
/// ask (`Merge`, its input `{from, into, files}`).
pub(crate) const MERGE_TOOL: &str = "Merge";

/// A merge with conflicts the worker is resolving, kept on its item.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Merging {
    from: String,
    into: String,
    /// Both heads as the merge read them.
    into_head: String,
    from_head: String,
    /// The merged tree, markers in `paths`.
    tree: String,
    paths: Vec<String>,
    message: String,
    /// A snapshot of the worktree from before the marked files were
    /// written: they go back to it once the merge is committed.
    undo: String,
}

/// What a worker's `merge` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeArgs {
    pub from: String,
    pub into: String,
    pub message: Option<String>,
    /// The worker resolved the conflicts of its last call.
    pub resolved: bool,
}

/// How a merge ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeDone {
    /// `from` was in `into` already.
    UpToDate,
    /// `into` moved to the merge commit.
    Merged { commit: String },
    /// These files hold conflict markers in the worker's worktree now.
    Conflicts { files: Vec<String> },
}

impl MergeDone {
    /// What the worker is told of a merge of `from` into `into` that left
    /// conflicts; `None` for the other endings, which the caller words.
    pub fn conflicts_note(&self, from: &str, into: &str) -> Option<String> {
        match self {
            Self::Conflicts { files } => Some(super::resolve::merge_note(files, from, into)),
            Self::UpToDate | Self::Merged { .. } => None,
        }
    }
}

impl Core {
    /// `merge`: `from` into the local branch `into`. Workers only.
    pub async fn merge_branches(&self, caller: &ToolCaller, args: MergeArgs) -> Result<MergeDone> {
        if caller.role != ToolRole::Worker {
            return Err(forbidden(
                "a coordinator has no worktree to resolve conflicts in; start a worker to merge",
            ));
        }
        merge(self, caller, args).await
    }
}

async fn merge(core: &Core, caller: &ToolCaller, args: MergeArgs) -> Result<MergeDone> {
    let entry = review::of_session(core, &caller.session)
        .filter(|e| e.mode == SessionMode::Isolated)
        .ok_or_else(|| forbidden("only a worker in its own worktree can merge branches"))?;
    if !matches!(entry.state, ReviewState::Open | ReviewState::Published) {
        return Err(conflict(
            "the person already decided on this work; merge from a new worker",
        ));
    }
    let from = crate::pr::ref_name(&args.from)?;
    let into = crate::pr::ref_name(&args.into)?;
    if let Some(name) = [&from, &into].into_iter().find(|n| agents_branch(n)) {
        return Err(forbidden(format!(
            "{name} is an agent's branch; its work reaches the project only through review"
        )));
    }
    let message = match args.message {
        Some(message) => push::commit_message(&message)?,
        None => format!("Merge branch '{from}' into {into}"),
    };
    let root = core.root(&entry.project)?;
    let worktrees = core.worktrees();
    if args.resolved {
        return resolved(core, caller, &entry, &from, &into).await;
    }
    if let Some(waiting) = &entry.merging {
        put_back(core, &entry, waiting).await?;
    }
    let found = worktrees
        .merge_branches(root.clone(), into.clone(), from.clone(), message.clone())
        .await?;
    match found.outcome {
        MergeOutcome::UpToDate => Ok(MergeDone::UpToDate),
        MergeOutcome::Commit(commit) => {
            let heads = (found.into.as_str(), commit.as_str());
            checked(core, caller, &entry, (&from, &into), heads, &[]).await?;
            land(core, &entry, &from, &into, &found.into, &commit).await?;
            Ok(MergeDone::Merged { commit })
        }
        MergeOutcome::Conflicts {
            tree, conflicts, ..
        } => {
            push::names_safe(&conflicts)?;
            let paths = rel_paths(&conflicts)?;
            if let Some(p) = conflicts
                .iter()
                .find(|p| crate::protected::changes(p, None))
            {
                return Err(forbidden(format!(
                    "the merge conflicts in the protected file {p}, which only the person \
                     resolves: tell your coordinator"
                )));
            }
            let dir = entry.workspace.dir.clone();
            let taken = worktrees
                .take(tree.clone(), dir.clone(), paths.clone())
                .await?;
            if !taken.skipped.is_empty() {
                let _ = worktrees.restore(dir, taken.undo, paths).await;
                return Err(conflict(format!(
                    "these conflicted files cannot be written into your worktree safely: {}",
                    taken.skipped.join(", ")
                )));
            }
            let merging = Merging {
                from,
                into,
                into_head: found.into,
                from_head: found.from,
                tree,
                paths: conflicts.clone(),
                message,
                undo: taken.undo,
            };
            review::update(core, &entry.id, |e| e.merging = Some(merging))?;
            Ok(MergeDone::Conflicts { files: conflicts })
        }
    }
}

/// The second call: the worker resolved the conflicts in its worktree.
async fn resolved(
    core: &Core,
    caller: &ToolCaller,
    entry: &review::Entry,
    from: &str,
    into: &str,
) -> Result<MergeDone> {
    let Some(waiting) = entry
        .merging
        .clone()
        .filter(|m| m.from == from && m.into == into)
    else {
        return Err(conflict(format!(
            "no merge of {from} into {into} waits for its conflicts: call merge without resolved"
        )));
    };
    let root = core.root(&entry.project)?;
    let worktrees = core.worktrees();
    // Both branches must be where the conflicts came from.
    let now = worktrees
        .merge_branches(
            root.clone(),
            into.to_owned(),
            from.to_owned(),
            waiting.message.clone(),
        )
        .await?;
    if now.into != waiting.into_head || now.from != waiting.from_head {
        put_back(core, entry, &waiting).await?;
        return Err(conflict(format!(
            "{into} or {from} moved since the conflicts were written; your worktree is back as \
             it was: call merge again without resolved"
        )));
    }
    let snapshot = worktrees.snapshot(entry.workspace.dir.clone()).await?;
    let resolve = Resolve {
        tree: waiting.tree.clone(),
        resolved: snapshot,
        paths: rel_paths(&waiting.paths)?,
        parents: vec![waiting.into_head.clone(), waiting.from_head.clone()],
        message: waiting.message.clone(),
    };
    let commit = worktrees.commit_resolved(root, resolve).await?;
    let heads = (waiting.into_head.as_str(), commit.as_str());
    checked(core, caller, entry, (from, into), heads, &waiting.paths).await?;
    land(core, entry, from, into, &waiting.into_head, &commit).await?;
    put_back(core, entry, &waiting).await?;
    Ok(MergeDone::Merged { commit })
}

/// A merge's marked files never outlive the worker's turn: when it ends
/// with the conflicts unresolved, the worktree goes back as it was, so the
/// person never reviews or keeps another branch's half-merged files.
pub(super) fn turn_over(core: &Core, session: &crate::protocol::agents::SessionId) {
    let Some(entry) = review::of_session(core, session).filter(|e| e.merging.is_some()) else {
        return;
    };
    let core = core.clone();
    tokio::spawn(async move {
        let Some(waiting) = entry.merging.clone() else {
            return;
        };
        // A next turn may have started another merge meanwhile.
        let still = review::find(&core, &entry.id).ok().and_then(|e| e.merging);
        if still.as_ref() != Some(&waiting) {
            return;
        }
        if let Err(e) = put_back(&core, &entry, &waiting).await {
            tracing::warn!("putting back a merge left waiting: {}", e.message);
            return;
        }
        super::auto_keep::consider(&core, &entry.session);
    });
}

/// The worktree's marked files back as they were, and the merge no longer
/// waiting.
async fn put_back(core: &Core, entry: &review::Entry, waiting: &Merging) -> Result<()> {
    let paths = rel_paths(&waiting.paths)?;
    core.worktrees()
        .restore(entry.workspace.dir.clone(), waiting.undo.clone(), paths)
        .await?;
    review::update(core, &entry.id, |e| e.merging = None)?;
    Ok(())
}

fn rel_paths(paths: &[String]) -> Result<Vec<RelPath>> {
    paths.iter().map(|p| RelPath::parse(p)).collect()
}

/// Moves `into` to `commit` and records it.
async fn land(
    core: &Core,
    entry: &review::Entry,
    from: &str,
    into: &str,
    old: &str,
    commit: &str,
) -> Result<()> {
    let root = core.root(&entry.project)?;
    core.worktrees()
        .advance(root, into.to_owned(), old.to_owned(), commit.to_owned())
        .await
        .map_err(|e| match e.code {
            ErrorCode::Conflict => conflict(format!("{}; nothing was merged", e.message)),
            _ => e,
        })?;
    let merged = AuditEvent::BranchMerged {
        review: entry.id.clone(),
        from: from.to_owned(),
        branch: into.to_owned(),
        old: old.to_owned(),
        commit: commit.to_owned(),
    };
    crate::audit::record(core, &entry.project, Some(&entry.session), merged);
    let short: String = commit.chars().take(12).collect();
    let what = format!("merged {from} into {into} (commit {short}, made by Ovra)");
    super::tasks::tell_coordinator(core, &entry.session, &what);
    Ok(())
}

/// A task copy's branch (`ovra/...`), local or as a remote has it,
/// in any case: refs are case-blind on macOS and Windows.
fn agents_branch(name: &str) -> bool {
    name.split('/')
        .any(|part| part.eq_ignore_ascii_case("ovra"))
}

/// What the merge commit `heads.1` changes on `into` (at `heads.0`): its
/// file names must be safe for a card; a protected file among them, or
/// files the agent `resolved`, ask the person below Auto.
async fn checked(
    core: &Core,
    caller: &ToolCaller,
    entry: &review::Entry,
    (from, into): (&str, &str),
    heads: (&str, &str),
    resolved: &[String],
) -> Result<()> {
    let root = core.root(&entry.project)?;
    let (old, new) = (heads.0.to_owned(), heads.1.to_owned());
    let deltas = core.worktrees().diff(root, old, new).await?;
    let names = deltas
        .iter()
        .flat_map(|d| std::iter::once(&d.path).chain(d.from.as_ref()));
    push::names_safe(names)?;
    let protected: Vec<String> = deltas
        .iter()
        .filter(|d| crate::protected::changes(&d.path, d.from.as_deref()))
        .map(|d| d.path.clone())
        .collect();
    let mut files = resolved.to_vec();
    files.extend(protected.iter().filter(|p| !resolved.contains(p)).cloned());
    // Files the agent wrote, or a protected one, reach the person's branch
    // without review: those ask below Auto. At Auto and Bypass the agent
    // could run the same `git merge` itself, as in Claude Code alone
    // (ADR 0032, amendment 2026-12-08).
    let ask = Ask {
        protected: !protected.is_empty(),
        always: !protected.is_empty() || !resolved.is_empty(),
    };
    allowed(core, caller, (from, into), &files, ask).await
}

/// Why a merge asks beyond its level.
#[derive(Clone, Copy)]
struct Ask {
    /// It changes a protected file.
    protected: bool,
    /// Asks at every level below Auto.
    always: bool,
}

/// Goes on at the levels where nothing routine asks; at Ask first and
/// Edit files the person allows the merge on a card.
async fn allowed(
    core: &Core,
    caller: &ToolCaller,
    (from, into): (&str, &str),
    files: &[String],
    ask: Ask,
) -> Result<()> {
    let access = core
        .sessions()
        .find(&caller.session, |s| s.info().access)
        .map_err(|_| conflict("the session ended"))?;
    // On a remote machine the person is not at the folder: every merge asks.
    let asks = core.on_remote_machine()
        || (ask.always && !matches!(access, Some(AccessLevel::Auto | AccessLevel::Bypass)))
        || matches!(
            access,
            None | Some(AccessLevel::AskFirst | AccessLevel::EditFiles)
        );
    let tool = ToolRequest {
        name: MERGE_TOOL.to_owned(),
        input: serde_json::json!({ "from": from, "into": into, "files": files, "protected": ask.protected }),
        call: ToolCall::default(),
        written: None,
    };
    if !asks {
        let rule = format!("{} level", level_word(access));
        let by = DecidedBy::Policy { rule };
        let detail = crate::audit::Detail {
            level: access,
            note: None,
        };
        let _ = crate::audit::tool_decided(
            core,
            &caller.project,
            Some(&caller.session),
            &tool,
            true,
            by,
            detail,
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
    let title = format!("Merge {from} into {into}");
    let never = |_: Option<&std::path::Path>, _: Option<&_>| None.into();
    let answer = host.ask_person(&tool, Some(title), None, never).await;
    if answer.decision == Decision::Allow {
        return Ok(());
    }
    let why = answer
        .message
        .filter(|m| !m.trim().is_empty())
        .map(|m| format!(": {m}"))
        .unwrap_or_default();
    Err(ProtocolError::new(
        ErrorCode::Forbidden,
        format!("the person did not allow this merge{why}; nothing was merged"),
    ))
}

fn level_word(access: Option<AccessLevel>) -> &'static str {
    match access {
        Some(AccessLevel::WorkAlone) => "Work alone",
        Some(AccessLevel::Auto) => "Auto",
        Some(AccessLevel::Bypass) => "Bypass",
        _ => "this",
    }
}

#[cfg(test)]
mod tests;
