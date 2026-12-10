//! Agent sessions and their transcripts in the project database.
//!
//! Contract: `ovra_core::services::SessionStore`; the in-memory reference
//! behaviour is `ovra_core::fakes::MemorySessions`. A project's sessions go
//! with it when it is removed.

use ovra_core::protocol::agents::{AgentMessage, SessionId, SessionInfo};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{Result, SessionStore, StoredSession};
use rusqlite::{OptionalExtension, params};

/// The `settings` key of direct mode's state; the core drops what belongs
/// to forgotten sessions when it loads it.
const DIRECT: &str = "direct";

use crate::{Store, db_error, internal};

impl SessionStore for Store {
    fn load(&self, max_messages: usize) -> Result<Vec<(StoredSession, Vec<AgentMessage>)>> {
        let db = self.db();
        let mut sessions = db
            .prepare_cached("SELECT id, info, agent_session FROM agent_sessions ORDER BY rowid")
            .map_err(db_error)?;
        let mut messages = db
            .prepare_cached(
                "SELECT message FROM agent_messages WHERE session_id = ?1
                 ORDER BY id DESC LIMIT ?2",
            )
            .map_err(db_error)?;
        let rows = sessions
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get(2)?,
                ))
            })
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?;
        let limit = i64::try_from(max_messages).unwrap_or(i64::MAX);
        let mut loaded = Vec::with_capacity(rows.len());
        for (id, info, agent_session) in rows {
            let info: SessionInfo = serde_json::from_str(&info)
                .map_err(|e| internal(format!("saved session {id}: {e}")))?;
            let mut transcript = messages
                .query_map(params![id, limit], |row| row.get::<_, String>(0))
                .map_err(db_error)?
                .map(|json| {
                    let json = json.map_err(db_error)?;
                    serde_json::from_str(&json)
                        .map_err(|e| internal(format!("transcript of session {id}: {e}")))
                })
                .collect::<Result<Vec<AgentMessage>>>()?;
            transcript.reverse();
            loaded.push((
                StoredSession {
                    info,
                    agent_session,
                },
                transcript,
            ));
        }
        Ok(loaded)
    }

    fn save(&self, session: &StoredSession) -> Result<()> {
        let info = serde_json::to_string(&session.info).map_err(|e| internal(e.to_string()))?;
        self.db()
            .execute(
                "INSERT INTO agent_sessions (id, project_id, info, agent_session)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET
                    info = excluded.info, agent_session = excluded.agent_session",
                params![
                    session.info.id.0,
                    session.info.project.0,
                    info,
                    session.agent_session
                ],
            )
            .map_err(db_error)?;
        Ok(())
    }

    fn append(&self, session: &SessionId, message: &AgentMessage) -> Result<()> {
        let json = serde_json::to_string(message).map_err(|e| internal(e.to_string()))?;
        self.db()
            .execute(
                "INSERT INTO agent_messages (session_id, message) VALUES (?1, ?2)",
                params![session.0, json],
            )
            .map_err(db_error)?;
        Ok(())
    }

    fn count(&self, session: &SessionId) -> Result<u64> {
        let n: i64 = self
            .db()
            .prepare_cached("SELECT count(*) FROM agent_messages WHERE session_id = ?1")
            .and_then(|mut q| q.query_row([&session.0], |row| row.get(0)))
            .map_err(db_error)?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    fn messages(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>> {
        self.read(
            "SELECT message FROM agent_messages WHERE session_id = ?1
             ORDER BY id LIMIT ?2 OFFSET ?3",
            session,
            skip,
            take,
        )
    }

    fn texts(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>> {
        // The core writes each message's kind first (serde's internal tag),
        // so the long tool output is never parsed. The contract test holds
        // it to that.
        self.read(
            "SELECT message FROM (
                 SELECT id, message FROM agent_messages WHERE session_id = ?1
                 ORDER BY id LIMIT ?2 OFFSET ?3
             )
             WHERE substr(message, 1, 20) = '{\"kind\":\"user_text\",'
                OR substr(message, 1, 25) = '{\"kind\":\"assistant_text\",'
             ORDER BY id",
            session,
            skip,
            take,
        )
    }

    fn remove(&self, session: &SessionId) -> Result<()> {
        self.db()
            .execute("DELETE FROM agent_sessions WHERE id = ?1", [&session.0])
            .map_err(db_error)?;
        Ok(())
    }

    /// The core drops what belongs to removed projects and forgotten
    /// sessions when it loads it.
    fn load_orchestration(&self) -> Result<Vec<(String, String)>> {
        let db = self.db();
        let mut query = db
            .prepare_cached("SELECT key, value FROM orchestration ORDER BY key")
            .map_err(db_error)?;
        query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(db_error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db_error)
    }

    fn save_orchestration(&self, changed: &[(String, String)], gone: &[String]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction().map_err(db_error)?;
        for key in gone {
            tx.execute("DELETE FROM orchestration WHERE key = ?1", [key])
                .map_err(db_error)?;
        }
        for (key, value) in changed {
            tx.execute(
                "INSERT INTO orchestration (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)
    }

    fn load_direct(&self) -> Result<Option<String>> {
        self.setting(DIRECT)
    }

    fn save_direct(&self, json: &str) -> Result<()> {
        self.set_setting(DIRECT, json)
    }

    fn journal_append(&self, journal: &str, entry: &str) -> Result<u64> {
        // One statement on the one connection: the number cannot be taken
        // twice.
        let number: i64 = self
            .db()
            .prepare_cached(
                "INSERT INTO journal (journal, number, entry)
                 SELECT ?1, COALESCE(MAX(number), 0) + 1, ?2 FROM journal WHERE journal = ?1
                 RETURNING number",
            )
            .map_err(db_error)?
            .query_row(params![journal, entry], |row| row.get(0))
            .map_err(db_error)?;
        Ok(u64::try_from(number).unwrap_or_default())
    }

    fn journal_read(&self, journal: &str, after: u64, take: usize) -> Result<Vec<(u64, String)>> {
        let after = i64::try_from(after).unwrap_or(i64::MAX);
        let take = i64::try_from(take).unwrap_or(i64::MAX);
        let db = self.db();
        let mut select = db
            .prepare_cached(
                "SELECT number, entry FROM journal WHERE journal = ?1 AND number > ?2
                 ORDER BY number LIMIT ?3",
            )
            .map_err(db_error)?;
        select
            .query_map(params![journal, after, take], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(db_error)?
            .map(|row| {
                let (number, entry) = row.map_err(db_error)?;
                Ok((u64::try_from(number).unwrap_or_default(), entry))
            })
            .collect()
    }

    fn journal_compact(&self, journal: &str, through: u64, snapshot: &str) -> Result<()> {
        let through = i64::try_from(through).unwrap_or(i64::MAX);
        let mut db = self.db();
        let tx = db.transaction().map_err(db_error)?;
        let replaced = tx
            .execute(
                "UPDATE journal SET entry = ?3 WHERE journal = ?1 AND number = ?2",
                params![journal, through, snapshot],
            )
            .map_err(db_error)?;
        if replaced == 0 {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                format!("entry {through} of journal {journal}"),
            ));
        }
        tx.execute(
            "DELETE FROM journal WHERE journal = ?1 AND number < ?2",
            params![journal, through],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)
    }

    fn journals(&self) -> Result<Vec<String>> {
        let db = self.db();
        let mut select = db
            .prepare_cached("SELECT DISTINCT journal FROM journal ORDER BY journal")
            .map_err(db_error)?;
        select
            .query_map([], |row| row.get(0))
            .map_err(db_error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db_error)
    }

    fn journal_remove(&self, journal: &str) -> Result<()> {
        self.db()
            .execute("DELETE FROM journal WHERE journal = ?1", [journal])
            .map_err(db_error)
            .map(drop)
    }
}

impl Store {
    /// The messages `sql` selects for `session` with a limit (`?2`) and an
    /// offset (`?3`), oldest first.
    fn read(
        &self,
        sql: &str,
        session: &SessionId,
        skip: u64,
        take: usize,
    ) -> Result<Vec<AgentMessage>> {
        let db = self.db();
        let mut query = db.prepare_cached(sql).map_err(db_error)?;
        let take = i64::try_from(take).unwrap_or(i64::MAX);
        let skip = i64::try_from(skip).unwrap_or(i64::MAX);
        query
            .query_map(params![session.0, take, skip], |row| {
                row.get::<_, String>(0)
            })
            .map_err(db_error)?
            .map(|json| {
                let json = json.map_err(db_error)?;
                serde_json::from_str(&json)
                    .map_err(|e| internal(format!("transcript of session {}: {e}", session.0)))
            })
            .collect()
    }

    fn setting(&self, key: &str) -> Result<Option<String>> {
        self.db()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(db_error)
    }

    fn set_setting(&self, key: &str, json: &str) -> Result<()> {
        self.db()
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, json],
            )
            .map_err(db_error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ovra_core::fakes::MemorySessions;
    use ovra_core::protocol::agents::{AgentKind, AgentStatus, SessionMode, TurnUsage};
    use ovra_core::protocol::projects::ProjectId;
    use ovra_core::services::ProjectStore;
    use tempfile::TempDir;

    use super::*;

    fn session(id: &str, project: &ProjectId) -> StoredSession {
        StoredSession {
            info: SessionInfo {
                id: SessionId(id.into()),
                project: project.clone(),
                agent: AgentKind::Claude,
                mode: SessionMode::Direct,
                status: AgentStatus::Idle,
                title: format!("task {id}"),
                named: false,
                kind: None,
                kind_chosen: false,
                usage: TurnUsage::default(),
                resumable: false,
                billing: None,
                sandbox: None,
                sandbox_reported: false,
                account: None,
                undone_from: None,
                can_undo_go_back: false,
                no_web: false,
                model: None,
                effort: None,
                context_size: Default::default(),
                pick: None,
                planning: false,
                queue: Vec::new(),
                started_ms: Some(1),
                active_ms: Some(2),
                status_since_ms: Some(2),
                activity: None,
                access: None,
                background: Vec::new(),
                grants: Vec::new(),
                agreed: Vec::new(),
                interrupted: false,
                turn_stopped: false,
                idle_at_quit: false,
                terminal: false,
                stuck: None,
                plan_wait_ms: None,
                wait_retry: false,
                schedule: None,
            },
            agent_session: None,
        }
    }

    fn said(text: &str) -> AgentMessage {
        AgentMessage::AssistantText {
            at_ms: None,
            text: text.into(),
            parent: None,
        }
    }

    /// The behaviour every `SessionStore` must have.
    fn contract(store: &dyn SessionStore, project: &ProjectId) {
        let (mut a, b) = (session("s1", project), session("s2", project));
        store.save(&a).expect("save a");
        store.save(&b).expect("save b");
        for text in ["one", "two", "three"] {
            store.append(&a.info.id, &said(text)).expect("append");
        }
        a.agent_session = Some("claude-1".into());
        a.info.status = AgentStatus::Stopped;
        // A research session started without the web keeps that.
        a.info.mode = SessionMode::Research;
        a.info.no_web = true;
        store.save(&a).expect("update a");

        let loaded = store.load(2).expect("load");
        assert_eq!(
            loaded,
            [
                (a.clone(), vec![said("two"), said("three")]),
                (b.clone(), vec![])
            ]
        );
        // The rest is read when asked for.
        assert_eq!(store.count(&a.info.id).expect("count"), 3);
        assert_eq!(store.count(&b.info.id).expect("count"), 0);
        let read = store.messages(&a.info.id, 0, 1).expect("first");
        assert_eq!(read, [said("one")]);
        let read = store.messages(&a.info.id, 1, 5).expect("rest");
        assert_eq!(read, [said("two"), said("three")]);
        assert!(store.messages(&b.info.id, 0, 5).expect("none").is_empty());
        // Only texts, from the same window: tool calls and output are left out.
        let call = AgentMessage::ToolResult {
            tool_use_id: "t".into(),
            output: "out".into(),
            is_error: false,
            parent: None,
        };
        let asked = AgentMessage::UserText {
            at_ms: None,
            text: "go".into(),
            from: ovra_core::protocol::agents::MessageFrom::Person,
        };
        store.append(&b.info.id, &asked).expect("append");
        store.append(&b.info.id, &call).expect("append");
        store.append(&b.info.id, &said("done")).expect("append");
        let texts = store.texts(&b.info.id, 0, 10).expect("texts");
        assert_eq!(texts, [asked.clone(), said("done")]);
        assert_eq!(store.texts(&b.info.id, 1, 1).expect("texts"), []);
        assert_eq!(
            store.texts(&b.info.id, 1, 2).expect("texts"),
            [said("done")]
        );
        let unknown = SessionId("nobody".into());
        assert_eq!(store.count(&unknown).expect("count"), 0);
        store.remove(&SessionId("s2".into())).expect("remove");
        let ids: Vec<_> = store
            .load(10)
            .expect("load")
            .into_iter()
            .map(|(s, _)| s.info.id.0)
            .collect();
        assert_eq!(ids, ["s1"]);

        assert_eq!(store.load_orchestration().expect("load"), []);
        let part = |key: &str, value: &str| (key.to_owned(), value.to_owned());
        let parts = [part("tasks", "[1]"), part("boards/t1", "{}")];
        store.save_orchestration(&parts, &[]).expect("save");
        let changed = [part("tasks", "[2]"), part("ready", "{}")];
        store
            .save_orchestration(&changed, &["boards/t1".into()])
            .expect("replace");
        let kept = store.load_orchestration().expect("load");
        assert_eq!(kept, [part("ready", "{}"), part("tasks", "[2]")]);

        assert_eq!(store.load_direct().expect("load"), None);
        store.save_direct("{\"d\":1}").expect("save");
        store.save_direct("{\"d\":2}").expect("replace");
        let kept = store.load_direct().expect("load");
        assert_eq!(kept.as_deref(), Some("{\"d\":2}"));
        // The two are kept apart.
        assert_eq!(store.load_orchestration().expect("load").len(), 2);

        journal(store);
    }

    /// The journal part of the contract (ADR 0042).
    fn journal(store: &dyn SessionStore) {
        let entries = |pairs: &[(u64, &str)]| -> Vec<(u64, String)> {
            pairs.iter().map(|(n, e)| (*n, (*e).to_owned())).collect()
        };
        assert_eq!(store.journals().expect("list"), Vec::<String>::new());
        assert_eq!(store.journal_read("task/t1", 0, 10).expect("read"), []);
        for (i, entry) in ["a", "b", "c", "d"].iter().enumerate() {
            let number = store.journal_append("task/t1", entry).expect("append");
            assert_eq!(number, i as u64 + 1);
        }
        assert_eq!(
            store.journal_append("coordinator/p1", "x").expect("append"),
            1
        );
        assert_eq!(
            store.journal_read("task/t1", 1, 2).expect("read"),
            entries(&[(2, "b"), (3, "c")])
        );
        assert!(store.journal_compact("task/t1", 9, "s").is_err());
        assert!(store.journal_compact("nobody", 1, "s").is_err());
        store
            .journal_compact("task/t1", 3, "snap")
            .expect("compact");
        assert_eq!(
            store.journal_read("task/t1", 0, 10).expect("read"),
            entries(&[(3, "snap"), (4, "d")])
        );
        // Numbering goes on after a compaction.
        assert_eq!(store.journal_append("task/t1", "e").expect("append"), 5);
        assert_eq!(
            store.journals().expect("list"),
            ["coordinator/p1", "task/t1"]
        );
        store.journal_remove("coordinator/p1").expect("remove");
        assert_eq!(store.journals().expect("list"), ["task/t1"]);
        assert_eq!(
            store.journal_append("coordinator/p1", "y").expect("append"),
            1
        );
        store.journal_remove("coordinator/p1").expect("remove");
    }

    #[test]
    fn the_fake_keeps_sessions() {
        contract(&MemorySessions::default(), &ProjectId("p1".into()));
    }

    #[test]
    fn the_database_keeps_sessions_across_opens() {
        let dir = TempDir::new().expect("temp dir");
        let folder = dir.path().join("work");
        std::fs::create_dir(&folder).expect("folder");
        let data = dir.path().join("data");
        let store = Store::open(&data).expect("open");
        let project = store.add(Path::new(&folder)).expect("add").id;
        contract(&store, &project);
        drop(store);

        let store = Store::open(&data).expect("reopen");
        assert_eq!(store.load(10).expect("load").len(), 1);
        assert!(!store.load_orchestration().expect("load").is_empty());
        assert!(store.load_direct().expect("load").is_some());
        assert_eq!(
            store.journal_read("task/t1", 0, 10).expect("read"),
            [
                (3, "snap".to_owned()),
                (4, "d".to_owned()),
                (5, "e".to_owned())
            ]
        );
        // A project's sessions go with it.
        ProjectStore::remove(&store, &project).expect("remove project");
        assert!(store.load(10).expect("load").is_empty());
    }
}
