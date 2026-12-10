use std::collections::BTreeMap;

use ovra_core::protocol::ErrorCode;
use ovra_core::protocol::agents::AgentSettings;
use ovra_core::protocol::netproxy::Allowlist;
use ovra_core::protocol::projects::{Group, GroupId, Groups, ProjectStatePatch};
use ovra_core::services::ProjectStore;
use tempfile::TempDir;

use super::date;
use crate::Store;

fn open(dir: &TempDir, name: &str) -> Store {
    Store::open(&dir.path().join(name)).unwrap_or_else(|e| panic!("{e}"))
}

fn folder(dir: &TempDir, name: &str) -> std::path::PathBuf {
    let path = dir.path().join(name);
    std::fs::create_dir_all(&path).unwrap_or_else(|e| panic!("{e}"));
    path
}

/// Moves `name` from `from`'s exports into `to`'s imports, as the app does.
fn carry(dir: &TempDir, from: &str, to: &str, name: &str) {
    let imports = dir.path().join(to).join("imports");
    std::fs::create_dir_all(&imports).unwrap_or_else(|e| panic!("{e}"));
    std::fs::copy(
        dir.path().join(from).join("exports").join(name),
        imports.join(name),
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn an_import_adds_what_is_not_here_and_changes_nothing_that_is() {
    let dir = TempDir::new().unwrap_or_else(|e| panic!("{e}"));
    let old = open(&dir, "old");
    let shared = old
        .add(&folder(&dir, "shared"))
        .unwrap_or_else(|e| panic!("{e}"));
    let kept = old
        .add(&folder(&dir, "kept"))
        .unwrap_or_else(|e| panic!("{e}"));
    let gone = old
        .add(&folder(&dir, "gone"))
        .unwrap_or_else(|e| panic!("{e}"));
    std::fs::remove_dir(dir.path().join("gone")).unwrap_or_else(|e| panic!("{e}"));
    old.set_trusted(&kept.id, None)
        .unwrap_or_else(|e| panic!("{e}"));
    old.set_trusted(&kept.id, Some(Default::default()))
        .unwrap_or_else(|e| panic!("{e}"));
    let allow: Allowlist =
        serde_json::from_str(r#"{"hosts":[{"host":"example.com"}]}"#).unwrap_or_default();
    old.set_allowlist(&kept.id, &allow)
        .unwrap_or_else(|e| panic!("{e}"));
    let patch = ProjectStatePatch {
        open_files: Some(vec!["src/main.rs".into()]),
        ..ProjectStatePatch::default()
    };
    old.update_state(&kept.id, patch)
        .unwrap_or_else(|e| panic!("{e}"));
    let settings = AgentSettings {
        max_working: Some(3),
        ..AgentSettings::default()
    };
    old.set_agent_settings(settings.clone())
        .unwrap_or_else(|e| panic!("{e}"));
    let groups = Groups {
        next: 1,
        list: vec![Group {
            id: GroupId("g1".into()),
            name: "Work".into(),
            projects: vec![kept.id.clone()],
            read_only: Vec::new(),
        }],
    };
    old.set_groups(&groups).unwrap_or_else(|e| panic!("{e}"));
    let ui = BTreeMap::from([("ovra.look".to_owned(), r#"{"theme":"dark"}"#.to_owned())]);
    let name = old
        .export_at(&ui, "0.1.0", 1_796_910_166_405)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(name, "ovra-2026-12-10.ovra");

    let new = open(&dir, "new");
    let here = new
        .add(&folder(&dir, "shared"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(here.id, shared.id);
    carry(&dir, "old", "new", &name);
    let imported = new.import_file(&name).unwrap_or_else(|e| panic!("{e}"));

    assert_eq!(imported.added, [kept.id.clone(), gone.id.clone()]);
    assert_eq!(imported.missing, std::slice::from_ref(&gone.id));
    assert_eq!(imported.ui, ui);
    assert_eq!(imported.agents, Some(settings));
    assert_eq!(imported.groups, Some(groups));
    // What was here stays as it was.
    assert_eq!(new.get(&here.id), Ok(here));
    assert_eq!(new.list().map(|l| l.len()), Ok(3));
    // What widens agents' reach stays out; the view comes in.
    assert_eq!(new.get(&kept.id).map(|p| p.trusted), Ok(false));
    assert_eq!(new.allowlist(&kept.id), Ok(Allowlist::default()));
    assert_eq!(
        new.state(&kept.id).map(|s| s.open_files),
        Ok(vec!["src/main.rs".to_owned()])
    );
    // The kept file is done with.
    assert!(!dir.path().join("new/imports").join(&name).exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = dir.path().join("old/exports").join(&name);
        let mode = std::fs::metadata(file).map(|m| m.permissions().mode() & 0o777);
        assert_eq!(mode.ok(), Some(0o600));
    }
}

#[test]
fn an_export_from_a_newer_ovra_or_not_an_export_is_refused() {
    let dir = TempDir::new().unwrap_or_else(|e| panic!("{e}"));
    let old = open(&dir, "old");
    let name = old
        .export_at(&BTreeMap::new(), "9.0.0", 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let file = dir.path().join("old/exports").join(&name);
    rusqlite::Connection::open(&file)
        .and_then(|db| {
            db.execute(
                "UPDATE export_manifest SET value = 999 WHERE key = 'schema'",
                [],
            )
        })
        .unwrap_or_else(|e| panic!("{e}"));
    let new = open(&dir, "new");
    carry(&dir, "old", "new", &name);
    let refused = new.import_file(&name).map_err(|e| e.code);
    assert_eq!(refused.err(), Some(ErrorCode::BadRequest));

    let junk = new
        .receive_at(b"not sqlite", 5)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(junk, "received-5.ovra");
    assert_eq!(
        new.import_file(&junk).map_err(|e| e.code).err(),
        Some(ErrorCode::BadRequest)
    );
    for name in ["../old/exports/x.ovra", ".ovra", "x.sqlite3"] {
        assert_eq!(
            new.import_file(name).map_err(|e| e.code).err(),
            Some(ErrorCode::BadRequest),
            "{name}"
        );
    }
    assert_eq!(new.list().map(|l| l.len()), Ok(0));
}

#[test]
fn dates_are_utc_days() {
    assert_eq!(date(0), "1970-01-01");
    assert_eq!(date(951_782_400_000), "2000-02-29");
    assert_eq!(date(1_796_910_166_405), "2026-12-10");
}
