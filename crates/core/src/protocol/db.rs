//! `db.*`: the work dir's databases in the side panel's Data tab
//! (`docs/specs/databases.md`). Agents reach them through their own IDE
//! tools (`Core::db_*`), not through these requests.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;
use super::{ErrorCode, ProtocolError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum DbRequest {
    /// The databases found in the work dir of `session` (the project
    /// folder without one). Answers `db.list`.
    #[serde(rename = "db.list")]
    List {
        project: ProjectId,
        #[serde(default)]
        session: Option<SessionId>,
    },
    /// What the task's agents and the person ran there, newest first, and
    /// the snapshots kept. Answers `db.history`.
    #[serde(rename = "db.history")]
    History {
        project: ProjectId,
        #[serde(default)]
        session: Option<SessionId>,
    },
    /// The person's own statement, run as written. Answers `db.rows`.
    #[serde(rename = "db.run")]
    Run {
        project: ProjectId,
        #[serde(default)]
        session: Option<SessionId>,
        db: DbId,
        sql: String,
    },
    /// Puts a snapshot back (the Undo of a snapshot line). Answers `ok`.
    #[serde(rename = "db.restore")]
    Restore {
        project: ProjectId,
        #[serde(default)]
        session: Option<SessionId>,
        snapshot: SnapshotId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum DbResponse {
    #[serde(rename = "db.list")]
    List(Vec<DbInfo>),
    #[serde(rename = "db.history")]
    History(DbHistory),
    #[serde(rename = "db.rows")]
    Rows(DbRows),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum DbEvent {
    /// The history or the snapshots of a work dir changed.
    #[serde(rename = "db.changed")]
    Changed {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
    },
}

/// Where a database was found: `env:DATABASE_URL`, `compose:db` or
/// `file:prisma/dev.db`. Only that shape is taken.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DbId(String);

impl DbId {
    pub fn parse(id: &str) -> Result<Self, ProtocolError> {
        let ok = id.len() <= 200
            && id.split_once(':').is_some_and(|(source, rest)| {
                matches!(source, "env" | "compose" | "file")
                    && !rest.is_empty()
                    && !rest.starts_with(['/', '-', '.'])
                    && !rest.split('/').any(|part| part.is_empty() || part == "..")
                    && rest
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_-./".contains(c))
            });
        if ok {
            Ok(Self(id.to_owned()))
        } else {
            Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "a database id is env:<KEY>, compose:<service> or file:<path>, from db_list",
            ))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for DbId {
    type Error = ProtocolError;
    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::parse(&id)
    }
}

impl From<DbId> for String {
    fn from(id: DbId) -> Self {
        id.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbKind {
    Postgres,
    Mysql,
    Sqlite,
}

/// A database found in a work dir. Never holds its password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbInfo {
    pub id: DbId,
    pub kind: DbKind,
    /// `postgres://app@localhost:5432/app` or `prisma/dev.db`.
    pub display: String,
    /// On this computer: a loopback host, a socket, or a file inside the
    /// work dir. Anything else is remote and asks the person.
    pub local: bool,
    /// The client program this computer lacks (`psql`), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
}

/// A statement's answer: rows, or for a change, how many it changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbRows {
    pub columns: Vec<String>,
    /// `None` is SQL NULL.
    pub rows: Vec<Vec<Option<String>>>,
    /// Rows or bytes were left out past the limit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<u64>,
}

/// Tables and their columns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbSchema {
    pub tables: Vec<DbTable>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbTable {
    pub name: String,
    pub columns: Vec<DbColumn>,
    /// `CREATE INDEX ...` lines and foreign keys, for one table asked by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbColumn {
    pub name: String,
    /// The type as the database names it.
    #[serde(rename = "type")]
    pub ty: String,
    pub nullable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key: bool,
}

/// Assigned by the core when a snapshot is taken.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SnapshotId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbSnapshot {
    pub id: SnapshotId,
    pub db: DbId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub at_ms: u64,
    pub bytes: u64,
    /// Ovra took it before a schema change, not the agent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
}

/// Who ran a statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DbWho {
    Person,
    Agent { session: SessionId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbAction {
    Read,
    Change,
    Snapshot,
    Restore,
}

/// One line of the Data tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbEntry {
    pub n: u64,
    pub at_ms: u64,
    pub who: DbWho,
    pub db: DbId,
    pub action: DbAction,
    /// The statement, or the snapshot's label.
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<DbRows>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SnapshotId>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbHistory {
    /// Newest first.
    pub entries: Vec<DbEntry>,
    /// Newest first.
    pub snapshots: Vec<DbSnapshot>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    fn id(s: &str) -> DbId {
        DbId::parse(s).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn wire_format_is_stable() {
        let project = || ProjectId("p".into());
        let session = || Some(SessionId("s".into()));
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Db(DbRequest::List { project: project(), session: session() }),
                Request::Db(DbRequest::History { project: project(), session: None }),
                Request::Db(DbRequest::Run { project: project(), session: session(), db: id("env:DATABASE_URL"), sql: "select 1".into() }),
                Request::Db(DbRequest::Restore { project: project(), session: session(), snapshot: SnapshotId("3".into()) }),
            ],
            "responses": [
                Response::Db(DbResponse::List(vec![DbInfo {
                    id: id("compose:db"), kind: DbKind::Postgres,
                    display: "postgres://app@localhost:5432/app".into(), local: true, missing: Some("psql".into()),
                }])),
                Response::Db(DbResponse::Rows(DbRows {
                    columns: vec!["id".into(), "name".into()],
                    rows: vec![vec![Some("1".into()), None]], truncated: true, changed: None,
                })),
                Response::Db(DbResponse::History(DbHistory {
                    entries: vec![DbEntry {
                        n: 2, at_ms: 5, who: DbWho::Agent { session: SessionId("s".into()) }, db: id("file:prisma/dev.db"),
                        action: DbAction::Snapshot, text: "before migration".into(), rows: None, error: None,
                        snapshot: Some(SnapshotId("3".into())),
                    }],
                    snapshots: vec![DbSnapshot {
                        id: SnapshotId("3".into()), db: id("file:prisma/dev.db"), label: None, at_ms: 5, bytes: 10, auto: true,
                    }],
                })),
            ],
            "events": [Event::Db(DbEvent::Changed { project: project(), session: session() })],
        }));
    }

    #[test]
    fn ids_name_where_a_database_was_found() {
        for good in [
            "env:DATABASE_URL",
            "compose:db-1",
            "file:prisma/dev.db",
            "file:app.sqlite3",
        ] {
            assert!(DbId::parse(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "DATABASE_URL",
            "url:postgres://x",
            "env:",
            "file:/etc/passwd",
            "file:../x.db",
            "file:a/../../x.db",
            "file:a//b.db",
            "file:-x",
            "file:.env",
            "env:A B",
            "compose:db;rm",
        ] {
            assert!(DbId::parse(bad).is_err(), "{bad}");
        }
        let wire: Result<DbId, _> = serde_json::from_str("\"file:../x\"");
        assert!(wire.is_err());
    }
}
