use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::protocol::db::{DbColumn, DbId, DbInfo, DbKind, DbRows, DbSchema, DbTable};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{BoxFuture, Databases, FoundDb, Result};

use super::lock;

/// Finds `found` in every folder. Each run is recorded with whether it
/// could write, and answers `answer` (one row `1` by default), or the
/// error in `fail`. Snapshots and restores are recorded by path; a
/// snapshot is 42 bytes; removed files are recorded too.
#[derive(Debug, Default)]
pub struct FakeDatabases {
    pub found: Mutex<Vec<FoundDb>>,
    pub runs: Mutex<Vec<(DbId, String, bool)>>,
    pub answer: Mutex<Option<DbRows>>,
    pub fail: Mutex<Option<String>>,
    pub snapshots: Mutex<Vec<(DbId, PathBuf)>>,
    pub restores: Mutex<Vec<(DbId, PathBuf)>>,
    pub removed: Mutex<Vec<PathBuf>>,
    /// Every database's user is a superuser.
    pub privileged: Mutex<bool>,
}

impl FakeDatabases {
    /// One local SQLite file (`env:DATABASE_URL`) and one remote Postgres
    /// (`env:PROD_DATABASE_URL`).
    pub fn local_and_remote() -> Self {
        let db = |id: &str, kind: DbKind, display: &str, local: bool, conn: &str| FoundDb {
            info: DbInfo {
                id: DbId::parse(id).unwrap_or_else(|e| unreachable!("{e}")),
                kind,
                display: display.into(),
                local,
                missing: None,
            },
            conn: conn.into(),
        };
        Self {
            found: Mutex::new(vec![
                db(
                    "env:DATABASE_URL",
                    DbKind::Sqlite,
                    "dev.db",
                    true,
                    "/work/app/dev.db",
                ),
                db(
                    "env:PROD_DATABASE_URL",
                    DbKind::Postgres,
                    "postgres://app@db.example.com:5432/app",
                    false,
                    "postgres://app:secret@db.example.com:5432/app",
                ),
            ]),
            ..Self::default()
        }
    }
}

impl Databases for FakeDatabases {
    fn find<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<Vec<FoundDb>>> {
        let found = lock(&self.found).clone();
        Box::pin(async move { Ok(found) })
    }

    fn schema<'a>(
        &'a self,
        _: &'a FoundDb,
        table: Option<&'a str>,
    ) -> BoxFuture<'a, Result<DbSchema>> {
        let name = table.unwrap_or("users").to_owned();
        Box::pin(async move {
            Ok(DbSchema {
                tables: vec![DbTable {
                    name,
                    columns: vec![DbColumn {
                        name: "id".into(),
                        ty: "integer".into(),
                        nullable: false,
                        key: true,
                    }],
                    notes: Vec::new(),
                }],
            })
        })
    }

    fn run<'a>(
        &'a self,
        db: &'a FoundDb,
        sql: &'a str,
        _: usize,
        write: bool,
    ) -> BoxFuture<'a, Result<DbRows>> {
        lock(&self.runs).push((db.info.id.clone(), sql.to_owned(), write));
        let answer = match lock(&self.fail).clone() {
            Some(error) => Err(ProtocolError::new(ErrorCode::Internal, error)),
            None => Ok(lock(&self.answer).clone().unwrap_or_else(|| DbRows {
                columns: vec!["n".into()],
                rows: vec![vec![Some("1".into())]],
                ..DbRows::default()
            })),
        };
        Box::pin(async move { answer })
    }

    fn snapshot<'a>(&'a self, db: &'a FoundDb, to: &'a Path) -> BoxFuture<'a, Result<u64>> {
        lock(&self.snapshots).push((db.info.id.clone(), to.to_owned()));
        Box::pin(async { Ok(42) })
    }

    fn restore<'a>(&'a self, db: &'a FoundDb, from: &'a Path) -> BoxFuture<'a, Result<()>> {
        lock(&self.restores).push((db.info.id.clone(), from.to_owned()));
        Box::pin(async { Ok(()) })
    }

    fn privileged<'a>(&'a self, _: &'a FoundDb) -> BoxFuture<'a, Result<bool>> {
        let privileged = *lock(&self.privileged);
        Box::pin(async move { Ok(privileged) })
    }

    fn remove<'a>(&'a self, file: &'a Path) -> BoxFuture<'a, Result<()>> {
        lock(&self.removed).push(file.to_owned());
        Box::pin(async { Ok(()) })
    }
}
