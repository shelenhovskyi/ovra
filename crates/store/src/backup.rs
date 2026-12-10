//! Quiet daily copies of the database (`Backups`): `VACUUM INTO` a file in
//! `<data dir>/backups`, consistent while the store is in use, the newest
//! [`KEEP`] kept. Only the user may read them, as the store itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ovra_core::services::{Backups, ImportedData, Result};

use crate::{Store, db_error, internal, now_ms, owner_only};

/// How many copies are kept.
const KEEP: usize = 7;
const PREFIX: &str = "projects-";
const SUFFIX: &str = ".sqlite3";

/// The copies in `dir`, oldest first, with when each was made.
fn copies(dir: &Path) -> Result<Vec<(u64, PathBuf)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(internal(format!("reading {}: {e}", dir.display()))),
    };
    let mut found: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let at = name
                .to_str()?
                .strip_prefix(PREFIX)?
                .strip_suffix(SUFFIX)?
                .parse()
                .ok()?;
            Some((at, entry.path()))
        })
        .collect();
    found.sort();
    Ok(found)
}

impl Store {
    /// Copies the database as made at `at`; when it was made (a later
    /// millisecond if a copy of that one exists).
    pub(crate) fn back_up_at(&self, mut at: u64) -> Result<u64> {
        let dir = &self.backups;
        std::fs::create_dir_all(dir)
            .map_err(|e| internal(format!("creating {}: {e}", dir.display())))?;
        owner_only_dir(dir)?;
        let mut file = dir.join(format!("{PREFIX}{at}{SUFFIX}"));
        while file.exists() {
            at += 1;
            file = dir.join(format!("{PREFIX}{at}{SUFFIX}"));
        }
        // Made empty and private first: VACUUM INTO writes into an empty file.
        owner_only(&file)?;
        let path = file
            .to_str()
            .ok_or_else(|| internal(format!("{} is not UTF-8", file.display())))?;
        if let Err(e) = self.db().execute("VACUUM INTO ?1", [path]) {
            let _ = std::fs::remove_file(&file);
            return Err(db_error(e));
        }
        let all = copies(dir)?;
        for (_, old) in &all[..all.len().saturating_sub(KEEP)] {
            std::fs::remove_file(old)
                .map_err(|e| internal(format!("removing {}: {e}", old.display())))?;
        }
        Ok(at)
    }
}

impl Backups for Store {
    fn last_backup_ms(&self) -> Result<Option<u64>> {
        Ok(copies(&self.backups)?.last().map(|(at, _)| *at))
    }

    fn back_up(&self) -> Result<u64> {
        self.back_up_at(now_ms())
    }

    fn export(&self, _: &BTreeMap<String, String>, _: &str) -> Result<String> {
        Err(internal("exports come next".to_owned()))
    }

    fn receive(&self, _: &[u8]) -> Result<String> {
        Err(internal("imports come next".to_owned()))
    }

    fn import(&self, _: &str) -> Result<ImportedData> {
        Err(internal("imports come next".to_owned()))
    }
}

#[cfg(unix)]
fn owner_only_dir(dir: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
        .map_err(|e| internal(format!("protecting {}: {e}", dir.display())))
}

#[cfg(not(unix))]
fn owner_only_dir(_: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use ovra_core::services::{Backups, ProjectStore};

    use crate::Store;

    #[test]
    fn copies_are_whole_databases_and_the_newest_seven_stay() {
        let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let store = Store::open(data.path()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(store.last_backup_ms().ok(), Some(None));
        let project = data.path().join("app");
        std::fs::create_dir(&project).unwrap_or_else(|e| panic!("{e}"));
        store.add(&project).unwrap_or_else(|e| panic!("{e}"));
        for day in 1..=9 {
            assert_eq!(store.back_up_at(day * 1000).ok(), Some(day * 1000));
        }
        // The same moment again gets the next millisecond.
        assert_eq!(store.back_up_at(9000).ok(), Some(9001));
        assert_eq!(store.last_backup_ms().ok(), Some(Some(9001)));
        let dir = data.path().join("backups");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{e}"))
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names.len(), 7);
        assert_eq!(names[0], "projects-4000.sqlite3");
        let copy = rusqlite::Connection::open(dir.join("projects-9001.sqlite3"))
            .unwrap_or_else(|e| panic!("{e}"));
        let projects: i64 = copy
            .query_row("SELECT count(*) FROM projects", [], |row| row.get(0))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(projects, 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &std::path::Path| {
                std::fs::metadata(p)
                    .map(|m| m.permissions().mode() & 0o777)
                    .unwrap_or_else(|e| panic!("{e}"))
            };
            assert_eq!(mode(&dir), 0o700);
            assert_eq!(mode(&dir.join("projects-9001.sqlite3")), 0o600);
        }
    }
}
