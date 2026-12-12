//! `audit.*`: the audit log's schema (`docs/specs/security.md`). Entries
//! are only ever appended; no method edits or deletes one.

use serde::{Deserialize, Serialize};

use super::agents::{SandboxReport, SessionId, SessionMode};
use super::board::{Author, EntryId};
use super::orchestration::TaskId;
use super::policy::{AccessLevel, Policy, PolicyRule};
use super::projects::ProjectId;
use super::review::ReviewId;
use super::servers::{ServerId, StartedBy};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Increasing within one Ovra data folder.
    pub seq: u64,
    /// Unix time in milliseconds.
    pub at_ms: u64,
    pub project: ProjectId,
    pub session: Option<SessionId>,
    pub event: AuditEvent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuditEvent {
    SessionStarted {
        mode: SessionMode,
        trusted: bool,
        /// `None`: the session ran without a sandbox.
        sandbox: Option<SandboxReport>,
    },
    ToolDecided {
        tool: String,
        input: AuditInput,
        allowed: bool,
        by: DecidedBy,
        /// The access level of the session's task when it was decided
        /// (ADR 0019); `None` in entries written before Ovra kept it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        level: Option<AccessLevel>,
        /// The person's own words with a denial ("Deny and explain"),
        /// redacted as tool inputs are and cut to 4 KiB.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    TrustChanged {
        trusted: bool,
        fingerprint: Option<String>,
    },
    PolicyChanged {
        policy: Policy,
    },
    /// The person set the entry's session to `level` (ADR 0019), from
    /// `from` (`None`: the project's).
    AccessChanged {
        from: Option<AccessLevel>,
        level: AccessLevel,
        /// The paired phone that made the change (ADR 0014); none at the
        /// computer. So for `Granted`, `Revoked` and `Agreed`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phone: Option<String>,
    },
    /// The person let the entry's task use `path` beyond its boundary
    /// (`agents.grant`), writable with `write`.
    Granted {
        path: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        write: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phone: Option<String>,
    },
    /// The person took `path` back from the entry's task (`agents.revoke`).
    Revoked {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phone: Option<String>,
    },
    /// The person accepted `item` of an agreement for the entry's task
    /// (`agents.agree`).
    Agreed {
        item: super::agents::Agreed,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phone: Option<String>,
    },
    /// `by` added `rule` to the policy from an approval ("Always allow");
    /// the entry's session is the one that asked.
    RuleAdded {
        rule: PolicyRule,
        by: DecidedBy,
    },
    ReviewDecided {
        review: ReviewId,
        action: ReviewAction,
        /// The paths of the item's changed files when it was decided, the
        /// first [`MAX_AUDIT_FILES`]; `more_files` counts the rest.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "is_zero")]
        more_files: usize,
        /// The person's words with `changes_asked`, redacted as tool inputs
        /// are and cut to 4 KiB.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    NetworkRefused {
        host: String,
        reason: String,
    },
    /// A secret's name and where it went, never its value.
    SecretUsed {
        name: String,
        host: String,
    },
    ServerStarted {
        server: ServerId,
        name: String,
        generation: u64,
        by: StartedBy,
    },
    /// `code` is missing when it was killed by a signal.
    ServerStopped {
        server: ServerId,
        name: String,
        generation: u64,
        code: Option<i32>,
    },
    /// The session's netproxy may reach the server on `localhost:<port>`
    /// while this generation runs (ADR 0008).
    LoopbackGranted {
        server: ServerId,
        port: u16,
        generation: u64,
    },
    LoopbackRevoked {
        server: ServerId,
        port: u16,
        generation: u64,
    },
    /// A public link to the server opened (`docs/specs/tunnels.md`).
    PublicLinkOpened {
        server: ServerId,
        name: String,
        url: String,
        generation: u64,
    },
    /// An agent launched a desktop app (`docs/specs/desktop-apps.md`).
    DesktopAppLaunched {
        app: String,
        name: String,
        command: Vec<String>,
        cwd: String,
    },
    /// It ended; `why` is `person`, `agent`, `quit` or `session`.
    DesktopAppClosed {
        app: String,
        name: String,
        why: String,
    },
    /// It closed; `why` is `person`, `agent`, `server`, `program` or
    /// `session`.
    PublicLinkClosed {
        server: ServerId,
        name: String,
        url: String,
        why: String,
    },
    /// A language server for the project's files (ADR 0007); `sandbox`
    /// is `None` when it runs without one.
    LanguageServerStarted {
        server: crate::lsp::ServerId,
        name: String,
        language: String,
        sandbox: Option<String>,
    },
    /// `reason` says why it failed; `None` when it was stopped or exited
    /// cleanly.
    LanguageServerStopped {
        server: crate::lsp::ServerId,
        name: String,
        language: String,
        reason: Option<String>,
    },
    /// A worker's changes went out as `commit` to `branch` on `remote`:
    /// the person's `pr.create` or `pr.update`, or the worker's `push`
    /// after the `Push` decision recorded before it.
    BranchPushed {
        review: ReviewId,
        remote: String,
        branch: String,
        commit: String,
    },
    /// A worker's `merge` moved the local branch `branch` from `old` to
    /// `commit`, a merge of `from` (`docs/specs/task-git.md`).
    BranchMerged {
        review: ReviewId,
        from: String,
        branch: String,
        old: String,
        commit: String,
    },
    /// The person opened pull request `number` of a worker's item.
    PullRequestOpened {
        review: ReviewId,
        remote: String,
        number: u64,
        url: String,
    },
    /// Ovra merged a task's pull request at `head` (ADR 0045), or set
    /// it to merge once its checks and the repository's rules pass
    /// (`queued`): on the person's press, or as the project's merge
    /// agreement lets it (`agreed`). Recorded when Ovra asks, so the
    /// decision is in the log whenever the server merges.
    PullRequestMerged {
        review: ReviewId,
        number: u64,
        url: String,
        head: String,
        agreed: bool,
        #[serde(default)]
        queued: bool,
    },
    /// An agent's reply to comment `comment` of pull request `number`,
    /// posted on the server as the person (`docs/specs/pr-first.md`).
    PullRequestReplyPosted {
        review: ReviewId,
        number: u64,
        url: String,
        comment: String,
    },
    /// An entry on a task's board (`docs/specs/task-board.md`). `text`
    /// is what it says (a claim's paths, a question, a note) without
    /// header values or token-like words and cut to 4 KiB; the entry's
    /// session is the agent that wrote it.
    BoardEntry {
        task: TaskId,
        entry: EntryId,
        author: Author,
        what: BoardEntryKind,
        text: String,
        /// The paired phone the person wrote it from (ADR 0014).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phone: Option<String>,
    },
    /// Whether a session's browser may load `origin`, which is neither a
    /// granted server nor decided before for the session (ADR 0009).
    BrowserNavigation {
        origin: String,
        allowed: bool,
        by: NavigationBy,
        /// About a script the agent wanted to run on a page the person typed
        /// into (`browser_eval`), not about opening the origin.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        script: bool,
    },
    /// The person's message to the Coordinator became this task instead of
    /// an answer (`docs/specs/coordinator-answers.md`): `reason` says why,
    /// such as the Claude run's error (redacted, cut). The entry's session
    /// leads the task.
    CoordinatorStartedTask {
        reason: String,
    },
    /// The person ran `command` from the task's reply box with `!`
    /// (`docs/specs/person-commands.md`), in the session's sandbox.
    /// `command` is without header values or token-like words, cut to
    /// 4 KiB.
    PersonCommand {
        command: String,
    },
    /// The check before review (`docs/specs/review-check.md`) started
    /// `command` where the task works, without a sandbox where there is none
    /// (`docs/specs/auto-level.md`, default 2). The entry's session is the
    /// agent whose work it checks.
    CheckRan {
        command: String,
    },
    /// An extension's background command failed (`docs/specs/extensions.md`);
    /// `turned_off` after five failures in a row. `reason` is Ovra's own
    /// words, never the command's output.
    ExtensionFailed {
        ext: String,
        name: String,
        reason: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        turned_off: bool,
    },
}

/// What kind of entry a board entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardEntryKind {
    Claim,
    Release,
    Question,
    Answer,
    Note,
    Ovra,
}

/// Who decided a browser navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationBy {
    Person,
    /// Nobody answered in time: refused.
    NoAnswer,
    /// The session ended while the navigation waited: refused.
    SessionEnded,
}

/// A tool call's input as the log keeps it: never file contents, and with
/// known secrets and token-like strings removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuditInput {
    /// A file tool: the path and the SHA-256 of what it wrote.
    File {
        path: String,
        sha256: Option<String>,
    },
    /// Any other tool: its input as JSON, redacted and cut to 4 KiB.
    Json { text: String },
}

/// Who let a tool call through or refused it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DecidedBy {
    Person,
    /// A person on a paired phone (ADR 0014), by the phone's name.
    Phone {
        device: String,
    },
    /// A project policy rule, as text.
    Policy {
        rule: String,
    },
    /// Ovra's role rules for its own IDE tools.
    Role,
    /// The session ended or stopped while the call waited.
    SessionEnded,
}

impl DecidedBy {
    /// The phone's name, when a paired phone decided.
    pub fn phone(&self) -> Option<String> {
        match self {
            Self::Phone { device } => Some(device.clone()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewAction {
    Approved,
    /// Ovra kept the changes by the person's "Keep changes:
    /// Automatically" (`docs/specs/auto-keep.md`).
    AutoKept,
    PartlyApproved,
    Rejected,
    UndoneReject,
    Taken,
    UndoneTake,
    /// One hunk of a file was discarded (`review.discard_hunk`).
    HunkDiscarded,
    UndoneDiscard,
    /// A keep was taken back (`review.undo_keep`).
    UndoneKeep,
    /// The person asked the agent for changes (`review.comment`).
    ChangesAsked,
    /// The task's coordinator kept a part's changes because the person's
    /// own words asked for it (ADR 0030); `note` holds those words.
    CoordinatorKept,
    /// The same, discarded.
    CoordinatorDiscarded,
}

/// The most file paths one review entry keeps.
pub const MAX_AUDIT_FILES: usize = 200;

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// The most entries one `audit.list` returns.
pub const MAX_AUDIT_PAGE: usize = 500;

/// Which of a project's entries one `audit.list` reads: those with a
/// `seq` above `after` and below `before`, in `order`. A page holds the
/// first entries in that order, so `newest_first` without `before` opens
/// the end of a long log, and `before` the lowest `seq` shown pages back.
/// With `session`, only that session's entries count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditRange {
    pub after: Option<u64>,
    pub before: Option<u64>,
    pub order: AuditOrder,
    pub session: Option<SessionId>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditOrder {
    #[default]
    OldestFirst,
    NewestFirst,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum AuditRequest {
    /// Up to `limit` (at most [`MAX_AUDIT_PAGE`]) of the project's entries
    /// as [`AuditRange`] says. Answers `audit.entries`.
    #[serde(rename = "audit.list")]
    List {
        project: ProjectId,
        #[serde(default)]
        after: Option<u64>,
        #[serde(default)]
        before: Option<u64>,
        #[serde(default)]
        order: AuditOrder,
        #[serde(default)]
        limit: Option<usize>,
        /// Only this session's entries, for "What it did without asking".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum AuditResponse {
    #[serde(rename = "audit.entries")]
    Entries(Vec<AuditEntry>),
}

/// Pushed events of the `audit` domain (named so, because [`AuditEvent`]
/// is what an entry records).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum AuditLogEvent {
    /// An entry was added, for live viewers.
    #[serde(rename = "audit.appended")]
    Appended(AuditEntry),
}
