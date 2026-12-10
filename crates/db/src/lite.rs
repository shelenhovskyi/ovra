//! SQLite through Ovra's own SQLite library, not the `sqlite3` program.
//! The program adds functions that reach the computer's files (`fsdir`,
//! `zipfile`, `sha3_query` running SQL from a string ...) which `-safe`
//! does not all close; this library has none of them. The connection is
//! defensive (no `writable_schema`), never trusts SQL stored in the file to
//! call functions with side effects, refuses `ATTACH`, and opens the file
//! only as `find` saw it, following no link.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ovra_services::protocol::db::DbRows;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{FoundDb, Result};
use rusqlite::config::DbConfig;
use rusqlite::hooks::{AuthAction, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, MAIN_DB, OpenFlags};

use crate::run::{DUMP_LIMIT, LIMIT, MAX_OUTPUT, internal};

/// The file as `find` resolved it: refused when it, or a folder on its
/// way, is a link by now.
fn path(db: &FoundDb) -> Result<PathBuf> {
    let path = PathBuf::from(&db.conn);
    if path.canonicalize().ok().as_deref() != Some(path.as_path()) {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the database file moved or became a link: list the databases again",
        ));
    }
    Ok(path)
}

fn failed(e: &rusqlite::Error) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, e.to_string())
}

fn open(db: &FoundDb, write: bool, limit: std::time::Duration) -> Result<Connection> {
    let mut flags = OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    flags |= if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let mut conn = Connection::open_with_flags(path(db)?, flags).map_err(|e| failed(&e))?;
    let setup = || -> rusqlite::Result<()> {
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        if !write {
            conn.pragma_update(None, "query_only", true)?;
        }
        // The file is the agent's: parsed as SQLite advises for untrusted
        // files, and no value larger than the output a run may give.
        conn.pragma_update(None, "cell_size_check", true)?;
        conn.pragma_update(None, "mmap_size", 0)?;
        conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, 4 * 1024 * 1024)?;
        conn.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
        conn.set_limit(Limit::SQLITE_LIMIT_EXPR_DEPTH, 200)?;
        Ok(())
    };
    setup().map_err(|e| failed(&e))?;
    conn.authorizer(Some(|ctx: rusqlite::hooks::AuthContext<'_>| {
        match ctx.action {
            AuthAction::Attach { .. } | AuthAction::Detach { .. } => Authorization::Deny,
            _ => Authorization::Allow,
        }
    }))
    .map_err(|e| failed(&e))?;
    let start = Instant::now();
    conn.progress_handler(10_000, Some(move || start.elapsed() > limit))
        .map_err(|e| failed(&e))?;
    Ok(conn)
}

fn text(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Null => None,
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
        ValueRef::Text(t) => Some(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => {
            let mut hex = String::with_capacity(3 + b.len() * 2);
            hex.push_str("X'");
            for byte in b {
                let _ = write!(hex, "{byte:02X}");
            }
            hex.push('\'');
            Some(hex)
        }
    }
}

fn run_now(db: &FoundDb, sql: &str, limit: usize, write: bool) -> Result<DbRows> {
    let conn = open(db, write, LIMIT)?;
    let mut statement = conn.prepare(sql).map_err(|e| failed(&e))?;
    let columns: Vec<String> = statement.column_names().map(str::to_owned).collect();
    if columns.is_empty() {
        let changed = statement.execute([]).map_err(|e| failed(&e))?;
        return Ok(DbRows {
            columns,
            rows: Vec::new(),
            truncated: false,
            changed: write.then_some(changed as u64),
        });
    }
    let mut found = statement.query([]).map_err(|e| failed(&e))?;
    let mut rows = Vec::new();
    let mut truncated = false;
    let mut bytes = 0;
    while let Some(row) = found.next().map_err(|e| failed(&e))? {
        if rows.len() == limit || bytes > MAX_OUTPUT {
            truncated = true;
            break;
        }
        let values: Vec<Option<String>> = (0..columns.len())
            .map(|i| row.get_ref(i).ok().and_then(text))
            .collect();
        bytes += values.iter().flatten().map(|v| v.len() as u64).sum::<u64>();
        rows.push(values);
    }
    Ok(DbRows {
        columns,
        rows,
        truncated,
        changed: None,
    })
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| internal(format!("the database run stopped: {e}")))?
}

pub(crate) async fn run(db: &FoundDb, sql: &str, limit: usize, write: bool) -> Result<DbRows> {
    let (db, sql) = (db.clone(), sql.to_owned());
    blocking(move || run_now(&db, &sql, limit, write)).await
}

pub(crate) async fn snapshot(db: &FoundDb, to: &Path) -> Result<u64> {
    let (db, to) = (db.clone(), to.to_owned());
    blocking(move || {
        let conn = open(&db, false, DUMP_LIMIT)?;
        conn.backup(MAIN_DB, &to, None::<fn(rusqlite::backup::Progress)>)
            .map_err(|e| failed(&e))?;
        std::fs::metadata(&to)
            .map(|m| m.len())
            .map_err(|e| internal(format!("the snapshot was not written: {e}")))
    })
    .await
}

pub(crate) async fn restore(db: &FoundDb, from: &Path) -> Result<()> {
    let (db, from) = (db.clone(), from.to_owned());
    blocking(move || {
        let mut conn = open(&db, true, DUMP_LIMIT)?;
        conn.restore(MAIN_DB, &from, None::<fn(rusqlite::backup::Progress)>)
            .map_err(|e| failed(&e))
    })
    .await
}
