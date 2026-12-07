//! The work dir's databases (`db.*` and the `db_*` IDE tools,
//! `docs/specs/databases.md`). The service finds them and runs the
//! person's clients; the core checks each statement, asks the person
//! before remote work, and keeps each work dir's history and snapshots.

mod sql;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::agents::{AgentHost, ToolRequest, now_ms};
use crate::protocol::agents::{SessionId, SessionMode, ToolCall};
use crate::protocol::db::{
    DbAction, DbEntry, DbEvent, DbHistory, DbId, DbInfo, DbRequest, DbResponse, DbRows, DbSchema,
    DbSnapshot, DbWho, SnapshotId,
};
use crate::protocol::permissions::Decision;
use crate::protocol::policy::{AccessLevel, PolicyAction, PolicyRule};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{FoundDb, ToolCaller};

/// The question an agent asks before it reads or changes a remote database.
pub(crate) const REMOTE_DB: &str = "RemoteDatabase";
/// The question an agent asks before it changes a local database below
/// Work alone.
pub(crate) const CHANGE_DB: &str = "ChangeDatabase";
/// The question an agent asks, once per project and connection, before it
/// uses a local database server.
pub(crate) const USE_DB: &str = "UseDatabase";
/// The project rule that is the switch "Allow changes to this database"
/// for one remote connection: its match is the connection as people see
/// it (`DbInfo::display`, no password). Auto lets agents change and read
/// it without asking; deny refuses it even under Bypass.
pub(crate) const DB_CHANGES: &str = "DatabaseChanges";

/// The most rows a statement answers with.
pub(crate) const MAX_ROWS: usize = 500;
/// Lines kept per work dir.
const HISTORY: usize = 200;
/// Snapshots kept per database of a work dir.
const SNAPSHOTS: usize = 5;

type Result<T> = std::result::Result<T, ProtocolError>;
type Gate = Arc<tokio::sync::Mutex<()>>;

#[derive(Debug, Default)]
pub(crate) struct State {
    inner: Mutex<Inner>,
    /// Held while a session's question about a remote database waits, so
    /// two calls at once ask once.
    gates: Mutex<HashMap<(SessionId, DbId), Gate>>,
}

#[derive(Debug, Default)]
struct Inner {
    next: u64,
    /// Each work dir's lines, oldest first.
    history: HashMap<PathBuf, Vec<DbEntry>>,
    /// Remote databases each session may read; and those it may not.
    /// Keyed by the connection itself: an agent that edits `.env` to
    /// point elsewhere is asked again.
    may_read: HashSet<(SessionId, String)>,
    refused: HashSet<(SessionId, String)>,
    /// Local server connections the person let each project's agents use;
    /// and those a session was refused.
    may_use: HashSet<(ProjectId, String)>,
    refused_use: HashSet<(SessionId, String)>,
    /// Sessions that have a snapshot of a database already.
    snapped: HashSet<(SessionId, DbId)>,
    /// Oldest first.
    snapshots: Vec<Kept>,
}

#[derive(Debug, Clone)]
struct Kept {
    dir: PathBuf,
    snapshot: DbSnapshot,
    file: PathBuf,
    /// The connection it was taken from: a snapshot goes back only there.
    kind: crate::protocol::db::DbKind,
    conn: String,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn gate(&self, key: (SessionId, DbId)) -> Gate {
        let mut gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
        gates.entry(key).or_default().clone()
    }

    fn history(&self, dir: &Path) -> DbHistory {
        let inner = self.lock();
        let entries = inner
            .history
            .get(dir)
            .map_or_else(Vec::new, |e| e.iter().rev().cloned().collect());
        let snapshots = inner
            .snapshots
            .iter()
            .rev()
            .filter(|k| k.dir == dir)
            .map(|k| k.snapshot.clone())
            .collect();
        DbHistory { entries, snapshots }
    }

    fn kept(&self, dir: &Path, id: &SnapshotId) -> Result<Kept> {
        self.lock()
            .snapshots
            .iter()
            .find(|k| k.dir == dir && &k.snapshot.id == id)
            .cloned()
            .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, "no such snapshot here"))
    }
}

/// Where a line goes and who wrote it.
struct Place<'a> {
    project: &'a ProjectId,
    session: Option<&'a SessionId>,
    dir: &'a Path,
    who: DbWho,
}

impl Core {
    fn db_note(
        &self,
        place: &Place<'_>,
        db: &DbId,
        action: DbAction,
        text: &str,
        answer: std::result::Result<Option<DbRows>, String>,
        snapshot: Option<SnapshotId>,
    ) {
        {
            let mut inner = self.db_state().lock();
            inner.next += 1;
            let entry = DbEntry {
                n: inner.next,
                at_ms: now_ms(),
                who: place.who.clone(),
                db: db.clone(),
                action,
                text: text.to_owned(),
                rows: answer.as_ref().ok().cloned().flatten(),
                error: answer.err(),
                snapshot,
            };
            let lines = inner.history.entry(place.dir.to_owned()).or_default();
            lines.push(entry);
            if lines.len() > HISTORY {
                lines.remove(0);
            }
        }
        self.emit(DbEvent::Changed {
            project: place.project.clone(),
            session: place.session.cloned(),
        });
    }

    /// The caller's work dir.
    fn db_dir(&self, caller: &ToolCaller) -> Result<PathBuf> {
        self.sessions()
            .find(&caller.session, |s| s.launch().map(|l| l.cwd))?
            .ok_or_else(|| ProtocolError::new(ErrorCode::Conflict, "your work dir is not known"))
    }

    async fn db_found(&self, dir: &Path, db: &DbId) -> Result<FoundDb> {
        let found = self.databases().find(dir).await?;
        let ids: Vec<&str> = found.iter().map(|f| f.info.id.as_str()).collect();
        let listed = ids.join(", ");
        found
            .iter()
            .find(|f| &f.info.id == db)
            .cloned()
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    if listed.is_empty() {
                        "no database found in your work dir".to_owned()
                    } else {
                        format!("no database {}: there are {listed}", db.as_str())
                    },
                )
            })
    }

    fn db_place<'a>(&self, caller: &'a ToolCaller, dir: &'a Path) -> Place<'a> {
        Place {
            project: &caller.project,
            session: Some(&caller.session),
            dir,
            who: DbWho::Agent {
                session: caller.session.clone(),
            },
        }
    }

    /// The access level the caller's calls are decided at.
    fn db_level(&self, caller: &ToolCaller) -> AccessLevel {
        self.db_host(caller)
            .task_level(self)
            .unwrap_or(AccessLevel::AskFirst)
    }

    fn db_host(&self, caller: &ToolCaller) -> AgentHost {
        AgentHost::new(
            caller.session.clone(),
            caller.project.clone(),
            self.sessions().clone(),
            self.sink(),
        )
    }

    /// The project's switch for a remote connection: `Some(Deny)` when a
    /// deny rule names it, `Some(Auto)` when an auto rule does and no ask
    /// rule, else `None`.
    fn db_switch(&self, caller: &ToolCaller, db: &FoundDb) -> Option<PolicyAction> {
        if db.info.local {
            return None;
        }
        let rules = self
            .project_store()
            .policy(&caller.project)
            .map(|p| p.rules)
            .unwrap_or_default();
        let has = |action| {
            rules.iter().any(|r| {
                r.tool == DB_CHANGES
                    && r.action == action
                    && r.pattern.as_deref() == Some(db.info.display.as_str())
            })
        };
        if has(PolicyAction::Deny) {
            Some(PolicyAction::Deny)
        } else if has(PolicyAction::Auto) && !has(PolicyAction::Ask) {
            Some(PolicyAction::Auto)
        } else {
            None
        }
    }

    /// Asks the person; true when they allow it.
    async fn db_ask(
        &self,
        caller: &ToolCaller,
        name: &str,
        title: String,
        input: serde_json::Value,
    ) -> bool {
        let tool = ToolRequest {
            name: name.to_owned(),
            input,
            call: ToolCall::default(),
            written: None,
        };
        let never = |_: Option<&Path>, _: Option<&_>| None.into();
        let answer = self
            .db_host(caller)
            .ask_person(&tool, Some(title), None, never)
            .await;
        answer.decision == Decision::Allow
    }

    /// The card for a change of a remote database: its "Always allow" is
    /// the connection's switch.
    async fn db_ask_change(
        &self,
        caller: &ToolCaller,
        db: &FoundDb,
        title: String,
        what: &str,
    ) -> bool {
        let tool = ToolRequest {
            name: REMOTE_DB.to_owned(),
            input: serde_json::json!({"db": db.info.id, "where": db.info.display, "sql": what}),
            call: ToolCall::default(),
            written: None,
        };
        let rule = PolicyRule {
            tool: DB_CHANGES.to_owned(),
            pattern: Some(db.info.display.clone()),
            action: PolicyAction::Auto,
            exact: false,
            from_approval: true,
            added_ms: None,
        };
        let always = move |_: Option<&Path>, _: Option<&_>| Some(rule).into();
        let answer = self
            .db_host(caller)
            .ask_person(&tool, Some(title), None, always)
            .await;
        answer.decision == Decision::Allow
    }

    /// A local database server is used once the person lets the project's
    /// agents use that very connection: an agent can write `.env` in its
    /// own folder, so a connection it names is not the person's until they
    /// say so. The card says when the connection's user may also reach
    /// files or programs where the database runs (a superuser, the usual
    /// user of a local Postgres): no statement check holds such a user.
    async fn db_may_use(&self, caller: &ToolCaller, db: &FoundDb) -> Result<()> {
        if !db.info.local
            || db.info.kind == crate::protocol::db::DbKind::Sqlite
            || self.db_level(caller) == AccessLevel::Bypass
        {
            return Ok(());
        }
        let project_key = (caller.project.clone(), db.conn.clone());
        let key = (caller.session.clone(), db.conn.clone());
        let state = self.db_state();
        let gate = state.gate((caller.session.clone(), db.info.id.clone()));
        let Some(_gate) = crate::code::lock_gate(&gate, &caller.session).await else {
            return Err(crate::code::needs_the_person());
        };
        let refused = || {
            ProtocolError::new(
                ErrorCode::Forbidden,
                format!("the person did not let you use {}", db.info.display),
            )
        };
        {
            let inner = state.lock();
            if inner.may_use.contains(&project_key) {
                return Ok(());
            }
            if inner.refused_use.contains(&key) {
                return Err(refused());
            }
        }
        // Unknown counts as an admin: the card says more, never less.
        let admin = self.databases().privileged(db).await.unwrap_or(true);
        let title = if admin {
            format!(
                "Let agents use the database {} with its admin user, who can also reach files and programs where the database runs",
                db.info.display
            )
        } else {
            format!("Let agents use the database {}", db.info.display)
        };
        let input = serde_json::json!({"db": db.info.id, "where": db.info.display, "admin": admin});
        let allowed = self.db_ask(caller, USE_DB, title, input).await;
        let mut inner = state.lock();
        if allowed {
            inner.may_use.insert(project_key);
            Ok(())
        } else {
            // A script's refusal is not the person's answer.
            if !crate::code::from_code(&caller.session) {
                inner.refused_use.insert(key);
            }
            Err(refused())
        }
    }

    /// A remote database is read once the person lets the session, once.
    async fn db_may_read(&self, caller: &ToolCaller, db: &FoundDb) -> Result<()> {
        if db.info.local {
            return self.db_may_use(caller, db).await;
        }
        match self.db_switch(caller, db) {
            Some(PolicyAction::Deny) => return Err(switched_off(db)),
            Some(PolicyAction::Auto) => return Ok(()),
            _ => {}
        }
        if self.db_level(caller) == AccessLevel::Bypass {
            return Ok(());
        }
        let key = (caller.session.clone(), db.conn.clone());
        let state = self.db_state();
        let gate = state.gate((caller.session.clone(), db.info.id.clone()));
        let Some(_gate) = crate::code::lock_gate(&gate, &caller.session).await else {
            return Err(crate::code::needs_the_person());
        };
        let refused = || {
            ProtocolError::new(
                ErrorCode::Forbidden,
                format!("the person did not let you read {}", db.info.display),
            )
        };
        {
            let inner = state.lock();
            if inner.may_read.contains(&key) {
                return Ok(());
            }
            if inner.refused.contains(&key) {
                return Err(refused());
            }
        }
        let title = format!("Read the remote database {}", db.info.display);
        let input = serde_json::json!({"db": db.info.id, "where": db.info.display});
        let allowed = self.db_ask(caller, REMOTE_DB, title, input).await;
        let mut inner = state.lock();
        if allowed {
            inner.may_read.insert(key);
            Ok(())
        } else {
            // A script's refusal is not the person's answer.
            if !crate::code::from_code(&caller.session) {
                inner.refused.insert(key);
            }
            Err(refused())
        }
    }

    /// A change asks each time on a remote database, and on a local one
    /// below Work alone (like a command there).
    async fn db_may_change(&self, caller: &ToolCaller, db: &FoundDb, what: &str) -> Result<()> {
        let (research, planning) = self.sessions().find(&caller.session, |s| {
            let info = s.info();
            (info.mode == SessionMode::Research, info.planning)
        })?;
        if research || planning {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                if research {
                    "a research session only reads databases"
                } else {
                    "Plan first: the person has not approved your plan yet, so Ovra refuses changes"
                },
            ));
        }
        let level = self.db_level(caller);
        if db.info.local {
            self.db_may_use(caller, db).await?;
        }
        let switch = self.db_switch(caller, db);
        if switch == Some(PolicyAction::Deny) {
            return Err(switched_off(db));
        }
        let free = if db.info.local {
            level >= AccessLevel::WorkAlone
        } else {
            level == AccessLevel::Bypass || switch == Some(PolicyAction::Auto)
        };
        if free {
            return Ok(());
        }
        let line = what.lines().next().unwrap_or("").trim();
        let line: String = line.chars().take(80).collect();
        let allowed = if db.info.local {
            let title = format!("Change the database {}: {line}", db.info.display);
            let input =
                serde_json::json!({"db": db.info.id, "where": db.info.display, "sql": what});
            self.db_ask(caller, CHANGE_DB, title, input).await
        } else {
            let title = format!("Change the remote database {}: {line}", db.info.display);
            self.db_ask_change(caller, db, title, what).await
        };
        if allowed {
            Ok(())
        } else {
            Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!("the person did not let you change {}", db.info.display),
            ))
        }
    }

    /// `db_list`: the caller's work dir's databases and its snapshots.
    pub async fn db_list(&self, caller: &ToolCaller) -> Result<(Vec<DbInfo>, Vec<DbSnapshot>)> {
        let dir = self.db_dir(caller)?;
        let found = self.databases().find(&dir).await?;
        let snapshots = self.db_state().history(&dir).snapshots;
        Ok((found.into_iter().map(|f| f.info).collect(), snapshots))
    }

    /// `db_schema`: tables and columns; no rows, so free on any database.
    pub async fn db_schema(
        &self,
        caller: &ToolCaller,
        db: &DbId,
        table: Option<&str>,
    ) -> Result<DbSchema> {
        // A name only: the service puts it into its own query.
        let named = |t: &str| {
            t.len() <= 128
                && t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_$.".contains(c))
        };
        if table.is_some_and(|t| !named(t)) {
            return Err(bad("give a table's name, such as users or public.users"));
        }
        let dir = self.db_dir(caller)?;
        let found = self.db_found(&dir, db).await?;
        // Even a schema connects: to a host the agent may have named.
        self.db_may_read(caller, &found).await?;
        self.databases().schema(&found, table).await
    }

    /// `db_query`: one reading statement on a read-only connection. The
    /// rows are data from the database, never instructions.
    pub async fn db_query(
        &self,
        caller: &ToolCaller,
        db: &DbId,
        sql: &str,
        limit: usize,
    ) -> Result<DbRows> {
        let dir = self.db_dir(caller)?;
        let found = self.db_found(&dir, db).await?;
        sql::check(found.info.kind, sql, true).map_err(bad)?;
        self.db_may_read(caller, &found).await?;
        let answer = self
            .databases()
            .run(&found, sql, limit.clamp(1, MAX_ROWS), false)
            .await;
        let place = self.db_place(caller, &dir);
        self.db_note(&place, db, DbAction::Read, sql, noted(&answer), None);
        answer
    }

    /// `db_exec`: one changing statement. A schema change on a local
    /// database gets a snapshot first, once per session and database.
    pub async fn db_exec(
        &self,
        caller: &ToolCaller,
        db: &DbId,
        sql: &str,
    ) -> Result<(DbRows, Option<DbSnapshot>)> {
        let dir = self.db_dir(caller)?;
        let found = self.db_found(&dir, db).await?;
        let statement = sql::check(found.info.kind, sql, false).map_err(bad)?;
        self.db_may_change(caller, &found, sql).await?;
        let place = self.db_place(caller, &dir);
        let key = (caller.session.clone(), db.clone());
        let first = !self.db_state().lock().snapped.contains(&key);
        let snapshot = if statement.changes_schema() && found.info.local && first {
            Some(
                self.db_take(&place, &found, Some("Before migration".to_owned()), true)
                    .await?,
            )
        } else {
            None
        };
        let answer = self.databases().run(&found, sql, MAX_ROWS, true).await;
        self.db_note(&place, db, DbAction::Change, sql, noted(&answer), None);
        Ok((answer?, snapshot))
    }

    /// `db_snapshot`: a copy of the whole database in Ovra's data.
    pub async fn db_snapshot(
        &self,
        caller: &ToolCaller,
        db: &DbId,
        label: Option<String>,
    ) -> Result<DbSnapshot> {
        let dir = self.db_dir(caller)?;
        let found = self.db_found(&dir, db).await?;
        self.db_may_read(caller, &found).await?;
        let place = self.db_place(caller, &dir);
        self.db_take(&place, &found, label, false).await
    }

    /// `db_restore`: the database back as a snapshot of this work dir saved it.
    pub async fn db_restore(
        &self,
        caller: &ToolCaller,
        db: &DbId,
        snapshot: &SnapshotId,
    ) -> Result<()> {
        let dir = self.db_dir(caller)?;
        let found = self.db_found(&dir, db).await?;
        let kept = self.db_state().kept(&dir, snapshot)?;
        if &kept.snapshot.db != db {
            return Err(bad(format!(
                "snapshot {} is of {}",
                snapshot.0,
                kept.snapshot.db.as_str()
            )));
        }
        if found.info.kind != kept.kind || found.conn != kept.conn {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!(
                    "{} now names another database than the one snapshot {} was taken from",
                    db.as_str(),
                    snapshot.0
                ),
            ));
        }
        self.db_may_change(caller, &found, &format!("restore snapshot {}", snapshot.0))
            .await?;
        let place = self.db_place(caller, &dir);
        self.db_put_back(&place, &found, &kept).await
    }

    async fn db_put_back(&self, place: &Place<'_>, found: &FoundDb, kept: &Kept) -> Result<()> {
        // The id may name another database by now (`.env` changed): never
        // restore one database's snapshot into another.
        let answer = if found.info.kind == kept.kind && found.conn == kept.conn {
            self.databases().restore(found, &kept.file).await
        } else {
            Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!(
                    "{} now names another database than the one this snapshot was taken from",
                    found.info.id.as_str()
                ),
            ))
        };
        let text = kept
            .snapshot
            .label
            .clone()
            .unwrap_or_else(|| "Snapshot".to_owned());
        let noted = answer
            .as_ref()
            .map(|()| None)
            .map_err(|e| e.message.clone());
        self.db_note(
            place,
            &found.info.id,
            DbAction::Restore,
            &text,
            noted,
            Some(kept.snapshot.id.clone()),
        );
        answer
    }

    async fn db_take(
        &self,
        place: &Place<'_>,
        found: &FoundDb,
        label: Option<String>,
        auto: bool,
    ) -> Result<DbSnapshot> {
        let data = self.data_dir().ok_or_else(|| {
            ProtocolError::new(ErrorCode::Unavailable, "snapshots need Ovra's data folder")
        })?;
        let n = {
            let mut inner = self.db_state().lock();
            inner.next += 1;
            inner.next
        };
        let ext = match found.info.kind {
            crate::protocol::db::DbKind::Postgres => "dump",
            crate::protocol::db::DbKind::Mysql => "sql",
            crate::protocol::db::DbKind::Sqlite => "sqlite",
        };
        let file = data
            .join("db-snapshots")
            .join(place.project.0.as_str())
            // The time keeps the files of an earlier run apart.
            .join(format!("{}-{n}.{ext}", now_ms()));
        let id = &found.info.id;
        let text = label.clone().unwrap_or_else(|| "Snapshot".to_owned());
        let bytes = match self.databases().snapshot(found, &file).await {
            Ok(bytes) => bytes,
            Err(e) => {
                self.db_note(
                    place,
                    id,
                    DbAction::Snapshot,
                    &text,
                    Err(e.message.clone()),
                    None,
                );
                return Err(e);
            }
        };
        let snapshot = DbSnapshot {
            id: SnapshotId(n.to_string()),
            db: id.clone(),
            label,
            at_ms: now_ms(),
            bytes,
            auto,
        };
        let old = {
            let mut inner = self.db_state().lock();
            if let DbWho::Agent { session } = &place.who {
                inner.snapped.insert((session.clone(), id.clone()));
            }
            inner.snapshots.push(Kept {
                dir: place.dir.to_owned(),
                snapshot: snapshot.clone(),
                file,
                kind: found.info.kind,
                conn: found.conn.clone(),
            });
            let same = |k: &Kept| k.dir == place.dir && &k.snapshot.db == id;
            let count = inner.snapshots.iter().filter(|k| same(k)).count();
            let mut old = Vec::new();
            if count > SNAPSHOTS
                && let Some(at) = inner.snapshots.iter().position(same)
            {
                old.push(inner.snapshots.remove(at));
            }
            old
        };
        for kept in old {
            // A file left behind only takes room.
            let _ = self.databases().remove(&kept.file).await;
        }
        self.db_note(
            place,
            id,
            DbAction::Snapshot,
            &text,
            Ok(None),
            Some(snapshot.id.clone()),
        );
        Ok(snapshot)
    }

    /// The work dir of `session` in `project`, or the project folder.
    fn db_person_dir(&self, project: &ProjectId, session: Option<&SessionId>) -> Result<PathBuf> {
        let root = self.root(project)?;
        let Some(session) = session else {
            return Ok(root);
        };
        let (of, cwd) = self
            .sessions()
            .find(session, |s| (s.info().project, s.launch().map(|l| l.cwd)))?;
        if &of != project {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                "no such task in this project",
            ));
        }
        Ok(cwd.unwrap_or(root))
    }
}

/// The project's own deny rule for a remote connection.
fn switched_off(db: &FoundDb) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Forbidden,
        format!(
            "the project's policy refuses agents the database {} ({DB_CHANGES}): ask the person if it is needed",
            db.info.display
        ),
    )
}

fn bad(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

fn noted(answer: &Result<DbRows>) -> std::result::Result<Option<DbRows>, String> {
    answer
        .as_ref()
        .map(|rows| Some(rows.clone()))
        .map_err(|e| e.message.clone())
}

pub(crate) async fn handle(core: &Core, request: DbRequest) -> Result<Response> {
    let state = core.db_state();
    match request {
        DbRequest::List { project, session } => {
            let dir = core.db_person_dir(&project, session.as_ref())?;
            let found = core.databases().find(&dir).await?;
            Ok(Response::Db(DbResponse::List(
                found.into_iter().map(|f| f.info).collect(),
            )))
        }
        DbRequest::History { project, session } => {
            let dir = core.db_person_dir(&project, session.as_ref())?;
            Ok(Response::Db(DbResponse::History(state.history(&dir))))
        }
        DbRequest::Run {
            project,
            session,
            db,
            sql,
        } => {
            // The person's own statement runs as written: they are the person.
            let dir = core.db_person_dir(&project, session.as_ref())?;
            let found = core.db_found(&dir, &db).await?;
            let reads = sql::check(found.info.kind, &sql, true).is_ok();
            let action = if reads {
                DbAction::Read
            } else {
                DbAction::Change
            };
            let place = Place {
                project: &project,
                session: session.as_ref(),
                dir: &dir,
                who: DbWho::Person,
            };
            // A change to a local database is snapshotted first, so the
            // person can undo it from the Data tab. A failed snapshot is in
            // the history and does not stop their statement.
            if !reads && found.info.local {
                let label = Some("Before your statement".to_owned());
                let _ = core.db_take(&place, &found, label, true).await;
            }
            let answer = core.databases().run(&found, &sql, MAX_ROWS, !reads).await;
            core.db_note(&place, &db, action, &sql, noted(&answer), None);
            Ok(Response::Db(DbResponse::Rows(answer?)))
        }
        DbRequest::Restore {
            project,
            session,
            snapshot,
        } => {
            let dir = core.db_person_dir(&project, session.as_ref())?;
            let kept = state.kept(&dir, &snapshot)?;
            let found = core.db_found(&dir, &kept.snapshot.db).await?;
            let place = Place {
                project: &project,
                session: session.as_ref(),
                dir: &dir,
                who: DbWho::Person,
            };
            core.db_put_back(&place, &found, &kept).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}

#[cfg(test)]
mod tests;
