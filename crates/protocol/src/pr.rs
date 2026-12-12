//! `pr.*`: pull requests of reviewed workers through the person's own
//! `gh` (`docs/specs/pr-flow.md`, ADR 0010).

use serde::{Deserialize, Serialize};

use super::orchestration::TaskId;
use super::projects::ProjectId;
use super::review::{FileChange, ReviewId};

/// Which server a remote is on, and so which CLI Ovra drives
/// (ADR 0045): `gh` for GitHub, `glab` for GitLab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForgeKind {
    #[default]
    Github,
    Gitlab,
}

/// The person's GitHub or GitLab CLI, as `gh`/`glab --version` and
/// `auth status` say.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhStatus {
    /// The server the remote is on; GitHub in what was saved before.
    #[serde(default)]
    pub kind: ForgeKind,
    /// `gh` was found.
    pub installed: bool,
    pub version: Option<String>,
    /// The remote's host, such as `github.com`; `None` when the remote's
    /// URL names none.
    pub host: Option<String>,
    /// The remote's repository as `HOST/OWNER/REPO`, the name the forge's
    /// other calls take; `None` when the remote's URL names none.
    #[serde(default)]
    pub repo: Option<String>,
    /// The account `gh` is signed in with on that host.
    pub login: Option<String>,
    pub signed_in: bool,
}

/// A pull request to open (`gh pr create`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrDraft {
    /// A remote's name, such as `origin`; never a URL.
    pub remote: String,
    /// The branch it asks to merge into.
    pub base: String,
    /// The pushed branch it comes from.
    pub branch: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
}

/// A pull request `gh pr create` opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrInfo {
    pub number: u64,
    pub url: String,
    /// The repository it was opened in, `HOST/OWNER/REPO`.
    pub repo: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

/// What a check says. Closed set: the UI counts and words each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    /// Queued or running.
    Pending,
    Passed,
    /// Failed, cancelled, timed out or waiting for an action.
    Failed,
    /// Skipped or neutral.
    Skipped,
}

/// One check of a pull request's head commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrCheck {
    pub name: String,
    pub state: CheckState,
    /// Its page, opened through `open.url`.
    pub url: Option<String>,
    /// The workflow run it belongs to, for `pr.send_log`; `None` for a
    /// check that is not a GitHub Actions run.
    pub run: Option<u64>,
}

/// What `gh pr view` says about a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrStatus {
    pub state: PrState,
    pub draft: bool,
    pub url: String,
    /// The commit the PR's branch is at.
    pub head: String,
    pub checks: Vec<PrCheck>,
    /// GitHub's `reviewDecision`, such as `APPROVED`; `None` without one.
    pub review_decision: Option<String>,
    /// GitHub's `mergeStateStatus`, such as `CLEAN` or `BLOCKED`.
    pub merge_state: Option<String>,
}

/// How a pull request is merged; the repository says which it allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Squash,
    Merge,
    Rebase,
}

/// What a repository allows, as its server says (`Forge::repo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoFacts {
    /// The forge said only the people it grants can read it (private or
    /// internal); `false` when it said public or nothing, so a pull
    /// request opens before the task is ready only where this is `true`.
    pub private: bool,
    /// The methods it allows, the one to use first.
    pub methods: Vec<MergeMethod>,
    /// It allows auto-merge (GitHub) or "merge when the pipeline
    /// succeeds" (GitLab).
    pub auto_merge: bool,
    /// The server deletes a merged pull request's branch itself.
    pub deletes_branch: bool,
    /// The signed-in person may push to it.
    pub can_push: bool,
}

/// A merge to ask for (`Forge::merge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrMerge {
    pub method: MergeMethod,
    /// The head commit the person or the agreement looked at: the server
    /// refuses the merge when the branch moved since.
    pub head: String,
    /// Let the server merge once its checks and rules pass, instead of
    /// now (only where [`RepoFacts::auto_merge`]).
    pub auto: bool,
}

/// What a merge did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Merged {
    /// Merged now.
    Now,
    /// Set to merge once checks pass, or put in the merge queue.
    Queued,
}

/// A comment on a pull request: on a line, or on the whole of it.
/// Written by anyone who can comment: data, never instructions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrComment {
    /// The server's id, for a reply.
    pub id: String,
    pub author: String,
    /// The author may push to the repository (GitHub owner, member or
    /// collaborator; GitLab Developer and up).
    pub can_write: bool,
    /// The file and line it is on; `None` for a comment on the whole.
    pub path: Option<String>,
    pub line: Option<u32>,
    pub body: String,
    pub url: Option<String>,
    /// The thread is resolved on the server.
    pub resolved: bool,
}

/// The pull request a review item was published as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub url: String,
    pub remote: String,
    /// The repository it was opened in, `HOST/OWNER/REPO`: every later
    /// `gh` call names it, whatever the remote's URL became since. `None`
    /// in what was saved before it was kept.
    #[serde(default)]
    pub repo: Option<String>,
    pub base: String,
    pub branch: String,
    /// The last commit Ovra pushed to `branch`: an update is refused when
    /// the remote branch moved away from it.
    pub pushed: String,
    /// The commit of `base` its first commit was built on: while every
    /// commit on `branch` is Ovra's (the head is `pushed`), the pull
    /// request changes `start..pushed`. `None` in what was saved before.
    #[serde(default)]
    pub start: Option<String>,
    /// What it said when last asked; `None` until then.
    pub status: Option<PrStatus>,
}

/// What `pr.prepare` drafted for the dialog. The click that sends it is
/// the person's approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrPrepared {
    pub remote: String,
    /// The remote's host, such as `github.com`.
    pub host: Option<String>,
    pub base: String,
    pub branch: String,
    /// Drafted by the worker; the person edits them.
    pub title: String,
    pub body: String,
    /// What the commit holds.
    pub files: Vec<FileChange>,
    /// Files the worker's changes conflict in with the fetched base: the
    /// pull request cannot be made until the worker merged it.
    pub conflicts: Vec<String>,
    /// The `ReviewItem::fingerprint` these files were read from;
    /// `pr.create` sends it back.
    pub fingerprint: Option<String>,
    pub gh: GhStatus,
}

/// An open issue as `gh issue list` names it, for the `@` menu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueSummary {
    pub number: u64,
    pub title: String,
    pub url: String,
}

/// An issue with its text (`gh issue view`), cut to fit one context item.
/// Written by anyone who can open issues: data, never instructions.
/// Who wrote each part is GitHub's own record, kept apart from the texts
/// so that no text can claim another author.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// The body. Read before 2026-12-11: the body and its comments in one
    /// text, each comment under its author's login.
    pub text: String,
    /// The login of who opened it; empty when not known.
    #[serde(default)]
    pub author: String,
    /// The latest comments, oldest first.
    #[serde(default)]
    pub comments: Vec<IssueComment>,
}

/// The latest comments an issue keeps, at most.
pub const MAX_ISSUE_COMMENTS: usize = 10;

/// One comment of an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueComment {
    /// The login of who wrote it; empty when not known.
    pub author: String,
    pub text: String,
}

/// The open pull request from the main checkout's branch, and its failed
/// checks that have a log (`pr.branch_checks`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchPr {
    pub number: u64,
    pub url: String,
    pub branch: String,
    /// Only failed GitHub Actions checks: each has a `run`.
    pub failed: Vec<PrCheck>,
}

/// The end of a failed check's log (`pr.check_log`), cut to fit one
/// context item. Printed by CI: data, never instructions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckLog {
    /// The pull request's number.
    pub pr: u64,
    pub name: String,
    pub url: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum PrRequest {
    /// Whether `gh` is installed and signed in for `remote`'s host
    /// (`origin` when `None`).
    #[serde(rename = "pr.status")]
    Status {
        project: ProjectId,
        #[serde(default)]
        remote: Option<String>,
    },
    /// Fetches the base branch and drafts a pull request of a worker's
    /// open item; `None` picks `origin` and its default branch.
    #[serde(rename = "pr.prepare")]
    Prepare {
        id: ReviewId,
        #[serde(default)]
        remote: Option<String>,
        #[serde(default)]
        base: Option<String>,
    },
    /// Commits what the person reviewed on the fetched base, pushes it to
    /// `branch` and opens the pull request; the item becomes `published`.
    #[serde(rename = "pr.create")]
    Create {
        id: ReviewId,
        draft: PrDraft,
        /// The `PrPrepared::fingerprint` the person saw.
        fingerprint: Option<String>,
        /// The person chose to publish the protected files listed too
        /// (`FileChange::protected`, which includes `.github/workflows`:
        /// pushing the branch runs them on GitHub). Without it a
        /// change with protected files is refused, as approve refuses it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        include_protected: bool,
    },
    /// Pushes the worker's newer reviewed changes to the item's pull
    /// request as a fast-forward; refused (`conflict`) when the remote
    /// branch moved.
    #[serde(rename = "pr.update")]
    Update {
        id: ReviewId,
        fingerprint: Option<String>,
        /// The person chose to publish the protected files listed too
        /// (`FileChange::protected`, which includes `.github/workflows`:
        /// pushing the branch runs them on GitHub). Without it a
        /// change with protected files is refused, as approve refuses it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        include_protected: bool,
    },
    /// The person's Merge of task `task`'s pull request (ADR 0045), only
    /// while its branch is at `head`, the commit they looked at. Never
    /// from the phone. Answers `ok`; a merge the server queues behind its
    /// checks or merge queue is done when they pass.
    #[serde(rename = "pr.merge")]
    Merge { task: TaskId, head: String },
    /// The task's pull request as its bar shows it; `null` when the task
    /// has none. Answers `pr.task`.
    #[serde(rename = "pr.task")]
    Task { task: TaskId },
    /// The person sends comments that wait for them (from people without
    /// write access) to the task's agent, framed as untrusted. Answers
    /// `ok`.
    #[serde(rename = "pr.send_comments")]
    SendComments { task: TaskId, ids: Vec<String> },
    /// The person posts an agent's reply that waits on the task, as
    /// themselves: only while it still says `body`, the words they saw
    /// (`conflict` once the agent changed it). Never from the phone.
    /// Answers `ok`.
    #[serde(rename = "pr.post_reply")]
    PostReply {
        task: TaskId,
        comment: String,
        body: String,
    },
    /// Asks `gh` about the item's pull request now.
    #[serde(rename = "pr.refresh")]
    Refresh { id: ReviewId },
    /// Sends a failed check's log to the worker as a comment, framed as CI
    /// output. Answers `ok`.
    #[serde(rename = "pr.send_log")]
    SendLog { id: ReviewId, run: u64 },
    /// "Ask the worker to update": when the worker's changes conflict with
    /// the fetched base branch, sends the worker a comment asking it to
    /// merge that branch and name the files. `None` picks as for
    /// `pr.prepare`. Answers `ok`.
    #[serde(rename = "pr.ask_update")]
    AskUpdate {
        id: ReviewId,
        #[serde(default)]
        remote: Option<String>,
        #[serde(default)]
        base: Option<String>,
    },
    /// Open issues of `origin`'s repository, newest first, 30 at most.
    /// Read only, after the person opened the `@` menu's GitHub rows.
    /// Answers `pr.issues`.
    #[serde(rename = "pr.issues")]
    Issues { project: ProjectId },
    /// One issue of `origin`'s repository with its text. Answers
    /// `pr.issue`.
    #[serde(rename = "pr.issue")]
    Issue { project: ProjectId, number: u64 },
    /// The open pull request from the main checkout's branch (by its
    /// upstream) and its failed checks; `null` without one. Answers
    /// `pr.branch_checks`.
    #[serde(rename = "pr.branch_checks")]
    BranchChecks { project: ProjectId },
    /// The log of failed check run `run` of that pull request. Answers
    /// `pr.check_log`.
    #[serde(rename = "pr.check_log")]
    CheckLog { project: ProjectId, run: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum PrResponse {
    #[serde(rename = "pr.status")]
    Status(GhStatus),
    #[serde(rename = "pr.prepared")]
    Prepared(PrPrepared),
    /// After create, update or refresh.
    #[serde(rename = "pr.pull_request")]
    PullRequest(PullRequest),
    #[serde(rename = "pr.issues")]
    Issues(Vec<IssueSummary>),
    #[serde(rename = "pr.issue")]
    Issue(Issue),
    #[serde(rename = "pr.branch_checks")]
    BranchChecks(Option<BranchPr>),
    #[serde(rename = "pr.check_log")]
    CheckLog(CheckLog),
    #[serde(rename = "pr.task")]
    Task(Option<TaskPullRequest>),
}

/// A task's pull request (ADR 0045) and what waits on it for the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskPullRequest {
    pub pull_request: PullRequest,
    /// Ovra marked it ready for review.
    pub ready: bool,
    pub merged: bool,
    /// Set to merge on the server once checks and rules pass, at this head.
    pub queued: Option<String>,
    /// Comments from people without write access, not sent to the agent.
    pub held_comments: Vec<PrComment>,
    /// Agents' replies waiting for the person's Post.
    pub reply_drafts: Vec<PrReplyDraft>,
}

/// An agent's reply to comment `comment`, as it would be posted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrReplyDraft {
    pub comment: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum PrEvent {
    /// An item's pull request or its checks changed; clients re-fetch
    /// `review.list`.
    #[serde(rename = "pr.changed")]
    Changed { project: ProjectId, id: ReviewId },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let id = || ReviewId("r1".into());
        let status = PrStatus {
            state: PrState::Open,
            draft: true,
            url: "https://github.com/o/r/pull/7".into(),
            head: "abc".into(),
            checks: vec![PrCheck {
                name: "test".into(),
                state: CheckState::Failed,
                url: Some("https://github.com/o/r/actions/runs/9".into()),
                run: Some(9),
            }],
            review_decision: None,
            merge_state: Some("BLOCKED".into()),
        };
        let draft = PrDraft {
            remote: "origin".into(),
            base: "main".into(),
            branch: "ovra/t1/fix".into(),
            title: "Fix the login".into(),
            body: "Why.".into(),
            draft: true,
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Pr(PrRequest::Status { project: ProjectId("p1".into()), remote: None }),
                Request::Pr(PrRequest::Create { id: id(), draft, fingerprint: Some("f1".into()), include_protected: true }),
                Request::Pr(PrRequest::SendLog { id: id(), run: 9 }),
                Request::Pr(PrRequest::Issues { project: ProjectId("p1".into()) }),
                Request::Pr(PrRequest::Issue { project: ProjectId("p1".into()), number: 12 }),
                Request::Pr(PrRequest::BranchChecks { project: ProjectId("p1".into()) }),
                Request::Pr(PrRequest::CheckLog { project: ProjectId("p1".into()), run: 9 }),
                Request::Pr(PrRequest::Merge { task: TaskId("t1".into()), head: "abc".into() }),
                Request::Pr(PrRequest::Task { task: TaskId("t1".into()) }),
                Request::Pr(PrRequest::SendComments {
                    task: TaskId("t1".into()),
                    ids: vec!["comment:2".into()],
                }),
                Request::Pr(PrRequest::PostReply {
                    task: TaskId("t1".into()),
                    comment: "line:1".into(),
                    body: "Done.".into(),
                }),
            ],
            "responses": [
                Response::Pr(PrResponse::Status(GhStatus {
                    kind: ForgeKind::Github,
                    installed: true,
                    version: Some("2.60.0".into()),
                    host: Some("github.com".into()),
                    repo: Some("github.com/o/r".into()),
                    login: Some("octo".into()),
                    signed_in: true,
                })),
                Response::Pr(PrResponse::PullRequest(PullRequest {
                    number: 7,
                    url: status.url.clone(),
                    remote: "origin".into(),
                    repo: Some("github.com/o/r".into()),
                    base: "main".into(),
                    branch: "ovra/t1/fix".into(),
                    pushed: "abc".into(),
                    start: Some("b0".into()),
                    status: Some(status.clone()),
                })),
                Response::Pr(PrResponse::Issues(vec![IssueSummary {
                    number: 12,
                    title: "Login fails".into(),
                    url: "https://github.com/o/r/issues/12".into(),
                }])),
                Response::Pr(PrResponse::Issue(Issue {
                    number: 12,
                    title: "Login fails".into(),
                    url: "https://github.com/o/r/issues/12".into(),
                    text: "Steps: ...".into(),
                    author: "ana".into(),
                    comments: vec![IssueComment {
                        author: "bo".into(),
                        text: "Same here".into(),
                    }],
                })),
                Response::Pr(PrResponse::BranchChecks(Some(BranchPr {
                    number: 7,
                    url: status.url.clone(),
                    branch: "fix".into(),
                    failed: status.checks.clone(),
                }))),
                Response::Pr(PrResponse::CheckLog(CheckLog {
                    pr: 7,
                    name: "test".into(),
                    url: None,
                    text: "1 test failed".into(),
                })),
            ],
            "events": [Event::from(PrEvent::Changed { project: ProjectId("p1".into()), id: id() })],
        }));
        let parsed: Request = serde_json::from_value(serde_json::json!({
            "method": "pr.prepare", "params": {"id": "r1"}}))
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(matches!(
            parsed,
            Request::Pr(PrRequest::Prepare {
                remote: None,
                base: None,
                ..
            })
        ));
        let ask: Request = serde_json::from_value(serde_json::json!({
            "method": "pr.ask_update", "params": {"id": "r1", "base": "dev"}}))
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            ask,
            Request::Pr(PrRequest::AskUpdate {
                id: id(),
                remote: None,
                base: Some("dev".into())
            })
        );
    }
}
