//! Merging a task's pull request (ADR 0045, `docs/specs/pr-first.md`,
//! "Merging: the agreement"): on the person's Merge press, or by itself
//! where the project's merge agreement lets it, only at the head that was
//! looked at, by the repository's own method, never past its rules; and
//! the one rule that calls a pull request risky, so that under
//! `unless_risky` Ovra leaves it to the person's press and says why.

use super::{Result, conflict, land, review};
use crate::Core;
use crate::protocol::audit::AuditEvent;
use crate::protocol::orchestration::TaskId;
use crate::protocol::pr::{CheckState, Merged, PrMerge, PrState, PullRequest};
use crate::protocol::review::{FileChange, ReviewId, ReviewState};
use crate::protocol::team::MergeRule;

/// Who merges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    /// The person's Merge press (`pr.merge`).
    Person,
    /// The project's merge agreement (`More.merge`).
    Agreement,
}

/// Merges task `task`'s pull request while its branch is at `head`, by
/// the first method the repository allows, with its auto-merge where it
/// has one (the server then merges once its checks and rules pass).
pub(super) async fn merge(core: &Core, task: &TaskId, head: &str, by: By) -> Result<Merged> {
    let Some((landing, holder)) = land::of_task(core, task) else {
        return Err(conflict("this task has no pull request"));
    };
    let Some(pr) = holder.pull_request.clone() else {
        return Err(conflict("this task has no pull request"));
    };
    if landing.merged {
        return Err(conflict(format!(
            "pull request #{} is merged already",
            pr.number
        )));
    }
    if pr.pushed != head {
        return Err(conflict(
            "the pull request moved since it was looked at; look at it again",
        ));
    }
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
        head: head.to_owned(),
        auto: facts.auto_merge,
    };
    let merged = forge.merge(root.clone(), repo, pr.number, ask).await?;
    match merged {
        Merged::Now => {
            after(core, task, &holder, &pr, by).await;
            // The server deletes it itself where the repository says so.
            if !facts.deletes_branch {
                let gone = forge.delete_branch(
                    root,
                    pr.remote.clone(),
                    pr.branch.clone(),
                    head.to_owned(),
                );
                let _ = gone.await;
            }
        }
        Merged::Queued => {
            let said = format!(
                "Pull request #{} merges once its checks and the repository's rules pass.",
                pr.number
            );
            super::board::record(core, task, said);
        }
    }
    Ok(merged)
}

/// Task `task`'s pull request merged: recorded, said on its board, and
/// its landed items close as kept, as the work is now in the base branch.
async fn after(core: &Core, task: &TaskId, holder: &review::Entry, pr: &PullRequest, by: By) {
    land::change(core, task, |l| l.merged = true);
    let event = AuditEvent::PullRequestMerged {
        review: holder.id.clone(),
        number: pr.number,
        url: pr.url.clone(),
        head: pr.pushed.clone(),
        agreed: by == By::Agreement,
    };
    crate::audit::record(core, &holder.project, Some(&holder.session), event);
    let landed: Vec<ReviewId> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        let Some(t) = guard.tasks.iter().find(|t| &t.id == task) else {
            return;
        };
        guard
            .reviews
            .iter()
            .filter(|r| t.has_session(&r.session) && r.state == ReviewState::Published)
            .filter(|r| {
                r.pull_request
                    .as_ref()
                    .is_some_and(|p| p.branch == pr.branch)
            })
            .map(|r| r.id.clone())
            .collect()
    };
    for id in landed {
        let _ = review::update(core, &id, |e| {
            e.state = ReviewState::Approved;
            e.in_project = true;
            // What landed is what the copy holds as done, as a Keep moves
            // its start: nothing of it shows as new work again.
            if let Some(landed) = e.published_from.clone() {
                e.workspace.base = landed;
            }
        });
    }
    let how = match by {
        By::Person => "on your Merge",
        By::Agreement => "as the project's merge agreement lets Ovra",
    };
    super::board::record(
        core,
        task,
        format!("Merged pull request #{}, {how}.", pr.number),
    );
}

/// The pull request of item `id` changed on the server: under the
/// project's merge agreement, Ovra merges it once its task is done, it is
/// ready, its checks passed and the server calls it mergeable.
pub(super) async fn on_status(core: &Core, id: &ReviewId) {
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
    if !landing.ready || landing.merged || !green(&pr) {
        return;
    }
    let rule = core
        .project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.more.get(&holder.project).and_then(|m| m.merge));
    let foreign = pr.status.as_ref().is_some_and(|s| s.head != pr.pushed);
    let risky = risks(&landing.files, landing.warnings, foreign);
    let goes = match rule {
        Some(MergeRule::WhenGreen) => true,
        Some(MergeRule::UnlessRisky) => risky.is_empty(),
        Some(MergeRule::Ask) | None => false,
    };
    if !goes {
        if !landing.waits_said {
            land::change(core, &task.id, |l| l.waits_said = true);
            let why: Vec<String> = risky.iter().map(Risk::said).collect();
            let said = if why.is_empty() || rule != Some(MergeRule::UnlessRisky) {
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
            super::board::record(core, &task.id, said);
        }
        return;
    }
    if let Err(e) = merge(core, &task.id, &pr.pushed, By::Agreement).await {
        let said = format!("Could not merge pull request #{}: {}", pr.number, e.message);
        super::board::record(core, &task.id, said);
    }
}

/// Open, ready, every check passed or skipped, and mergeable as the server
/// says (GitHub `CLEAN`/`HAS_HOOKS`, GitLab `mergeable`); unknown is not.
fn green(pr: &PullRequest) -> bool {
    pr.status.as_ref().is_some_and(|s| {
        s.state == PrState::Open
            && !s.draft
            && s.checks
                .iter()
                .all(|c| matches!(c.state, CheckState::Passed | CheckState::Skipped))
            && matches!(
                s.merge_state.as_deref(),
                Some("CLEAN" | "HAS_HOOKS" | "mergeable")
            )
    })
}

/// More files than this make a pull request big.
const MOST_FILES: usize = 30;
/// More changed lines than this make a pull request big.
const MOST_LINES: u64 = 1_000;

/// Why a pull request is risky, one reason each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Risk {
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
}

impl Risk {
    /// The reason as the Merge card says it.
    pub(super) fn said(&self) -> String {
        match self {
            Self::Protected(paths) => format!("changes protected files: {}", paths.join(", ")),
            Self::Dependencies(paths) => format!("changes dependencies: {}", paths.join(", ")),
            Self::Big { files, lines } => format!("big: {files} files, {lines} changed lines"),
            Self::Warnings(1) => "Review found 1 warning".to_owned(),
            Self::Warnings(n) => format!("Review found {n} warnings"),
            Self::NotOvras => "its branch holds a commit Ovra did not push".to_owned(),
        }
    }
}

/// The risks of a pull request that changes `files`, with `warnings`
/// from Review, and `foreign` when its branch holds a commit Ovra did not
/// push. Empty: not risky.
pub(super) fn risks(files: &[FileChange], warnings: usize, foreign: bool) -> Vec<Risk> {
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
    if foreign {
        out.push(Risk::NotOvras);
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
        assert_eq!(risks(&files, 0, false), []);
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
        let found = risks(&files, 2, true);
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
                Risk::NotOvras,
            ]
        );
        let said: Vec<String> = found.iter().map(Risk::said).collect();
        assert_eq!(said[3], "its branch holds a commit Ovra did not push");
    }

    #[test]
    fn more_than_thirty_files_or_a_thousand_lines_is_big() {
        let many: Vec<FileChange> = (0..31).map(|i| file(&format!("f{i}.rs"), 1)).collect();
        assert_eq!(
            risks(&many, 0, false),
            [Risk::Big {
                files: 31,
                lines: 31
            }]
        );
        let long = [file("a.rs", 600), file("b.rs", 401)];
        assert_eq!(
            risks(&long, 0, false),
            [Risk::Big {
                files: 2,
                lines: 1_001
            }]
        );
        let edge: Vec<FileChange> = (0..30).map(|i| file(&format!("f{i}.rs"), 1)).collect();
        assert_eq!(risks(&edge, 0, false), []);
    }
}
