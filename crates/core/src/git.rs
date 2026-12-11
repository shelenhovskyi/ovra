//! `git.*`: checks requests from the git panel and hands them to the
//! [`GitService`](crate::services::GitService). The core adds what needs
//! its state: path checks, the discard snapshot (through `Worktrees`),
//! refusing to switch branches or pull under a direct session, and pull and
//! push through the `Forge` (the only way to the remote).

use crate::Core;
use crate::path::RelPath;
use crate::protocol::fs::FsEvent;
use crate::protocol::git::{GitRequest, GitResponse, HOT_DAYS, HotFile, MAX_HOT_FILES, MAX_LOG};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{Ancestry, GitActivity, RemoteBranch};

/// The longest commit message, in bytes.
const MAX_MESSAGE: usize = 64 * 1024;
/// The most paths one request may name.
const MAX_PATHS: usize = 10_000;

pub(crate) async fn handle(core: &Core, request: GitRequest) -> Result<Response, ProtocolError> {
    let git = core.git_service();
    let ok = || Response::Ok(OkResponse::Ok);
    let answer = |r: GitResponse| Response::Git(r);
    Ok(match request {
        GitRequest::Status { project, session } => answer(
            match git.status(core.folder(&project, session.as_ref())?).await? {
                Some(status) => GitResponse::Status(status),
                None => GitResponse::NoRepo,
            },
        ),
        GitRequest::Init { project } => {
            git.init(core.root(&project)?).await?;
            // The fs watcher only follows repositories it saw at the start.
            core.emit(FsEvent::GitChanged { project });
            ok()
        }
        GitRequest::Stage { project, paths } => {
            git.stage(core.root(&project)?, paths_of(&paths)?).await?;
            ok()
        }
        GitRequest::Unstage { project, paths } => {
            git.unstage(core.root(&project)?, paths_of(&paths)?).await?;
            ok()
        }
        GitRequest::StageHunk {
            project,
            path,
            hunk,
            unstage,
        } => {
            hunk.check()?;
            let root = core.root(&project)?;
            git.stage_hunk(root, path_of(&path)?, hunk, unstage).await?;
            ok()
        }
        GitRequest::Discard { project, paths } => {
            let (root, paths) = (core.root(&project)?, paths_of(&paths)?);
            let undo = core.worktrees().snapshot(root.clone()).await?;
            git.discard(root, paths).await?;
            answer(GitResponse::Discarded { undo })
        }
        GitRequest::UndoDiscard {
            project,
            undo,
            paths,
        } => {
            if !is_commit_id(&undo) {
                return Err(bad("not a snapshot id"));
            }
            let (root, paths) = (core.root(&project)?, paths_of(&paths)?);
            core.worktrees().restore(root, undo, paths).await?;
            ok()
        }
        GitRequest::Commit {
            project,
            message,
            amend,
        } => {
            // An empty message keeps the last one when amending.
            if (message.trim().is_empty() && !amend) || message.len() > MAX_MESSAGE {
                return Err(bad(format!(
                    "the commit message must have 1 to {MAX_MESSAGE} bytes"
                )));
            }
            let committed = git.commit(core.root(&project)?, message, amend).await?;
            // A kept agent's change that went into it can no longer be undone.
            crate::orchestration::end_committed_keeps(core, &project).await;
            answer(GitResponse::Committed(committed))
        }
        GitRequest::Branches { project, session } => answer(GitResponse::Branches {
            branches: git
                .branches(core.folder(&project, session.as_ref())?)
                .await?,
        }),
        GitRequest::Switch { project, branch } => {
            check_branch_name(&branch)?;
            if core.sessions().direct_writer(&project, None) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "an agent session is changing this project's files; \
                     switch branches when it has ended",
                ));
            }
            git.switch(core.root(&project)?, branch).await?;
            ok()
        }
        GitRequest::Cancel { project } => {
            git.cancel(core.root(&project)?).await?;
            ok()
        }
        GitRequest::CreateBranch {
            project,
            name,
            switch,
        } => {
            check_branch_name(&name)?;
            git.create_branch(core.root(&project)?, name, switch)
                .await?;
            ok()
        }
        GitRequest::Diff {
            project,
            path,
            staged,
            session,
        } => answer(GitResponse::Diff(
            git.diff(
                core.folder(&project, session.as_ref())?,
                path_of(&path)?,
                staged,
            )
            .await?,
        )),
        GitRequest::Show {
            project,
            path,
            rev,
            session,
        } => answer(GitResponse::File(
            git.show(
                core.folder(&project, session.as_ref())?,
                path_of(&path)?,
                rev,
            )
            .await?,
        )),
        GitRequest::Blame {
            project,
            path,
            session,
        } => answer(GitResponse::Blame(
            git.blame(core.folder(&project, session.as_ref())?, path_of(&path)?)
                .await?,
        )),
        GitRequest::Log {
            project,
            limit,
            session,
        } => answer(GitResponse::Log {
            commits: git
                .log(
                    core.folder(&project, session.as_ref())?,
                    limit.clamp(1, MAX_LOG),
                )
                .await?,
        }),
        GitRequest::HotFiles { project } => {
            let now = i64::try_from(crate::agents::now_ms() / 1000).unwrap_or(i64::MAX);
            let since = now.saturating_sub(HOT_DAYS * 24 * 60 * 60);
            let activity = git.activity(core.root(&project)?, since).await?;
            answer(GitResponse::HotFiles {
                files: hot_files(&activity),
            })
        }
        GitRequest::Pulled { project } => {
            answer(GitResponse::Pulled(git.pulled(core.root(&project)?).await?))
        }
        GitRequest::Pull { project } => {
            refuse_under_direct_session(core, &project)?;
            let root = core.root(&project)?;
            let _syncing = core.syncing_remote(&project).await;
            let (expect, _) = upstream(core, &root).await?;
            let RemoteBranch { remote, branch } = expect.clone();
            let commit = core
                .forge()
                .fetch(root.clone(), remote.clone(), branch.clone())
                .await?;
            match git
                .record_upstream(root.clone(), expect.clone(), commit.clone())
                .await?
                .ancestry
            {
                Ancestry::Has => {}
                Ancestry::Diverged => return Err(diverged(&remote, &branch)),
                Ancestry::Behind => {
                    // The fetch may have taken a while: a session may have started.
                    refuse_under_direct_session(core, &project)?;
                    git.fast_forward(root, expect, commit).await?;
                }
            }
            ok()
        }
        GitRequest::Fetch { project } => {
            // Only refs move, so a direct session may run meanwhile.
            let root = core.root(&project)?;
            let _syncing = core.syncing_remote(&project).await;
            let (expect, _) = upstream(core, &root).await?;
            let RemoteBranch { remote, branch } = expect.clone();
            let commit = core.forge().fetch(root.clone(), remote, branch).await?;
            // The watcher follows the index and HEAD, not remote refs; a
            // fetch that found nothing new changes nothing to show.
            if git.record_upstream(root, expect, commit).await?.moved {
                core.emit(FsEvent::GitChanged { project });
            }
            ok()
        }
        GitRequest::Push { project } => {
            let root = core.root(&project)?;
            let _syncing = core.syncing_remote(&project).await;
            let (expect, head) = upstream(core, &root).await?;
            let RemoteBranch { remote, branch } = expect.clone();
            let forge = core.forge();
            // Where the remote branch is now: the push goes only on top of it.
            let there = forge
                .fetch(root.clone(), remote.clone(), branch.clone())
                .await?;
            let ancestry = git.record_upstream(root.clone(), expect.clone(), there.clone());
            if ancestry.await?.ancestry != Ancestry::Has {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!(
                        "{remote}/{branch} has new commits that this branch lacks: \
                         get them first, then send"
                    ),
                ));
            }
            let pushed = forge
                .push(
                    root.clone(),
                    remote.clone(),
                    head.clone(),
                    branch.clone(),
                    Some(there),
                )
                .await;
            if let Err(e) = pushed {
                return Err(match e.code {
                    ErrorCode::Conflict => ProtocolError::new(
                        ErrorCode::Conflict,
                        format!(
                            "{remote}/{branch} changed while sending: get its new commits, \
                             then send again"
                        ),
                    ),
                    _ => e,
                });
            }
            git.record_upstream(root, expect, head).await?;
            ok()
        }
        GitRequest::Publish { project } => {
            let root = core.root(&project)?;
            let status = git.status(root.clone()).await?;
            let status = status.ok_or_else(|| bad("this project is not a git repository"))?;
            let branch = status
                .branch
                .ok_or_else(|| bad("HEAD is not on a branch; switch to one first"))?;
            let head = status
                .head
                .ok_or_else(|| bad("the branch has no commits yet; commit first"))?;
            if status.upstream.is_some() || git.upstream(root.clone()).await?.is_some() {
                return Err(bad(
                    "this branch is connected to a remote branch already; send its commits",
                ));
            }
            check_branch_name(&branch)?;
            let remote = status.publish_to.ok_or_else(|| {
                bad(
                    "this repository has no remote to send to; add one in a terminal \
                     (git remote add)",
                )
            })?;
            // No commit as the remote branch's last one: it must not exist yet.
            let pushed = core
                .forge()
                .push(
                    root.clone(),
                    remote.clone(),
                    head.clone(),
                    branch.clone(),
                    None,
                )
                .await;
            if let Err(e) = pushed {
                return Err(match e.code {
                    ErrorCode::Conflict => ProtocolError::new(
                        ErrorCode::Conflict,
                        format!(
                            "{remote} has a branch named {branch} already: give this branch \
                             another name, or connect the two in a terminal (git branch -u)"
                        ),
                    ),
                    _ => e,
                });
            }
            // Sent already: say so, and how to connect it by hand.
            let connected = git
                .set_upstream(root, branch.clone(), remote.clone(), head)
                .await;
            if let Err(e) = connected {
                return Err(ProtocolError::new(
                    e.code,
                    format!(
                        "sent to {remote}/{branch}, but could not connect the two: {}; connect \
                         them in a terminal (git branch -u {remote}/{branch})",
                        e.message
                    ),
                ));
            }
            ok()
        }
    })
}

fn refuse_under_direct_session(core: &Core, project: &ProjectId) -> Result<(), ProtocolError> {
    if core.sessions().direct_writer(project, None) {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "an agent session is changing this project's files; \
             get new commits when it has ended",
        ));
    }
    Ok(())
}

fn diverged(remote: &str, branch: &str) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Conflict,
        format!(
            "this branch and {remote}/{branch} both have new commits: \
             merge or rebase them in a terminal"
        ),
    )
}

/// The current branch's upstream on its remote, and HEAD's commit.
async fn upstream(
    core: &Core,
    root: &std::path::Path,
) -> Result<(RemoteBranch, String), ProtocolError> {
    let git = core.git_service();
    let not_connected =
        || bad("this branch is not connected to a branch on a remote; publish it first");
    let upstream = git
        .upstream(root.to_path_buf())
        .await?
        .ok_or_else(not_connected)?;
    let status = git.status(root.to_path_buf()).await?;
    let head = status.and_then(|s| s.head).ok_or_else(not_connected)?;
    Ok((upstream, head))
}

fn bad(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

/// A file or folder in the project, never the root itself, anything in a
/// `.git` folder, or a name with control characters.
fn path_of(raw: &str) -> Result<RelPath, ProtocolError> {
    let path = RelPath::parse(raw)?;
    if path.is_root() {
        return Err(bad("name a file or folder, not the project root"));
    }
    if raw.chars().any(char::is_control) {
        return Err(bad(format!("path {raw:?} contains a control character")));
    }
    // Also a nested repository's `.git`, such as `vendor/lib/.git/config`.
    if path
        .as_str()
        .split('/')
        .any(|s| s.eq_ignore_ascii_case(".git"))
    {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("path {raw:?} is inside .git"),
        ));
    }
    Ok(path)
}

fn paths_of(raw: &[String]) -> Result<Vec<RelPath>, ProtocolError> {
    if raw.is_empty() || raw.len() > MAX_PATHS {
        return Err(bad(format!("name 1 to {MAX_PATHS} paths")));
    }
    raw.iter().map(|p| path_of(p)).collect()
}

/// Rejects what git would read as an option or a revision expression;
/// the service asks git for the rest (`check-ref-format --branch`).
fn check_branch_name(name: &str) -> Result<(), ProtocolError> {
    if name.is_empty() || name.len() > 255 || name.starts_with('-') || name.contains(['\0', '\n']) {
        return Err(bad(format!("{name:?} is not a valid branch name")));
    }
    Ok(())
}

fn is_commit_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The files the most commits of `activity` changed, most first, then by
/// path; at most [`MAX_HOT_FILES`].
fn hot_files(activity: &GitActivity) -> Vec<HotFile> {
    let mut counts = std::collections::BTreeMap::<&str, u32>::new();
    for commit in &activity.commits {
        for file in &commit.files {
            *counts.entry(file.path.as_str()).or_default() += 1;
        }
    }
    let mut files: Vec<HotFile> = counts
        .into_iter()
        .map(|(path, commits)| HotFile {
            path: path.to_owned(),
            commits,
        })
        .collect();
    files.sort_by(|a, b| b.commits.cmp(&a.commits).then_with(|| a.path.cmp(&b.path)));
    files.truncate(MAX_HOT_FILES);
    files
}

#[cfg(test)]
mod tests;
