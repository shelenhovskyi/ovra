//! Databases agents may read.

use super::*;
use crate::protocol::db::{DbRows, DbSchema};
use std::fmt::Debug;
use std::path::Path;

/// A database found in a work dir, with how to reach it. The connection
/// string may hold a password: it stays in memory, goes to the client
/// program by environment only, and `Debug` leaves it out.
#[derive(Clone, PartialEq, Eq)]
pub struct FoundDb {
    pub info: crate::protocol::db::DbInfo,
    /// A `postgres://`, `mysql://` URL, or a SQLite file's absolute path.
    pub conn: String,
}

impl Debug for FoundDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FoundDb")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

/// The work dir's databases through the person's own `psql`, `mysql` and
/// `sqlite3` (implemented by `ovra-db`; `docs/specs/databases.md`). The
/// core checks every statement first; this runs it as given.
pub trait Databases: Send + Sync + Debug {
    /// The databases `.env` files, compose files and SQLite files of `dir`
    /// name. A folder with none answers an empty list.
    fn find<'a>(&'a self, dir: &'a Path) -> BoxFuture<'a, Result<Vec<FoundDb>>>;
    /// Its tables and columns; with `table`, that table's indexes and keys too.
    fn schema<'a>(
        &'a self,
        db: &'a FoundDb,
        table: Option<&'a str>,
    ) -> BoxFuture<'a, Result<DbSchema>>;
    /// Runs one statement, at most `limit` rows back. Without `write` the
    /// connection itself is read-only.
    fn run<'a>(
        &'a self,
        db: &'a FoundDb,
        sql: &'a str,
        limit: usize,
        write: bool,
    ) -> BoxFuture<'a, Result<DbRows>>;
    /// Saves the whole database to the file `to`; answers its size.
    fn snapshot<'a>(&'a self, db: &'a FoundDb, to: &'a Path) -> BoxFuture<'a, Result<u64>>;
    /// Puts the database back as the file `from` saved it.
    fn restore<'a>(&'a self, db: &'a FoundDb, from: &'a Path) -> BoxFuture<'a, Result<()>>;
    /// Deletes a snapshot file no longer kept.
    fn remove<'a>(&'a self, file: &'a Path) -> BoxFuture<'a, Result<()>>;
    /// Whether the connection's user may reach files or programs where the
    /// database runs: a Postgres superuser or member of the server-file
    /// roles, a MySQL user with FILE or SUPER. SQLite: never.
    fn privileged<'a>(&'a self, db: &'a FoundDb) -> BoxFuture<'a, Result<bool>>;
}

impl Databases for Unavailable {
    fn find<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<Vec<FoundDb>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn schema<'a>(&'a self, _: &'a FoundDb, _: Option<&'a str>) -> BoxFuture<'a, Result<DbSchema>> {
        self.later()
    }
    fn run<'a>(
        &'a self,
        _: &'a FoundDb,
        _: &'a str,
        _: usize,
        _: bool,
    ) -> BoxFuture<'a, Result<DbRows>> {
        self.later()
    }
    fn snapshot<'a>(&'a self, _: &'a FoundDb, _: &'a Path) -> BoxFuture<'a, Result<u64>> {
        self.later()
    }
    fn restore<'a>(&'a self, _: &'a FoundDb, _: &'a Path) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn remove<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn privileged<'a>(&'a self, _: &'a FoundDb) -> BoxFuture<'a, Result<bool>> {
        self.later()
    }
}
