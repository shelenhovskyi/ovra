//! What the core keeps: projects, sessions, audit log, secrets, crash reports, backups.

use super::*;
use crate::protocol::agents::{
    AgentMessage, AgentSettings, ProjectAgentConfig, SessionId, SessionInfo,
};
use crate::protocol::audit::{AuditEntry, AuditEvent, AuditRange};
use crate::protocol::catalog::ServerPins;
use crate::protocol::netproxy::Allowlist;
use crate::protocol::policy::Policy;
use crate::protocol::projects::{Groups, Project, ProjectId, ProjectState, ProjectStatePatch};
use crate::protocol::secrets::{SecretInfo, SecretStoreStatus, SecretValue};
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::path::Path;

/// The list of projects, persisted across restarts (implemented by `ovra-store`).
pub trait ProjectStore: Send + Sync + Debug {
    /// All projects, most recently opened first.
    fn list(&self) -> Result<Vec<Project>>;
    /// Adds a project for an absolute folder path, or returns the existing one.
    fn add(&self, root: &Path) -> Result<Project>;
    /// Forgets a project. `not_found` if it does not exist.
    fn remove(&self, id: &ProjectId) -> Result<()>;
    /// `not_found` if it does not exist.
    fn get(&self, id: &ProjectId) -> Result<Project>;
    /// Records that the project was opened now and returns it.
    fn touch(&self, id: &ProjectId) -> Result<Project>;
    /// The saved state, or the default if none was saved. `not_found` if the
    /// project does not exist. Removing a project removes its state.
    fn state(&self, id: &ProjectId) -> Result<ProjectState>;
    /// Writes the fields present in `patch` atomically, keeping the others.
    /// Paths are already validated.
    fn update_state(&self, id: &ProjectId, patch: ProjectStatePatch) -> Result<()>;
    /// Records what the user trusted (`None`: stops trusting) and returns
    /// the project.
    fn set_trusted(&self, id: &ProjectId, trusted: Option<ProjectAgentConfig>) -> Result<Project>;
    /// What the user trusted, if they trust the project.
    fn trusted_config(&self, id: &ProjectId) -> Result<Option<ProjectAgentConfig>>;
    /// The agent settings, or the defaults if none were saved.
    fn agent_settings(&self) -> Result<AgentSettings>;
    fn set_agent_settings(&self, settings: AgentSettings) -> Result<()>;
    /// The project's policy (`docs/specs/security.md`); empty if none was set.
    fn policy(&self, id: &ProjectId) -> Result<Policy>;
    fn set_policy(&self, id: &ProjectId, policy: &Policy) -> Result<()>;
    /// The hosts the project's sessions may reach besides the netproxy's
    /// base list; empty if none were set. Hosts are already normalized.
    fn allowlist(&self, id: &ProjectId) -> Result<Allowlist>;
    fn set_allowlist(&self, id: &ProjectId, allowlist: &Allowlist) -> Result<()>;
    /// The servers of the project's `.mcp.json` the person turned on
    /// (`docs/specs/project-mcp.md`); none if they turned none on.
    fn servers(&self, id: &ProjectId) -> Result<ServerPins>;
    fn set_servers(&self, id: &ProjectId, servers: &ServerPins) -> Result<()>;
    /// The groups as last kept (ADR 0038); none if none were kept. They may
    /// name projects since removed: the core leaves those out.
    fn groups(&self) -> Result<Groups>;
    fn set_groups(&self, groups: &Groups) -> Result<()>;
    /// Sets the project's display name and returns it. The name is
    /// already checked.
    fn rename(&self, id: &ProjectId, name: &str) -> Result<Project>;
    /// Points the project at the folder `root` (as `add` resolves it) and
    /// returns it; `bad_request` when that is another project's folder.
    fn relocate(&self, id: &ProjectId, root: &Path) -> Result<Project>;
    /// The git checkout whose top is the folder `root`, when it has a
    /// `.git` of its own; `None` otherwise, or when it cannot be read.
    fn checkout(&self, _root: &Path) -> Option<Checkout> {
        None
    }
}

/// A folder at the top of a git checkout, as [`ProjectStore::checkout`]
/// reads it from its `.git`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    /// The repository's shared git folder, the same for its main checkout
    /// and every worktree `git worktree add` made of it.
    pub repository: std::path::PathBuf,
    /// Whether the folder is such a worktree, not the main checkout.
    pub linked: bool,
}

/// Crash report files (implemented by `ovra-store`, which also writes
/// panics into them): what Ovra's last run left when it quit unexpectedly,
/// and this run's file for errors the window reports. Nothing leaves the
/// computer.
pub trait CrashReports: Send + Sync + Debug {
    /// The last run's report, when it quit unexpectedly and left one.
    fn last(&self) -> Option<crate::protocol::info::CrashReport>;
    /// Whether Ovra quit twice in a row while opening, so this run starts
    /// without extensions and without bringing back editor tabs.
    fn safe_start(&self) -> bool;
    /// Adds `entry`, already without secrets, to this run's report.
    fn add(&self, entry: &str);
}

/// Quiet daily copies of Ovra's database (implemented by `ovra-store`),
/// in `<data dir>/backups`, the newest seven kept. Blocking: the core calls
/// it on a blocking thread.
pub trait Backups: Send + Sync + Debug {
    /// When the newest copy was made (milliseconds since the epoch).
    fn last_backup_ms(&self) -> Result<Option<u64>>;
    /// Copies the database now, consistently while it is in use, and drops
    /// all but the newest seven copies; when it was made.
    fn back_up(&self) -> Result<u64>;
    /// Writes an export of everything (`docs/specs/export-import.md`) to
    /// `<data dir>/exports`: the database, `ui` and a manifest naming
    /// `version`. The file's name.
    fn export(&self, ui: &BTreeMap<String, String>, version: &str) -> Result<String>;
    /// Keeps `bytes`, an export file, in `<data dir>/imports`; its name.
    fn receive(&self, bytes: &[u8]) -> Result<String>;
    /// Adds what the kept export `name` holds and the database lacks,
    /// changing nothing it has. Agent settings and groups are only read:
    /// the core merges them.
    fn import(&self, name: &str) -> Result<ImportedData>;
}

/// What [`Backups::import`] brought in.
#[derive(Debug, Clone, Default)]
pub struct ImportedData {
    /// The projects added: untrusted, without policy, allowlist or servers.
    pub added: Vec<ProjectId>,
    /// Of them, those whose folder is not on this computer.
    pub missing: Vec<ProjectId>,
    /// The export's agent settings, if it kept any.
    pub agents: Option<AgentSettings>,
    /// The export's groups, if it kept any.
    pub groups: Option<Groups>,
    /// The UI's preferences from the export.
    pub ui: BTreeMap<String, String>,
}

/// The append-only audit log (`docs/specs/security.md`; stored by
/// `ovra-store` from task 4.E).
pub trait AuditLog: Send + Sync + Debug {
    fn append(
        &self,
        project: &ProjectId,
        session: Option<&SessionId>,
        event: AuditEvent,
    ) -> Result<AuditEntry>;
    /// Up to `limit` entries of `project` in `range`, the first in its
    /// order.
    fn list(&self, project: &ProjectId, range: AuditRange, limit: usize)
    -> Result<Vec<AuditEntry>>;
}

/// Tokens in the OS keychain, each bound to one project, host and header
/// (`docs/specs/secrets.md`; implemented by `ovra-secrets`). Calls may
/// block on the keychain.
pub trait Secrets: Send + Sync + Debug {
    /// Whether values can be stored, and where.
    fn status(&self) -> SecretStoreStatus;
    /// The project's secrets without values, by name.
    fn list(&self, project: &ProjectId) -> Result<Vec<SecretInfo>>;
    /// Stores or replaces a secret. The core has checked every field.
    /// `unavailable` without a keychain; never falls back to a file.
    fn set(&self, project: &ProjectId, secret: SecretInfo, value: SecretValue) -> Result<()>;
    /// `not_found` if the project has no such secret.
    fn remove(&self, project: &ProjectId, name: &str) -> Result<()>;
    /// Removes every secret of a project the person removes.
    fn remove_project(&self, project: &ProjectId) -> Result<()>;
    /// The value, for the netproxy and the audit log's redaction: no
    /// protocol method reaches it.
    fn value(&self, project: &ProjectId, name: &str) -> Result<SecretValue>;
}

/// A session as kept between core runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSession {
    pub info: SessionInfo,
    /// The agent's own id for the conversation (Claude Code's session id).
    pub agent_session: Option<String>,
}

/// Keeps agent sessions and their transcripts across restarts (implemented
/// by `ovra-store`). The core keeps working when a call fails.
pub trait SessionStore: Send + Sync + Debug {
    /// Every kept session, oldest first, with at most the last
    /// `max_messages` messages of its transcript.
    fn load(&self, max_messages: usize) -> Result<Vec<(StoredSession, Vec<AgentMessage>)>>;
    /// Adds a session or replaces its metadata.
    fn save(&self, session: &StoredSession) -> Result<()>;
    /// Adds a message to the end of a saved session's transcript.
    fn append(&self, session: &SessionId, message: &AgentMessage) -> Result<()>;
    /// How many messages `session`'s transcript has; 0 for none or an
    /// unknown session.
    fn count(&self, session: &SessionId) -> Result<u64>;
    /// `session`'s messages after its first `skip`, at most `take`, oldest
    /// first: the core keeps only a transcript's end in memory and reads the
    /// rest from here.
    fn messages(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>>;
    /// Like [`Self::messages`], but only the texts among them
    /// ([`AgentMessage::UserText`], [`AgentMessage::AssistantText`]): what
    /// the history search reads, without the tool output around it.
    fn texts(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>>;
    /// Forgets a session and its transcript.
    fn remove(&self, session: &SessionId) -> Result<()>;
    /// The orchestration state (tasks, review items, boards, Coordinator
    /// conversations) as the core last saved it: JSON parts by key, which
    /// the store keeps as they are; empty if none.
    fn load_orchestration(&self) -> Result<Vec<(String, String)>>;
    /// Replaces the `changed` parts of the saved orchestration state and
    /// drops the `gone` ones, all at once.
    fn save_orchestration(&self, changed: &[(String, String)], gone: &[String]) -> Result<()>;
    /// Direct mode's state (baselines, which files are the agents',
    /// checkpoints) as the core last saved it, a JSON document the store
    /// keeps as is; `None` if none.
    fn load_direct(&self) -> Result<Option<String>>;
    /// Replaces the saved direct-mode state.
    fn save_direct(&self, json: &str) -> Result<()>;
    /// Adds `entry` to the end of `journal` (a task's or a Coordinator's,
    /// ADR 0042), starting the journal if it has none, and returns its
    /// number: 1 for a journal's first entry, then each one more than the
    /// last. The store keeps entries as they are.
    fn journal_append(&self, journal: &str, entry: &str) -> Result<u64>;
    /// `journal`'s entries numbered after `after`, at most `take`, oldest
    /// first, with their numbers; empty for an unknown journal.
    fn journal_read(&self, journal: &str, after: u64, take: usize) -> Result<Vec<(u64, String)>>;
    /// Compacts `journal`, all at once: entry `through` becomes `snapshot`
    /// and the entries before it are dropped; later ones stay as they are,
    /// and numbering goes on. Fails if `journal` has no entry `through`.
    fn journal_compact(&self, journal: &str, through: u64, snapshot: &str) -> Result<()>;
    /// The names of the journals with entries, in order.
    fn journals(&self) -> Result<Vec<String>>;
    /// Forgets `journal` and its entries.
    fn journal_remove(&self, journal: &str) -> Result<()>;
}

impl ProjectStore for Unavailable {
    fn list(&self) -> Result<Vec<Project>> {
        self.err()
    }
    fn add(&self, _: &Path) -> Result<Project> {
        self.err()
    }
    fn remove(&self, _: &ProjectId) -> Result<()> {
        self.err()
    }
    fn get(&self, _: &ProjectId) -> Result<Project> {
        self.err()
    }
    fn touch(&self, _: &ProjectId) -> Result<Project> {
        self.err()
    }
    fn state(&self, _: &ProjectId) -> Result<ProjectState> {
        self.err()
    }
    fn update_state(&self, _: &ProjectId, _: ProjectStatePatch) -> Result<()> {
        self.err()
    }
    fn set_trusted(&self, _: &ProjectId, _: Option<ProjectAgentConfig>) -> Result<Project> {
        self.err()
    }
    fn trusted_config(&self, _: &ProjectId) -> Result<Option<ProjectAgentConfig>> {
        self.err()
    }
    fn agent_settings(&self) -> Result<AgentSettings> {
        self.err()
    }
    fn set_agent_settings(&self, _: AgentSettings) -> Result<()> {
        self.err()
    }
    fn policy(&self, _: &ProjectId) -> Result<Policy> {
        self.err()
    }
    fn set_policy(&self, _: &ProjectId, _: &Policy) -> Result<()> {
        self.err()
    }
    fn allowlist(&self, _: &ProjectId) -> Result<Allowlist> {
        self.err()
    }
    fn set_allowlist(&self, _: &ProjectId, _: &Allowlist) -> Result<()> {
        self.err()
    }
    fn servers(&self, _: &ProjectId) -> Result<ServerPins> {
        self.err()
    }
    fn set_servers(&self, _: &ProjectId, _: &ServerPins) -> Result<()> {
        self.err()
    }
    fn groups(&self) -> Result<Groups> {
        self.err()
    }
    fn set_groups(&self, _: &Groups) -> Result<()> {
        self.err()
    }
    fn rename(&self, _: &ProjectId, _: &str) -> Result<Project> {
        self.err()
    }
    fn relocate(&self, _: &ProjectId, _: &Path) -> Result<Project> {
        self.err()
    }
}

impl SessionStore for Unavailable {
    fn load(&self, _: usize) -> Result<Vec<(StoredSession, Vec<AgentMessage>)>> {
        Ok(Vec::new())
    }
    fn save(&self, _: &StoredSession) -> Result<()> {
        Ok(())
    }
    fn append(&self, _: &SessionId, _: &AgentMessage) -> Result<()> {
        Ok(())
    }
    fn count(&self, _: &SessionId) -> Result<u64> {
        Ok(0)
    }
    fn messages(&self, _: &SessionId, _: u64, _: usize) -> Result<Vec<AgentMessage>> {
        Ok(Vec::new())
    }
    fn texts(&self, _: &SessionId, _: u64, _: usize) -> Result<Vec<AgentMessage>> {
        Ok(Vec::new())
    }
    fn remove(&self, _: &SessionId) -> Result<()> {
        Ok(())
    }
    fn load_orchestration(&self) -> Result<Vec<(String, String)>> {
        Ok(Vec::new())
    }
    fn save_orchestration(&self, _: &[(String, String)], _: &[String]) -> Result<()> {
        Ok(())
    }
    fn load_direct(&self) -> Result<Option<String>> {
        Ok(None)
    }
    fn save_direct(&self, _: &str) -> Result<()> {
        Ok(())
    }
    fn journal_append(&self, _: &str, _: &str) -> Result<u64> {
        Ok(0)
    }
    fn journal_read(&self, _: &str, _: u64, _: usize) -> Result<Vec<(u64, String)>> {
        Ok(Vec::new())
    }
    fn journal_compact(&self, _: &str, _: u64, _: &str) -> Result<()> {
        Ok(())
    }
    fn journals(&self) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn journal_remove(&self, _: &str) -> Result<()> {
        Ok(())
    }
}

impl AuditLog for Unavailable {
    fn append(&self, _: &ProjectId, _: Option<&SessionId>, _: AuditEvent) -> Result<AuditEntry> {
        self.err()
    }
    fn list(&self, _: &ProjectId, _: AuditRange, _: usize) -> Result<Vec<AuditEntry>> {
        self.err()
    }
}

impl Secrets for Unavailable {
    fn status(&self) -> SecretStoreStatus {
        SecretStoreStatus::Unavailable {
            reason: format!("{} is not available in this build", self.0),
        }
    }
    fn list(&self, _: &ProjectId) -> Result<Vec<SecretInfo>> {
        Ok(Vec::new())
    }
    fn set(&self, _: &ProjectId, _: SecretInfo, _: SecretValue) -> Result<()> {
        self.err()
    }
    fn remove(&self, _: &ProjectId, _: &str) -> Result<()> {
        self.err()
    }
    fn remove_project(&self, _: &ProjectId) -> Result<()> {
        Ok(())
    }
    fn value(&self, _: &ProjectId, _: &str) -> Result<SecretValue> {
        self.err()
    }
}
