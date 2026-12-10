//! What the core keeps: projects, sessions, audit log, secrets, crash reports, backups.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::protocol::agents::{AgentMessage, SessionId};
use crate::protocol::audit::{AuditEntry, AuditEvent, AuditOrder, AuditRange};
use crate::protocol::projects::ProjectId;
use crate::protocol::secrets::{SecretInfo, SecretStoreStatus, SecretValue};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{AuditLog, Result, Secrets, SessionStore, StoredSession};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// An audit log in memory; `seq` counts up from 1, `at_ms` from 1 or
/// from just after [`MemoryAudit::starting_at`].
#[derive(Debug, Default)]
pub struct MemoryAudit {
    entries: Mutex<Vec<AuditEntry>>,
    start_ms: u64,
}

impl MemoryAudit {
    /// A log whose entries are dated just after `start_ms`, one ms apart.
    pub fn starting_at(start_ms: u64) -> Self {
        Self {
            start_ms,
            ..Self::default()
        }
    }
}

impl AuditLog for MemoryAudit {
    fn append(
        &self,
        project: &ProjectId,
        session: Option<&SessionId>,
        event: AuditEvent,
    ) -> Result<AuditEntry> {
        let mut entries = lock(&self.entries);
        let seq = entries.len() as u64 + 1;
        let entry = AuditEntry {
            seq,
            at_ms: self.start_ms + seq,
            project: project.clone(),
            session: session.cloned(),
            event,
        };
        entries.push(entry.clone());
        Ok(entry)
    }

    fn list(
        &self,
        project: &ProjectId,
        range: AuditRange,
        limit: usize,
    ) -> Result<Vec<AuditEntry>> {
        let entries = lock(&self.entries);
        let mut kept: Vec<AuditEntry> = entries
            .iter()
            .filter(|e| {
                &e.project == project
                    && (range.session.is_none() || e.session == range.session)
                    && range.after.is_none_or(|a| e.seq > a)
                    && range.before.is_none_or(|b| e.seq < b)
            })
            .cloned()
            .collect();
        if range.order == AuditOrder::NewestFirst {
            kept.reverse();
        }
        kept.truncate(limit);
        Ok(kept)
    }
}

/// Secrets in memory, always available.
#[derive(Debug, Default)]
pub struct MemorySecrets {
    secrets: Mutex<BTreeMap<(ProjectId, String), (SecretInfo, SecretValue)>>,
}

impl Secrets for MemorySecrets {
    fn status(&self) -> SecretStoreStatus {
        SecretStoreStatus::Available {
            name: "memory".into(),
        }
    }

    fn list(&self, project: &ProjectId) -> Result<Vec<SecretInfo>> {
        Ok(lock(&self.secrets)
            .iter()
            .filter(|((p, _), _)| p == project)
            .map(|(_, (info, _))| info.clone())
            .collect())
    }

    fn set(&self, project: &ProjectId, secret: SecretInfo, value: SecretValue) -> Result<()> {
        let key = (project.clone(), secret.name.clone());
        lock(&self.secrets).insert(key, (secret, value));
        Ok(())
    }

    fn remove(&self, project: &ProjectId, name: &str) -> Result<()> {
        lock(&self.secrets)
            .remove(&(project.clone(), name.to_owned()))
            .map(|_| ())
            .ok_or_else(|| no_secret(name))
    }

    fn remove_project(&self, project: &ProjectId) -> Result<()> {
        lock(&self.secrets).retain(|(p, _), _| p != project);
        Ok(())
    }

    fn value(&self, project: &ProjectId, name: &str) -> Result<SecretValue> {
        lock(&self.secrets)
            .get(&(project.clone(), name.to_owned()))
            .map(|(_, value)| value.clone())
            .ok_or_else(|| no_secret(name))
    }
}

fn no_secret(name: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("no secret named {name}"))
}

/// Sessions kept in memory; share one between two cores to test a restart.
#[derive(Debug, Default)]
pub struct MemorySessions {
    sessions: Mutex<Vec<(StoredSession, Vec<AgentMessage>)>>,
    orchestration: Mutex<BTreeMap<String, String>>,
    direct: Mutex<Option<String>>,
    /// Each journal's entries with their numbers, oldest first.
    journals: Mutex<BTreeMap<String, Vec<(u64, String)>>>,
}

impl SessionStore for MemorySessions {
    fn load(&self, max_messages: usize) -> Result<Vec<(StoredSession, Vec<AgentMessage>)>> {
        Ok(lock(&self.sessions)
            .iter()
            .map(|(session, messages)| {
                let skip = messages.len().saturating_sub(max_messages);
                (session.clone(), messages[skip..].to_vec())
            })
            .collect())
    }

    fn save(&self, session: &StoredSession) -> Result<()> {
        let mut sessions = lock(&self.sessions);
        match sessions
            .iter_mut()
            .find(|(s, _)| s.info.id == session.info.id)
        {
            Some((kept, _)) => *kept = session.clone(),
            None => sessions.push((session.clone(), Vec::new())),
        }
        Ok(())
    }

    fn append(&self, session: &SessionId, message: &AgentMessage) -> Result<()> {
        let mut sessions = lock(&self.sessions);
        let (_, messages) = sessions
            .iter_mut()
            .find(|(s, _)| &s.info.id == session)
            .ok_or_else(|| not_found(format!("session {}", session.0)))?;
        messages.push(message.clone());
        Ok(())
    }

    fn count(&self, session: &SessionId) -> Result<u64> {
        Ok(lock(&self.sessions)
            .iter()
            .find(|(s, _)| &s.info.id == session)
            .map_or(0, |(_, m)| m.len() as u64))
    }

    fn messages(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>> {
        let skip = usize::try_from(skip).unwrap_or(usize::MAX);
        Ok(lock(&self.sessions)
            .iter()
            .find(|(s, _)| &s.info.id == session)
            .map(|(_, m)| m.iter().skip(skip).take(take).cloned().collect())
            .unwrap_or_default())
    }

    fn texts(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>> {
        let all = self.messages(session, skip, take)?;
        Ok(all
            .into_iter()
            .filter(|m| {
                matches!(
                    m,
                    AgentMessage::UserText { .. } | AgentMessage::AssistantText { .. }
                )
            })
            .collect())
    }

    fn remove(&self, session: &SessionId) -> Result<()> {
        lock(&self.sessions).retain(|(s, _)| &s.info.id != session);
        Ok(())
    }

    fn load_orchestration(&self) -> Result<Vec<(String, String)>> {
        Ok(lock(&self.orchestration).clone().into_iter().collect())
    }

    fn save_orchestration(&self, changed: &[(String, String)], gone: &[String]) -> Result<()> {
        let mut parts = lock(&self.orchestration);
        for key in gone {
            parts.remove(key);
        }
        parts.extend(changed.iter().cloned());
        Ok(())
    }

    fn load_direct(&self) -> Result<Option<String>> {
        Ok(lock(&self.direct).clone())
    }

    fn save_direct(&self, json: &str) -> Result<()> {
        *lock(&self.direct) = Some(json.to_owned());
        Ok(())
    }

    fn journal_append(&self, journal: &str, entry: &str) -> Result<u64> {
        let mut journals = lock(&self.journals);
        let entries = journals.entry(journal.to_owned()).or_default();
        let number = entries.last().map_or(1, |(n, _)| n + 1);
        entries.push((number, entry.to_owned()));
        Ok(number)
    }

    fn journal_read(&self, journal: &str, after: u64, take: usize) -> Result<Vec<(u64, String)>> {
        Ok(lock(&self.journals)
            .get(journal)
            .map(|entries| {
                entries
                    .iter()
                    .filter(|(n, _)| *n > after)
                    .take(take)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default())
    }

    fn journal_compact(&self, journal: &str, through: u64, snapshot: &str) -> Result<()> {
        let mut journals = lock(&self.journals);
        let entries = journals
            .get_mut(journal)
            .filter(|entries| entries.iter().any(|(n, _)| *n == through))
            .ok_or_else(|| not_found(format!("entry {through} of journal {journal}")))?;
        entries.retain(|(n, _)| *n >= through);
        entries[0].1 = snapshot.to_owned();
        Ok(())
    }

    fn journals(&self) -> Result<Vec<String>> {
        Ok(lock(&self.journals).keys().cloned().collect())
    }

    fn journal_remove(&self, journal: &str) -> Result<()> {
        lock(&self.journals).remove(journal);
        Ok(())
    }
}
