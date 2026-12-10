//! The system's Save and Open dialogs for Export all and Import
//! (`docs/specs/export-import.md`). The core writes an export to
//! `<data dir>/exports` and reads one from `<data dir>/imports`; these
//! commands only move a file between there and the place the person picks
//! in the dialog. The page names an export by its file name alone and gets
//! back only the name an import is kept under, so no text a page sends
//! names any other file.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use crate::caller::main_only;

const SUFFIX: &str = ".ovra";

/// An import the person picked: the name it is kept under, and the file's
/// own name to ask about.
#[derive(Debug, Serialize)]
pub(crate) struct PickedImport {
    name: String,
    file: String,
}

/// Shows the Save dialog for the export `name` and copies it to the place
/// chosen; that place, or `None` when the person cancels.
#[tauri::command]
pub(crate) async fn ovra_save_export(
    webview: tauri::Webview,
    name: String,
) -> Result<Option<String>, String> {
    main_only(&webview)?;
    if !name.starts_with("ovra-") || !plain_name(&name) {
        return Err("That is not an export.".to_owned());
    }
    let from = folder(&webview, "exports")?.join(&name);
    if !from.is_file() {
        return Err("That export is gone; export again.".to_owned());
    }
    let dialog = webview
        .dialog()
        .file()
        .set_parent(&webview.window())
        .set_title("Export all")
        .set_file_name(&name)
        .add_filter("Ovra export", &["ovra"]);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = dialog.blocking_save_file() else {
            return Ok(None);
        };
        let to = picked
            .into_path()
            .map_err(|_| "That place is not on this computer.".to_owned())?;
        hand_out(&from, &to).map_err(|e| format!("Saving the export failed: {e}"))?;
        Ok(Some(to.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|err| format!("The save dialog failed: {err}"))?
}

/// Shows the Open dialog for an export and copies the chosen file into
/// `<data dir>/imports`; or `None` when the person cancels.
#[tauri::command]
pub(crate) async fn ovra_pick_import(
    webview: tauri::Webview,
) -> Result<Option<PickedImport>, String> {
    main_only(&webview)?;
    let imports = folder(&webview, "imports")?;
    let dialog = webview
        .dialog()
        .file()
        .set_parent(&webview.window())
        .set_title("Import")
        .add_filter("Ovra export", &["ovra"]);
    tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = dialog.blocking_pick_file() else {
            return Ok(None);
        };
        let from = picked
            .into_path()
            .map_err(|_| "That file is not on this computer.".to_owned())?;
        let name = kept_name(&imports, now_ms());
        keep(&from, &imports.join(&name)).map_err(|e| format!("Reading the file failed: {e}"))?;
        let file = from
            .file_name()
            .map_or_else(|| name.clone(), |f| f.to_string_lossy().into_owned());
        Ok(Some(PickedImport { name, file }))
    })
    .await
    .map_err(|err| format!("The open dialog failed: {err}"))?
}

fn folder(webview: &tauri::Webview, name: &str) -> Result<PathBuf, String> {
    webview
        .app_handle()
        .path()
        .app_data_dir()
        .map(|dir| dir.join(name))
        .map_err(|e| format!("Ovra's data folder is unknown: {e}"))
}

/// A name the core gives exports, or one this module gives imports.
fn plain_name(name: &str) -> bool {
    name.ends_with(SUFFIX)
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// A name in `dir` no file has, for a file picked at `at`.
fn kept_name(dir: &Path, mut at: u64) -> String {
    loop {
        let name = format!("picked-{at}{SUFFIX}");
        if !dir.join(&name).exists() {
            return name;
        }
        at += 1;
    }
}

/// Copies the export `from` to `to`, the place picked; nothing when that
/// is the export itself (copying a file onto itself would empty it).
fn hand_out(from: &Path, to: &Path) -> std::io::Result<()> {
    if same_file(from, to) {
        return Ok(());
    }
    std::fs::copy(from, to).map(drop)
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Copies the regular file `from` to the new file `to`, which only the
/// user may read, in
/// a folder only the user may open.
fn keep(from: &Path, to: &Path) -> std::io::Result<()> {
    if !std::fs::metadata(from)?.is_file() {
        return Err(std::io::Error::other("that is not a file"));
    }
    let dir = to.parent().unwrap_or(to);
    std::fs::create_dir_all(dir)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        options.mode(0o600);
    }
    let mut out = options.open(to)?;
    let copied = std::fs::File::open(from).and_then(|mut file| std::io::copy(&mut file, &mut out));
    if copied.is_err() {
        drop(out);
        let _ = std::fs::remove_file(to);
    }
    copied.map(drop)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_export_names_pass() {
        assert!(plain_name("ovra-2026-12-10.ovra"));
        for name in ["../x.ovra", "a/b.ovra", ".ovra", "x.sqlite3", "x y.ovra"] {
            assert!(!plain_name(name), "{name}");
        }
    }

    #[test]
    fn a_picked_file_is_kept_private_under_a_new_name() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let from = dir.path().join("mine.ovra");
        std::fs::write(&from, b"export").unwrap_or_else(|e| panic!("{e}"));
        let imports = dir.path().join("imports");
        std::fs::create_dir(&imports).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(imports.join("picked-7.ovra"), b"older").unwrap_or_else(|e| panic!("{e}"));
        let name = kept_name(&imports, 7);
        assert_eq!(name, "picked-8.ovra");
        keep(&from, &imports.join(&name)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            std::fs::read(imports.join(&name)).ok(),
            Some(b"export".to_vec())
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| {
                std::fs::metadata(p)
                    .map(|m| m.permissions().mode() & 0o777)
                    .ok()
            };
            assert_eq!(mode(&imports.join(&name)), Some(0o600));
            assert_eq!(mode(&imports), Some(0o700));
        }
    }

    #[test]
    fn only_regular_files_are_kept() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let to = dir.path().join("imports").join("picked-1.ovra");
        assert!(keep(dir.path(), &to).is_err());
        assert!(!to.exists());
    }

    #[test]
    fn saving_an_export_onto_itself_keeps_it() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let from = dir.path().join("ovra-2026-12-10.ovra");
        std::fs::write(&from, b"export").unwrap_or_else(|e| panic!("{e}"));
        hand_out(&from, &dir.path().join(".").join("ovra-2026-12-10.ovra"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(std::fs::read(&from).ok(), Some(b"export".to_vec()));
        let to = dir.path().join("copy.ovra");
        hand_out(&from, &to).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(std::fs::read(&to).ok(), Some(b"export".to_vec()));
    }
}
