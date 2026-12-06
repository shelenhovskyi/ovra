//! The work dir's databases through the person's own clients: `psql`,
//! `mysql`, and `pg_dump`/`pg_restore`, `mysqldump` for snapshots
//! (`docs/specs/databases.md`). Ovra installs none of them. SQLite files
//! are read by Ovra's own SQLite library (`lite`).
//! Contract: `ovra_core::services::Databases`.
//!
//! The core checks every agent statement before it gets here; this crate
//! makes a reading run read-only by the connection itself, runs each
//! client without a shell and without the person's rc files, and gives a
//! password to the client by environment only.

mod clients;
mod csv;
mod find;
mod lite;
mod run;

use std::path::Path;

use ovra_core::protocol::db::{DbRows, DbSchema};
use ovra_core::services::{BoxFuture, Databases, FoundDb, Result};

/// The person's database clients.
#[derive(Debug, Default)]
pub struct PersonDatabases;

impl Databases for PersonDatabases {
    fn find<'a>(&'a self, dir: &'a Path) -> BoxFuture<'a, Result<Vec<FoundDb>>> {
        Box::pin(async move { Ok(find::find(dir).await) })
    }

    fn schema<'a>(
        &'a self,
        db: &'a FoundDb,
        table: Option<&'a str>,
    ) -> BoxFuture<'a, Result<DbSchema>> {
        Box::pin(clients::schema(db, table))
    }

    fn run<'a>(
        &'a self,
        db: &'a FoundDb,
        sql: &'a str,
        limit: usize,
        write: bool,
    ) -> BoxFuture<'a, Result<DbRows>> {
        Box::pin(clients::run(db, sql, limit, write))
    }

    fn snapshot<'a>(&'a self, db: &'a FoundDb, to: &'a Path) -> BoxFuture<'a, Result<u64>> {
        Box::pin(clients::snapshot(db, to))
    }

    fn restore<'a>(&'a self, db: &'a FoundDb, from: &'a Path) -> BoxFuture<'a, Result<()>> {
        Box::pin(clients::restore(db, from))
    }

    fn privileged<'a>(&'a self, db: &'a FoundDb) -> BoxFuture<'a, Result<bool>> {
        Box::pin(clients::privileged(db))
    }

    fn remove<'a>(&'a self, file: &'a Path) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            match tokio::fs::remove_file(file).await {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(run::internal(format!("could not delete a snapshot: {e}"))),
            }
        })
    }
}
