//! Merging a task's pull request (ADR 0045, `docs/specs/pr-first.md`,
//! "Merging: the agreement"): on the person's Merge press, or by itself
//! where the project's merge agreement lets it, only at the head that was
//! looked at, by the repository's own method, never past its rules; and
//! the one rule that calls a pull request risky, so that under
//! `unless_risky` Ovra leaves it to the person's press and says why.

mod ask;

pub(super) use ask::{answered_how, asks_how, chosen_elsewhere};

use super::land::{self, Queued};
use super::{Result, conflict, review};
use crate::Core;
use crate::protocol::audit::AuditEvent;
use crate::protocol::orchestration::TaskId;
use crate::protocol::pr::{CheckState, Merged, PrMerge, PrState, PrStatus, PullRequest};
use crate::protocol::review::{FileChange, ReviewId, ReviewState};
use crate::protocol::team::MergeRule;
use crate::protocol::{ErrorCode, ProtocolError};

/// Who merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    /// The person's Merge press (`pr.merge`).
    Person,
    /// The project's merge agreement (`More.merge`).
    Agreement,
    /// Someone on the server, without Ovra asking (or Ovra's ask whose
    /// answer never came back).
    Server,
}

/// Merges task `task`'s pull request while its branch is at `head`, by
/// the first method the repository allows, with its auto-merge where it
/// has one (the server then merges once its checks and rules pass). One
/// merge at a time per task: a second ask meanwhile is refused.
pub(super) async fn merge(core: &Core, task: &TaskId, head: &str, by: By) -> Result<Merged> {
    let Some((_, holder)) = land::of_task(core, task) else {
        return Err(conflict("this task has no pull request"));
    };
    let Some(pr) = holder.pull_request.clone() else {
        return Err(conflict("this task has no pull request"));
    };
    if pr.pushed != head {
        return Err(conflict(
            "the pull request moved since it was looked at; look at it again",
        ));
    }
    let claim = land::claim_merge(core, task, |l| {
        if l.merged {
            Err(conflict(format!(
                "pull request #{} is merged already",
                pr.number
            )))
        } else if l.queued.is_some() {
            Err(conflict(format!(
                "pull request #{} is set to merge once its checks pass",
                pr.number
            )))
        } else {
            Ok(())
        }
    })?;
    // Asked of the server, it ends here whatever becomes of the caller
    // (a window that goes away): the claim is let go, and what the
    // server did is recorded.
    let (core, task) = (core.clone(), task.clone());
    let merged = tokio::spawn(async move {
        let _claim = claim;
        claimed_merge(&core, &task, &holder, &pr, by).await
    });
    merged
        .await
        .map_err(|e| ProtocolError::new(ErrorCode::Internal, format!("merge: {e}")))?
}

async fn claimed_merge(
    core: &Core,
    task: &TaskId,
    holder: &review::Entry,
    pr: &PullRequest,
    by: By,
) -> Result<Merged> {
    let Some(repo) = pr.repo.clone() else {
        return Err(conflict("the pull request names no repository"));
    };
    let root = core.root(&holder.project)?;
    let forge = core.forge();
    let facts = forge.repo(root.clone(), repo.clone()).await?;
    let Some(method) = facts.methods.first().copied() else {
        return Err(conflict("the repository allows no merge method Ovra knows"));
    };
    let ask = PrMerge {
        method,
        head: pr.pushed.clone(),
        auto: facts.auto_merge,
    };
    let merged = forge.merge(root.clone(), repo, pr.number, ask).await?;
    let queued = merged == Merged::Queued;
    // The decision is in the log as it is made, whenever the server
    // merges.
    let event = AuditEvent::PullRequestMerged {
        review: holder.id.clone(),
        number: pr.number,
        url: pr.url.clone(),
        head: pr.pushed.clone(),
        agreed: by == By::Agreement,
        queued,
    };
    crate::audit::record(core, &holder.project, Some(&holder.session), event);
    if queued {
        land::with(core, task, |l| {
            l.queued = Some(Queued {
                head: pr.pushed.clone(),
                agreed: by == By::Agreement,
            });
        });
        let said = format!(
            "Pull request #{} merges once its checks and the repository's rules pass.",
            pr.number
        );
        super::board::record(core, task, said);
        // Followed until the server merges it.
        super::publish::follow(core, &holder.id);
    } else {
        after(core, task, pr, &pr.pushed, by).await;
        drop_branch(core, root, pr, facts.deletes_branch).await;
    }
    Ok(merged)
}

/// Deletes the merged branch, unless the server does it itself; only at
/// the head that merged (the forge refuses anything but Ovra's branches).
async fn drop_branch(core: &Core, root: std::path::PathBuf, pr: &PullRequest, server_does: bool) {
    if server_does {
        return;
    }
    let gone = core.forge().delete_branch(
        root,
        pr.remote.clone(),
        pr.branch.clone(),
        pr.pushed.clone(),
    );
    let _ = gone.await;
}

/// Task `task`'s pull request merged at `head`: said on its board, and
/// its landed items close as kept, as the work is now in the base branch.
async fn after(core: &Core, task: &TaskId, pr: &PullRequest, head: &str, by: By) {
    land::with(core, task, |l| {
        l.merged = true;
        l.queued = None;
    });
    // An item that worked on after it landed stays open for that work.
    let landed: Vec<ReviewId> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        let Some(t) = guard.tasks.iter().find(|t| &t.id == task) else {
            return;
        };
        guard
            .reviews
            .iter()
            .filter(|r| t.has_session(&r.session))
            .filter(|r| matches!(r.state, ReviewState::Published | ReviewState::Open))
            .filter(|r| {
                r.pull_request
                    .as_ref()
                    .is_some_and(|p| p.branch == pr.branch && p.remote == pr.remote)
            })
            .map(|r| r.id.clone())
            .collect()
    };
    for id in landed {
        let _ = review::update(core, &id, |e| {
            if e.state == ReviewState::Published {
                e.state = ReviewState::Approved;
                e.in_project = true;
            }
            // What merged is what the copy holds as done, as a Keep moves
            // its start: the agent's own push when it is the merged head,
            // else what the item last landed. Nothing of it shows as new
            // work again.
            let pushed = e
                .agent_pushed
                .as_ref()
                .and_then(|p| p.start_for(&pr.remote, &pr.branch, head));
            if let Some(landed) = pushed.or_else(|| e.published_from.clone()) {
                e.workspace.base = landed;
            }
        });
    }
    let said = match by {
        By::Person => format!("Merged pull request #{}, on your Merge.", pr.number),
        By::Agreement => format!(
            "Merged pull request #{}, as the project's merge agreement lets Ovra.",
            pr.number
        ),
        By::Server => format!("Pull request #{} merged on the server.", pr.number),
    };
    super::board::record(core, task, said);
}

/// The pull request of item `id` changed on the server. A merge it was
/// set to finishes; otherwise, under the project's merge agreement, Ovra
/// merges it once its task settled done, it is ready, its checks ran and
/// passed on the head Ovra pushed and the server calls it mergeable.
/// `quiet`: no check has come for long enough that the repository runs
/// none (an empty list read sooner may be checks not yet registered).
pub(super) async fn on_status(core: &Core, id: &ReviewId, quiet: bool) {
    let Some(task) = review::find(core, id)
        .ok()
        .and_then(|e| super::tasks::of_worker(core, &e.session))
    else {
        return;
    };
    let Some((landing, holder)) = land::of_task(core, &task.id) else {
        return;
    };
    let Some(pr) = holder.pull_request.clone().filter(|_| &holder.id == id) else {
        return;
    };
    let Some(status) = pr.status.clone() else {
        return;
    };
    let running = status.checks.iter().any(|c| c.state == CheckState::Pending);
    let ran = landing.ran || (landing.ready && running && status.head == pr.pushed);
    if ran && !landing.ran {
        land::with(core, &task.id, |l| l.ran = true);
    }
    // A read from before Ovra's last push, or a server not caught up with
    // it: nothing to act on, the next read says more. The branch itself
    // decides, so a real move back to an older head is acted on.
    if status.state == PrState::Open
        && landing.earlier(&status.head, &pr.pushed)
        && branch_at(core, &holder, &pr).await.as_deref() == Some(pr.pushed.as_str())
    {
        return;
    }
    land::fixes::on_status(core, &task, &holder, &pr, &status).await;
    land::comments::on_status(core, &task, &holder, &pr, &status).await;
    if let Some(queued) = &landing.queued {
        finish(core, &task.id, &holder, &pr, &status, queued).await;
        return;
    }
    if landing.merged || landing.merging || landing.pushing {
        return;
    }
    // Merged on the server without Ovra, or Ovra's ask whose answer was
    // lost: the work is in the base branch all the same.
    if status.state == PrState::Merged {
        merged_on_server(core, &task.id, &holder, &pr, &status, By::Server).await;
        return;
    }
    if !landing.ready || !landing.settled {
        return;
    }
    if status.state == PrState::Open && status.head != pr.pushed {
        let said = format!(
            "Pull request #{} waits for your Merge: {}.",
            pr.number,
            Risk::NotOvras.said()
        );
        say_once(core, &task.id, &status.head, said);
        return;
    }
    // Checks that passed before a run of this head was seen may be older
    // ones (a draft-time lint) while the run ready starts has not
    // registered: they count only once quiet.
    if !green(&pr, quiet) || !(ran || quiet) {
        return;
    }
    let rule = core
        .project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.more.get(&holder.project).and_then(|m| m.merge));
    let risky = match rule {
        Some(MergeRule::UnlessRisky) => risks_now(core, &holder, &pr).await,
        _ => Vec::new(),
    };
    // Chosen while a merge question waited: it is settled; unset, the
    // person is asked once per project.
    match rule {
        Some(_) if ask::waits(core, &holder.project) => {
            ask::settled(core, &holder.project, None);
        }
        None => ask::ask(core, &task.id, &holder.project),
        Some(_) => {}
    }
    let goes = match rule {
        Some(MergeRule::WhenGreen) => true,
        Some(MergeRule::UnlessRisky) => risky.is_empty(),
        Some(MergeRule::Ask) | None => false,
    };
    if !goes {
        let why: Vec<String> = risky.iter().map(Risk::said).collect();
        let said = if why.is_empty() {
            format!(
                "Pull request #{} is green and waits for your Merge.",
                pr.number
            )
        } else {
            format!(
                "Pull request #{} is green and waits for your Merge: {}.",
                pr.number,
                why.join("; ")
            )
        };
        say_once(core, &task.id, &status.head, said);
        return;
    }
    if let Err(e) = merge(core, &task.id, &status.head, By::Agreement).await {
        let said = format!("Could not merge pull request #{}: {}", pr.number, e.message);
        say_once(core, &task.id, &status.head, said);
    }
}

/// Whether item `id` holds its task's pull request and it waits to merge
/// (`land::waits_to_merge`).
pub(super) fn waits_to_merge(core: &Core, id: &ReviewId) -> bool {
    let state = core.orchestration_state().lock();
    state
        .reviews
        .iter()
        .find(|r| &r.id == id)
        .is_some_and(|r| land::waits_to_merge(&state, r))
}

/// A merge the server was set to do: done once it says merged, dropped
/// when the pull request closed without merging, turned off when what
/// would merge is no longer what was set to merge.
async fn finish(
    core: &Core,
    task: &TaskId,
    holder: &review::Entry,
    pr: &PullRequest,
    status: &PrStatus,
    queued: &Queued,
) {
    match status.state {
        PrState::Open => {
            // A failed check would hold it forever, and nothing could land
            // the fix; someone else's push would merge unseen.
            let failed = status.checks.iter().any(|c| c.state == CheckState::Failed);
            let moved = status.head != queued.head;
            if !(failed || moved) {
                return;
            }
            let why = if moved {
                "someone pushed to it"
            } else {
                "a check failed"
            };
            let off = match (core.root(&holder.project), pr.repo.clone()) {
                (Ok(root), Some(repo)) => core.forge().cancel_merge(root, repo, pr.number).await,
                (Err(e), _) => Err(e),
                (_, None) => Err(conflict("the pull request names no repository")),
            };
            let said = match off {
                Ok(()) => {
                    land::with(core, task, |l| l.queued = None);
                    format!(
                        "Pull request #{} no longer merges by itself: {why}.",
                        pr.number
                    )
                }
                Err(e) => format!(
                    "Pull request #{} is set to merge, but {why}, and Ovra could not turn \
                     the merge off: {}",
                    pr.number, e.message
                ),
            };
            say_once(core, task, &status.head, said);
        }
        PrState::Closed => {
            land::with(core, task, |l| l.queued = None);
            let said = format!("Pull request #{} closed without merging.", pr.number);
            super::board::record(core, task, said);
        }
        PrState::Merged => {
            if status.head != queued.head {
                let said = format!(
                    "Pull request #{} merged at {}, not at the head that was set to merge.",
                    pr.number,
                    status.head.get(..12).unwrap_or(&status.head)
                );
                super::board::record(core, task, said);
            }
            let by = if queued.agreed {
                By::Agreement
            } else {
                By::Person
            };
            merged_on_server(core, task, holder, pr, status, by).await;
        }
    }
}

/// The server says task `task`'s pull request merged: its work closes as
/// kept and Ovra's branch goes where the server does not delete it. Once,
/// under the merge claim.
async fn merged_on_server(
    core: &Core,
    task: &TaskId,
    holder: &review::Entry,
    pr: &PullRequest,
    status: &PrStatus,
    by: By,
) {
    let Ok(_claim) = land::claim_merge(core, task, |l| {
        if l.merged {
            Err(conflict("merged already"))
        } else {
            Ok(())
        }
    }) else {
        return;
    };
    after(core, task, pr, &status.head, by).await;
    if let (Ok(root), Some(repo)) = (core.root(&holder.project), pr.repo.clone()) {
        let facts = core.forge().repo(root.clone(), repo).await;
        // Unknown: the branch stays rather than go unasked.
        let server_does = facts.map_or(true, |f| f.deletes_branch);
        drop_branch(core, root, pr, server_does).await;
    }
}

/// Where pull request `pr`'s branch is on its remote now; `None` when it
/// cannot be read.
async fn branch_at(core: &Core, holder: &review::Entry, pr: &PullRequest) -> Option<String> {
    let root = core.root(&holder.project).ok()?;
    let fetched = core
        .forge()
        .fetch(root, pr.remote.clone(), pr.branch.clone());
    fetched.await.ok()
}

/// Says `said` on the task's board unless it was the last thing said
/// about head `head`.
fn say_once(core: &Core, task: &TaskId, head: &str, said: String) {
    let key = format!("{head}\n{said}");
    let new = land::with(core, task, |l| {
        let new = l.waits_said.as_deref() != Some(key.as_str());
        l.waits_said = Some(key.clone());
        new
    });
    if new == Some(true) {
        super::board::record(core, task, said);
    }
}

/// Open, ready, the status about the head Ovra pushed, mergeable as the
/// server says (GitHub `CLEAN`/`HAS_HOOKS`, GitLab `mergeable`; unknown
/// is not), and every check passed. A skipped check, or none, counts
/// only once `quiet`: right after ready it may be a draft-time run that
/// `if: draft == false` skipped while the run ready starts has not
/// registered yet (GitHub calls a skipped required check passing).
fn green(pr: &PullRequest, quiet: bool) -> bool {
    pr.status.as_ref().is_some_and(|s| {
        let all = |ok: fn(CheckState) -> bool| s.checks.iter().all(|c| ok(c.state));
        let passed = !s.checks.is_empty() && all(|c| c == CheckState::Passed);
        let none_left = all(|c| matches!(c, CheckState::Passed | CheckState::Skipped));
        s.state == PrState::Open
            && !s.draft
            && s.head == pr.pushed
            && matches!(
                s.merge_state.as_deref(),
                Some("CLEAN" | "HAS_HOOKS" | "mergeable")
            )
            && (passed || (none_left && quiet))
    })
}

/// The risks of pull request `pr` as it is on its branch now, read from
/// git: everything from where its first commit was built to the head
/// Ovra pushed, whoever's push put it there (a Keep, `pr.update`, the
/// agent's push), with the leak check's key lines the person called fine
/// left out. Unreadable is a risk of its own.
async fn risks_now(core: &Core, holder: &review::Entry, pr: &PullRequest) -> Vec<Risk> {
    let Some(start) = pr.start.clone() else {
        return vec![Risk::Unread];
    };
    let Ok(root) = core.root(&holder.project) else {
        return vec![Risk::Unread];
    };
    let read = super::warnings::between(core, root, start, pr.pushed.clone(), &holder.keys_fine);
    match read.await {
        Ok((files, warnings)) => {
            let holding = warnings.iter().filter(|w| super::warnings::holds(w));
            risks(&files, holding.count())
        }
        Err(_) => vec![Risk::Unread],
    }
}

/// More files than this make a pull request big.
const MOST_FILES: usize = 30;
/// More changed lines than this make a pull request big.
const MOST_LINES: u64 = 1_000;

/// Why a pull request is risky, one reason each.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Risk {
    /// It changes protected files (agent settings, workflows, hooks).
    Protected(Vec<String>),
    /// It changes what the project depends on or builds with.
    Dependencies(Vec<String>),
    /// It is big.
    Big { files: usize, lines: u64 },
    /// Review found weakened tests, a key and the like.
    Warnings(usize),
    /// Its branch holds a commit Ovra did not push.
    NotOvras,
    /// Ovra could not read what it changes.
    Unread,
}

impl Risk {
    /// The reason as the Merge card says it.
    fn said(&self) -> String {
        match self {
            Self::Protected(paths) => format!("changes protected files: {}", paths.join(", ")),
            Self::Dependencies(paths) => format!("changes dependencies: {}", paths.join(", ")),
            Self::Big { files, lines } => format!("big: {files} files, {lines} changed lines"),
            Self::Warnings(1) => "Review found 1 warning".to_owned(),
            Self::Warnings(n) => format!("Review found {n} warnings"),
            Self::NotOvras => "its branch holds a commit Ovra did not push".to_owned(),
            Self::Unread => "Ovra could not read what it changes".to_owned(),
        }
    }
}

/// The risks of a pull request that changes `files`, with `warnings`
/// that would hold Ovra's own keep. Empty: not risky.
fn risks(files: &[FileChange], warnings: usize) -> Vec<Risk> {
    let mut out = Vec::new();
    let paths = |keep: &dyn Fn(&FileChange) -> bool| -> Vec<String> {
        files
            .iter()
            .filter(|f| keep(f))
            .map(|f| f.path.clone())
            .collect()
    };
    let protected = paths(&|f| f.protected);
    if !protected.is_empty() {
        out.push(Risk::Protected(protected));
    }
    let deps = paths(&|f| {
        let touched = std::iter::once(&f.path).chain(f.from.as_ref());
        touched
            .map(|p| p.rsplit('/').next().unwrap_or(p))
            .any(super::ready::dependency_file)
    });
    if !deps.is_empty() {
        out.push(Risk::Dependencies(deps));
    }
    let lines: u64 = files
        .iter()
        .map(|f| u64::from(f.additions) + u64::from(f.deletions))
        .sum();
    if files.len() > MOST_FILES || lines > MOST_LINES {
        out.push(Risk::Big {
            files: files.len(),
            lines,
        });
    }
    if warnings > 0 {
        out.push(Risk::Warnings(warnings));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::review::{ChangeKind, ChangedBy};

    fn file(path: &str, lines: u32) -> FileChange {
        FileChange {
            path: path.into(),
            kind: ChangeKind::Modified,
            from: None,
            by: ChangedBy::Agent,
            additions: lines,
            deletions: 0,
            blocked: false,
            protected: false,
        }
    }

    #[test]
    fn a_small_plain_change_is_not_risky() {
        let files = [file("src/a.rs", 40), file("src/b.rs", 10)];
        assert_eq!(risks(&files, 0), []);
    }

    #[test]
    fn each_reason_is_named_once() {
        let mut workflow = file(".github/workflows/ci.yml", 2);
        workflow.protected = true;
        let mut moved = file("tools/lock.json", 1);
        moved.from = Some("web/package-lock.json".into());
        let files = [
            workflow,
            file("Cargo.toml", 1),
            file("Cargo.lock", 9),
            moved,
        ];
        let found = risks(&files, 2);
        assert_eq!(
            found,
            [
                Risk::Protected(vec![".github/workflows/ci.yml".into()]),
                Risk::Dependencies(vec![
                    "Cargo.toml".into(),
                    "Cargo.lock".into(),
                    "tools/lock.json".into()
                ]),
                Risk::Warnings(2),
            ]
        );
        let said: Vec<String> = found.iter().map(Risk::said).collect();
        assert_eq!(said[2], "Review found 2 warnings");
    }

    #[test]
    fn more_than_thirty_files_or_a_thousand_lines_is_big() {
        let many: Vec<FileChange> = (0..31).map(|i| file(&format!("f{i}.rs"), 1)).collect();
        assert_eq!(
            risks(&many, 0),
            [Risk::Big {
                files: 31,
                lines: 31
            }]
        );
        let long = [file("a.rs", 600), file("b.rs", 401)];
        assert_eq!(
            risks(&long, 0),
            [Risk::Big {
                files: 2,
                lines: 1_001
            }]
        );
        let edge: Vec<FileChange> = (0..30).map(|i| file(&format!("f{i}.rs"), 1)).collect();
        assert_eq!(risks(&edge, 0), []);
    }
}
