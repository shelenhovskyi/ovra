//! Export all and Import (`docs/specs/export-import.md`): an export is
//! one SQLite file, a `VACUUM INTO` copy of the database with a manifest
//! and the UI's preferences added. An import adds what the file holds and
//! the database lacks; it changes nothing that is here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ovra_core::protocol::projects::ProjectId;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{ImportedData, Result};
use rusqlite::{Connection, OptionalExtension, params};

use crate::backup::owner_only_dir;
use crate::{AGENT_SETTINGS, GROUPS, MIGRATIONS, Store, db_error, internal, migrate, owner_only};

/// Folders under the data directory: exports made, files to import.
const EXPORTS: &str = "exports";
const IMPORTS: &str = "imports";
const SUFFIX: &str = ".ovra";
/// The export format this build writes and reads.
const FORMAT: i64 = 1;

/// A project row of an export.
struct Row {
    id: String,
    name: String,
    root: String,
    added_ms: i64,
    last_opened_ms: Option<i64>,
    state: Option<String>,
}

impl Store {
    fn folder(&self, name: &str) -> Result<PathBuf> {
        let dir = self.backups.with_file_name(name);
        std::fs::create_dir_all(&dir)
            .map_err(|e| internal(format!("creating {}: {e}", dir.display())))?;
        owner_only_dir(&dir)?;
        Ok(dir)
    }

    /// Writes the export of `at` (one a day: a later one that day replaces it).
    pub(crate) fn export_at(
        &self,
        ui: &BTreeMap<String, String>,
        version: &str,
        at: u64,
    ) -> Result<String> {
        let name = format!("ovra-{}{SUFFIX}", date(at));
        let file = self.folder(EXPORTS)?.join(&name);
        remove(&file)?;
        owner_only(&file)?;
        let written = self.write_export(&file, ui, version, at);
        if written.is_err() {
            let _ = std::fs::remove_file(&file);
        }
        written.map(|()| name)
    }

    fn write_export(
        &self,
        file: &Path,
        ui: &BTreeMap<String, String>,
        version: &str,
        at: u64,
    ) -> Result<()> {
        let path = file
            .to_str()
            .ok_or_else(|| internal(format!("{} is not UTF-8", file.display())))?;
        self.db()
            .execute("VACUUM INTO ?1", [path])
            .map_err(db_error)?;
        let mut copy = Connection::open(file).map_err(db_error)?;
        let schema: i64 = copy
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(db_error)?;
        let tx = copy.transaction().map_err(db_error)?;
        tx.execute_batch(
            "CREATE TABLE export_manifest (key TEXT PRIMARY KEY, value ANY) STRICT;
             CREATE TABLE export_ui (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;",
        )
        .map_err(db_error)?;
        let manifest: [(&str, rusqlite::types::Value); 4] = [
            ("format", FORMAT.into()),
            ("ovra", version.to_owned().into()),
            ("made_ms", i64::try_from(at).unwrap_or(i64::MAX).into()),
            ("schema", schema.into()),
        ];
        for (key, value) in manifest {
            tx.execute(
                "INSERT INTO export_manifest VALUES (?1, ?2)",
                params![key, value],
            )
            .map_err(db_error)?;
        }
        for (key, value) in ui {
            tx.execute("INSERT INTO export_ui VALUES (?1, ?2)", params![key, value])
                .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)
    }

    /// Keeps `bytes` to import as received at `at`.
    pub(crate) fn receive_at(&self, bytes: &[u8], at: u64) -> Result<String> {
        let dir = self.folder(IMPORTS)?;
        let mut at = at;
        let mut name = format!("received-{at}{SUFFIX}");
        while dir.join(&name).exists() {
            at += 1;
            name = format!("received-{at}{SUFFIX}");
        }
        let file = dir.join(&name);
        owner_only(&file)?;
        std::fs::write(&file, bytes)
            .map_err(|e| internal(format!("writing {}: {e}", file.display())))?;
        Ok(name)
    }

    pub(crate) fn import_file(&self, name: &str) -> Result<ImportedData> {
        if !plain_name(name) {
            return Err(bad(format!("{name} is not a file to import")));
        }
        let file = self.backups.with_file_name(IMPORTS).join(name);
        if !file.is_file() {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                format!("{name} is not kept to import"),
            ));
        }
        let read = read_export(&file);
        // Kept or not, the file is done with: a retry picks it again.
        let _ = std::fs::remove_file(&file);
        let (rows, settings, ui) = read?;
        let mut added = Vec::new();
        {
            let mut db = self.db();
            let tx = db.transaction().map_err(db_error)?;
            for row in rows {
                let taken: bool = tx
                    .query_row(
                        "SELECT EXISTS (SELECT 1 FROM projects WHERE id = ?1 OR root = ?2)",
                        params![row.id, row.root],
                        |r| r.get(0),
                    )
                    .map_err(db_error)?;
                if taken {
                    continue;
                }
                // Untrusted, with no policy, allowlist or servers: they
                // widen what agents may do here.
                tx.execute(
                    "INSERT INTO projects (id, name, root, added_ms, last_opened_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![row.id, row.name, row.root, row.added_ms, row.last_opened_ms],
                )
                .map_err(db_error)?;
                if let Some(state) = &row.state {
                    tx.execute(
                        "INSERT INTO project_state (project_id, state) VALUES (?1, ?2)",
                        params![row.id, state],
                    )
                    .map_err(db_error)?;
                }
                added.push((ProjectId(row.id), row.root));
            }
            tx.commit().map_err(db_error)?;
        }
        let missing = added
            .iter()
            .filter(|(_, root)| !Path::new(root).is_dir())
            .map(|(id, _)| id.clone())
            .collect();
        Ok(ImportedData {
            added: added.into_iter().map(|(id, _)| id).collect(),
            missing,
            agents: settings
                .get(AGENT_SETTINGS)
                .and_then(|json| serde_json::from_str(json).ok()),
            groups: settings
                .get(GROUPS)
                .and_then(|json| serde_json::from_str(json).ok()),
            ui,
        })
    }
}

type Read = (Vec<Row>, BTreeMap<String, String>, BTreeMap<String, String>);

/// The projects, the agent settings and groups, and the UI's preferences
/// of the export `file`, brought to this build's schema first.
fn read_export(file: &Path) -> Result<Read> {
    let mut db = Connection::open(file).map_err(|_| not_an_export())?;
    // The file comes from elsewhere: its schema may not run code here.
    db.pragma_update(None, "trusted_schema", false)
        .map_err(db_error)?;
    db.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .map_err(db_error)?;
    let check: String = db
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|_| not_an_export())?;
    if check != "ok" {
        return Err(bad("the export file is damaged".to_owned()));
    }
    let manifest = |key: &str| -> Result<Option<i64>> {
        db.query_row(
            "SELECT value FROM export_manifest WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| not_an_export())
    };
    let (Some(format), Some(schema)) = (manifest("format")?, manifest("schema")?) else {
        return Err(not_an_export());
    };
    let newest = i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX);
    if format > FORMAT || schema > newest {
        return Err(bad(
            "the export comes from a newer Ovra: update this one first".to_owned(),
        ));
    }
    migrate(&mut db)?;
    let rows = db
        .prepare(
            "SELECT p.id, p.name, p.root, p.added_ms, p.last_opened_ms, s.state
             FROM projects p LEFT JOIN project_state s ON s.project_id = p.id
             ORDER BY p.rowid",
        )
        .and_then(|mut stmt| {
            stmt.query_map([], |row| {
                Ok(Row {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    root: row.get(2)?,
                    added_ms: row.get(3)?,
                    last_opened_ms: row.get(4)?,
                    state: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(db_error)?;
    let pairs = |sql: &str| -> Result<BTreeMap<String, String>> {
        db.prepare(sql)
            .and_then(|mut stmt| {
                stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(db_error)
    };
    let settings = pairs(&format!(
        "SELECT key, value FROM settings WHERE key IN ('{AGENT_SETTINGS}', '{GROUPS}')"
    ))?;
    let ui = pairs("SELECT key, value FROM export_ui")?;
    Ok((rows, settings, ui))
}

/// A file name this store made in its imports folder, or the app put there.
fn plain_name(name: &str) -> bool {
    name.ends_with(SUFFIX)
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn remove(file: &Path) -> Result<()> {
    match std::fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(internal(format!("removing {}: {e}", file.display()))),
    }
}

fn bad(message: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

fn not_an_export() -> ProtocolError {
    bad("the file is not an Ovra export".to_owned())
}

/// `YYYY-MM-DD` (UTC) of `ms` since the epoch.
fn date(ms: u64) -> String {
    // Howard Hinnant's days-to-civil.
    let z = i64::try_from(ms / 86_400_000).unwrap_or(0) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests;
