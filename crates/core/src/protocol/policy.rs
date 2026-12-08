//! `policy.*`: a project's rules that decide agents' tool calls before the
//! person is asked (`docs/specs/security.md`). Only the person changes them.

use serde::{Deserialize, Serialize};

use super::projects::ProjectId;

/// What a rule does with a call it matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyAction {
    /// Allowed without asking, but only in a sandboxed session whose
    /// network is limited; elsewhere it asks.
    Auto,
    Ask,
    /// Refused, with the rule as the reason.
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRule {
    /// A tool name, such as `Bash` or `Edit`.
    pub tool: String,
    /// Tested against the call's main argument: a command prefix for
    /// `Bash` (the whole command with `exact`), a glob on the path relative
    /// to the session's folder for the file tools, the URL's host for
    /// `WebFetch`, `<remote> <branch>` (or `<remote> <prefix>/*`) for
    /// `Push`, a worker's push (`docs/specs/agent-push.md`), a key's name
    /// for `UseKey`, the netproxy adding a key (`docs/specs/secrets-consent.md`);
    /// a folder's full path for `ReadFolder` and `WriteFolder`.
    /// `None` matches every call of the tool.
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    pub action: PolicyAction,
    /// A `Bash` match is the whole command, not a prefix: `npm test` then
    /// does not match `npm test -- -u`. Rules stored without it keep the
    /// prefix meaning. Only for `Bash` rules with a match.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exact: bool,
    /// Added by a person's "Always allow" on an approval, not in Settings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_approval: bool,
    /// When the rule was added, in ms since the Unix epoch; set by the
    /// core, kept across changes. `None` for rules from before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_ms: Option<u64>,
}

/// How much a task's agent does without asking (ADR 0019, ADR 0032), from
/// the strictest. The person picks among Ask first, Auto and Bypass; Edit
/// files and Work alone are offered only where a sandbox holds the agents
/// (`Policy::levels`). A session's level decides its calls as the two
/// switches of [`Policy`] it stands for would; without one, the project's
/// switches do. Ordered from the strictest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessLevel {
    /// Every call no rule decides asks.
    AskFirst,
    /// Reads, searches and edits in the task's own copy run; commands and
    /// web requests ask.
    EditFiles,
    /// Commands run too, where a sandbox contains them.
    WorkAlone,
    /// Outside the sandbox, as the person; Claude's own auto mode decides
    /// each call, and only Ovra's switches ask (ADR 0032). Full access,
    /// which read as Auto since 2026-12-07, is stored and read as Auto.
    #[serde(alias = "full_access")]
    Auto,
    /// Outside the sandbox, as the person, and nothing asks: only the
    /// person's own deny rules still refuse (ADR 0024).
    Bypass,
}

impl AccessLevel {
    /// The level today's two switches of a [`Policy`] mean. `ask_commands`
    /// only narrows `quiet`, so without `quiet` it changes nothing.
    pub fn from_switches(quiet: bool, ask_commands: bool) -> Self {
        match (quiet, ask_commands) {
            (false, _) => Self::AskFirst,
            (true, true) => Self::EditFiles,
            (true, false) => Self::WorkAlone,
        }
    }

    /// The level as `(quiet, ask_commands)`; `None` for Auto and bypass,
    /// which no switch means.
    pub fn switches(self) -> Option<(bool, bool)> {
        match self {
            Self::AskFirst => Some((false, false)),
            Self::EditFiles => Some((true, true)),
            Self::WorkAlone => Some((true, false)),
            Self::Auto | Self::Bypass => None,
        }
    }

    /// Whether the task's agent runs outside the sandbox, as the person:
    /// Auto and bypass.
    pub fn outside_sandbox(self) -> bool {
        matches!(self, Self::Auto | Self::Bypass)
    }
}

/// A project's rules. The empty policy asks about everything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    pub rules: Vec<PolicyRule>,
    /// Quiet mode (ADR 0015): calls no rule decides are allowed without
    /// asking when the sandbox contains them. Off by default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    /// With quiet mode: commands and web requests still ask, so only reads,
    /// searches and edits in a separate copy run without asking (the
    /// "Ask before commands" Safety level). Narrows quiet mode only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask_commands: bool,
    /// The person's choice to let access levels (quiet mode) count for
    /// sessions without a sandbox (or with an open network), where nothing
    /// contains a mistake. Off by default; see
    /// `docs/specs/unsandboxed-rules.md` and ADR 0019.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsandboxed: bool,
    /// "Saved answers" (ADR 0019, D10): the person's choice to let this
    /// project's `auto` rules, folder rules and "Always allow" count for
    /// its sessions without a sandbox. `None`, as stored before it
    /// existed: the same as `unsandboxed` ([`Policy::saved_answers`]).
    /// Kept and sent as stored, so a client that never names it keeps
    /// what the two meant together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_answers: Option<bool>,
    /// The person's second press (ADR 0019, D2): Work alone runs commands
    /// in a session without a sandbox, with `unsandboxed` on. Off by
    /// default; without it such commands ask, whatever the level.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsandboxed_commands: bool,
    /// New tasks run outside the sandbox (ADR 0019, AC5): set only through
    /// `new_tasks`, after the person's second press. The switches then hold
    /// Work alone. Alone, as stored before Full access became Auto, it
    /// means Auto.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full_access: bool,
    /// New tasks get bypass (ADR 0024), on full access's switches: set only
    /// through `new_tasks`, as `full_access` is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bypass: bool,
    /// New tasks get Auto (ADR 0032), on full access's switches: set only
    /// through `new_tasks`, as `full_access` is. Written with every Auto;
    /// `full_access` alone reads as Auto too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// The access level of the project's new tasks: another name for
    /// `quiet` and `ask_commands`, which is all that is stored and all a
    /// decision reads. The core always sends it. In `policy.set` it sets
    /// the two switches when it differs from the stored level; when a
    /// client changed the switches instead, they hold and it is ignored.
    /// `bad_request` when both changed and disagree. Edit files and Work
    /// alone show as Auto where no sandbox holds the agents, as they then
    /// run (ADR 0032); what is stored stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_tasks: Option<AccessLevel>,
    /// The core chose `new_tasks` (and `unsandboxed`) for this computer when
    /// the project was added (ADR 0019, D1): the UI says "Suggested on
    /// this computer". Cleared once either changes; a client cannot set it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suggested: bool,
    /// The levels a task of this project may be given here, in order: Ask
    /// first, Auto and Bypass up to this machine's cap, with Edit files and
    /// Work alone only where a sandbox holds the agents. The core always
    /// sends it and ignores it in `policy.set`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<AccessLevel>,
}

impl Policy {
    /// Whether `auto` rules and "Always allow" count without a sandbox.
    pub fn saved_answers(&self) -> bool {
        self.saved_answers.unwrap_or(self.unsandboxed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum PolicyRequest {
    /// Answers `policy.policy`.
    #[serde(rename = "policy.get")]
    Get { project: ProjectId },
    /// Replaces the project's policy. `bad_request` for an empty tool name,
    /// an empty pattern or a path glob that cannot match inside the
    /// project, and for a `new_tasks` that cannot be kept
    /// ([`Policy::new_tasks`]). Answers `policy.policy` with what was kept.
    #[serde(rename = "policy.set")]
    Set {
        project: ProjectId,
        policy: Policy,
        /// The policy the change was built from. When it is given and the
        /// stored policy differs, the core refuses with `conflict` and
        /// keeps nothing, so a change made elsewhere is never lost. Its
        /// `new_tasks` is not compared: the switches say the same.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<Policy>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum PolicyResponse {
    #[serde(rename = "policy.policy")]
    Policy(Policy),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum PolicyEvent {
    /// A project's policy was replaced.
    #[serde(rename = "policy.changed")]
    Changed { project: ProjectId },
}
