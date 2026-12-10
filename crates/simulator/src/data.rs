//! An app's data on a simulator, copied before agents drive it and put
//! back on Restore (`docs/specs/ui-guards.md`): `simctl get_app_container`
//! names the folder, `cp -c` copies it as clones on APFS (a full copy
//! elsewhere), and a restore empties the folder and copies the saved one
//! in, with the app ended first. Copies live in
//! `<root>/<device>/<bundle>/<id>/data`, the newest [`KEPT`] per app.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ovra_services::Result;
use ovra_services::protocol::simulator::{DeviceId, SavedAppData, bundle_id};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use serde_json::Value;

/// `cp`; `-c` clones where the disk can and copies where it cannot.
const CP: &str = "/bin/cp";
/// A big container copied without clones takes a while.
pub(crate) const COPY_TIMEOUT: Duration = Duration::from_secs(300);
/// What a saved copy's folder holds the data in.
const DATA: &str = "data";
/// Copies kept per app and device.
pub(crate) const KEPT: usize = 3;
/// How an id ends: made before an agent's run, or before a restore.
const RUN: &str = "run";
const UNDO: &str = "undo";

fn failed(e: std::io::Error) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Internal,
        format!("the app's data could not be copied: {e}"),
    )
}

/// `id`'s time and whether it was made before a restore, for an id
/// [`new_folder`] made; `None` for any other name.
fn parse_id(id: &str) -> Option<(u64, bool)> {
    let (ms, why) = id.split_once('-')?;
    if ms.is_empty() || !ms.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ms: u64 = ms.parse().ok()?;
    match why {
        RUN => Some((ms, false)),
        UNDO => Some((ms, true)),
        _ => None,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The folder of `bundle`'s copies on `device`.
pub(crate) fn app_dir(root: &Path, device: &DeviceId, bundle: &str) -> PathBuf {
    root.join(device.as_str()).join(bundle)
}

/// A new, empty folder for a copy under `dir`, and its id.
pub(crate) async fn new_folder(dir: &Path, before_restore: bool) -> Result<(String, PathBuf)> {
    tokio::fs::create_dir_all(dir).await.map_err(failed)?;
    let why = if before_restore { UNDO } else { RUN };
    let mut ms = now_ms();
    loop {
        let id = format!("{ms}-{why}");
        let folder = dir.join(&id);
        match tokio::fs::create_dir(&folder).await {
            Ok(()) => return Ok((id, folder)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => ms += 1,
            Err(e) => return Err(failed(e)),
        }
    }
}

/// The copy `id` of an app, as it is listed.
pub(crate) fn listed(bundle: &str, id: &str) -> Option<SavedAppData> {
    let (taken_ms, before_restore) = parse_id(id)?;
    Some(SavedAppData {
        id: id.to_owned(),
        bundle: bundle.to_owned(),
        taken_ms,
        before_restore,
    })
}

/// The copies' times and ids in `dir`, newest first.
async fn ids(dir: &Path) -> Vec<(u64, String)> {
    let mut found = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return found;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if let Some((ms, _)) = parse_id(&id) {
            found.push((ms, id));
        }
    }
    found.sort_by(|a, b| b.cmp(a));
    found
}

/// Removes all but the newest [`KEPT`] copies in `dir`.
pub(crate) async fn prune(dir: &Path) {
    for (_, id) in ids(dir).await.into_iter().skip(KEPT) {
        let _ = tokio::fs::remove_dir_all(dir.join(id)).await;
    }
}

/// `device`'s copies under `root`, newest first.
pub(crate) async fn list(root: &Path, device: &DeviceId) -> Vec<SavedAppData> {
    let mut copies = Vec::new();
    let Ok(mut apps) = tokio::fs::read_dir(root.join(device.as_str())).await else {
        return copies;
    };
    while let Ok(Some(app)) = apps.next_entry().await {
        let Some(bundle) = app.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !bundle_id(&bundle) {
            continue;
        }
        for (_, id) in ids(&app.path()).await {
            copies.extend(listed(&bundle, &id));
        }
    }
    copies.sort_by(|a, b| b.taken_ms.cmp(&a.taken_ms).then(b.id.cmp(&a.id)));
    copies
}

/// The folder of the copy `id` of `bundle`, if it is there.
pub(crate) fn copy_folder(
    root: &Path,
    device: &DeviceId,
    bundle: &str,
    id: &str,
) -> Result<PathBuf> {
    let gone = || ProtocolError::new(ErrorCode::NotFound, "that copy of the app's data is gone");
    if !bundle_id(bundle) || parse_id(id).is_none() {
        return Err(gone());
    }
    let folder = app_dir(root, device, bundle).join(id);
    if saved_data(&folder).is_dir() {
        Ok(folder)
    } else {
        Err(gone())
    }
}

/// `bundle` is a checked bundle id, so it cannot read as an option.
pub(crate) fn container(device: &DeviceId, bundle: &str) -> Vec<String> {
    [
        "simctl",
        "get_app_container",
        device.as_str(),
        bundle,
        "data",
    ]
    .map(str::to_owned)
    .to_vec()
}

pub(crate) fn terminate(device: &DeviceId, bundle: &str) -> Vec<String> {
    ["simctl", "terminate", device.as_str(), bundle]
        .map(str::to_owned)
        .to_vec()
}

/// Copies the folder `from` to `to`, which does not exist yet.
pub(crate) fn copy(from: &Path, to: &Path) -> Vec<String> {
    vec![
        "-c".into(),
        "-R".into(),
        "-p".into(),
        from.to_string_lossy().into_owned(),
        to.to_string_lossy().into_owned(),
    ]
}

/// Copies what the folder `from` holds into the folder `to`.
pub(crate) fn copy_into(from: &Path, to: &Path) -> Vec<String> {
    let mut contents = from.as_os_str().to_owned();
    contents.push("/.");
    vec![
        "-c".into(),
        "-R".into(),
        "-p".into(),
        contents.to_string_lossy().into_owned(),
        to.to_string_lossy().into_owned(),
    ]
}

pub(crate) fn cp() -> &'static Path {
    Path::new(CP)
}

/// The app's data container from what `simctl get_app_container` printed:
/// only a folder of `device`'s own app data, reached with no link.
pub(crate) fn checked_container(printed: &[u8], device: &DeviceId) -> Result<PathBuf> {
    let refused = || {
        ProtocolError::new(
            ErrorCode::Internal,
            "the simulator named no data folder of this app",
        )
    };
    let text = std::str::from_utf8(printed).map_err(|_| refused())?.trim();
    let path = PathBuf::from(text);
    let marker = format!(
        "/Devices/{}/data/Containers/Data/Application/",
        device.as_str()
    );
    // One app's own folder, never the folder of all apps' data.
    let own = text
        .split_once(&marker)
        .map(|(_, rest)| rest.trim_end_matches('/'))
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('/') && rest != "." && rest != "..");
    if !path.is_absolute()
        || !own
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(refused());
    }
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_dir() => Ok(path),
        _ => Err(refused()),
    }
}

/// Where the data sits in a saved copy's folder.
pub(crate) fn saved_data(folder: &Path) -> PathBuf {
    folder.join(DATA)
}

/// Empties `container`, leaving the folder itself: links are removed, not
/// followed.
pub(crate) async fn empty(container: &Path) -> Result<()> {
    let failed = |e: std::io::Error| {
        ProtocolError::new(
            ErrorCode::Internal,
            format!("the app's data could not be cleared: {e}"),
        )
    };
    let mut entries = tokio::fs::read_dir(container).await.map_err(failed)?;
    while let Some(entry) = entries.next_entry().await.map_err(failed)? {
        let path = entry.path();
        let kind = entry.file_type().await.map_err(failed)?;
        if kind.is_dir() {
            tokio::fs::remove_dir_all(&path).await.map_err(failed)?;
        } else {
            tokio::fs::remove_file(&path).await.map_err(failed)?;
        }
    }
    Ok(())
}

/// The label of the element `axe describe-ui --point` found; empty when
/// it has none.
pub(crate) fn label(json: &[u8]) -> String {
    let Ok(value) = serde_json::from_slice::<Value>(json) else {
        return String::new();
    };
    let element = match &value {
        Value::Array(items) => items.first(),
        Value::Object(_) => Some(&value),
        _ => None,
    };
    element
        .and_then(|e| e["AXLabel"].as_str())
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device() -> DeviceId {
        DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000001").unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn command_lines_name_the_app_and_its_folders() {
        assert_eq!(
            container(&device(), "com.example.mail").join(" "),
            "simctl get_app_container A1B2C3D4-0000-4000-8000-000000000001 com.example.mail data"
        );
        assert_eq!(
            terminate(&device(), "com.example.mail").join(" "),
            "simctl terminate A1B2C3D4-0000-4000-8000-000000000001 com.example.mail"
        );
        assert_eq!(
            copy(Path::new("/c/app"), Path::new("/o/1/data")).join(" "),
            "-c -R -p /c/app /o/1/data"
        );
        assert_eq!(
            copy_into(Path::new("/o/1/data"), Path::new("/c/app")).join(" "),
            "-c -R -p /o/1/data/. /c/app"
        );
    }

    // simctl runs only on a Mac and prints `/` paths, which a Windows temp
    // folder is not.
    #[cfg(unix)]
    #[test]
    fn only_the_devices_own_app_data_folder_is_taken() {
        let root = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let ours = root
            .path()
            .join("Devices")
            .join(device().as_str())
            .join("data/Containers/Data/Application/0F1E");
        std::fs::create_dir_all(ours.join("Documents")).unwrap_or_else(|e| panic!("{e}"));
        let printed = format!("{}\n", ours.display());
        assert_eq!(
            checked_container(printed.as_bytes(), &device()).ok(),
            Some(ours.clone())
        );
        let other = root
            .path()
            .join("Devices/OTHER/data/Containers/Data/Application/0F1E");
        std::fs::create_dir_all(&other).unwrap_or_else(|e| panic!("{e}"));
        for printed in [
            other.display().to_string(),
            format!("{}/../../x", ours.display()),
            "relative/data/Containers/Data/Application/x".to_owned(),
            ours.join("missing").display().to_string(),
            ours.join("Documents").display().to_string(),
            ours.parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        ] {
            assert!(
                checked_container(printed.as_bytes(), &device()).is_err(),
                "{printed}"
            );
        }
    }

    #[tokio::test]
    async fn emptying_keeps_the_folder_and_follows_no_link() {
        let root = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let outside = root.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(outside.join("keep"), "x").unwrap_or_else(|e| panic!("{e}"));
        let container = root.path().join("app");
        std::fs::create_dir_all(container.join("Documents/a")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(container.join("Documents/a/mail"), "x").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(container.join("prefs"), "x").unwrap_or_else(|e| panic!("{e}"));
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, container.join("link"))
            .unwrap_or_else(|e| panic!("{e}"));
        empty(&container).await.unwrap_or_else(|e| panic!("{e}"));
        assert!(container.is_dir());
        assert_eq!(
            std::fs::read_dir(&container).map(Iterator::count).ok(),
            Some(0)
        );
        assert!(outside.join("keep").is_file());
    }

    #[tokio::test]
    async fn copies_are_listed_newest_first_and_pruned_per_app() {
        let root = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = app_dir(root.path(), &device(), "com.example.mail");
        let mut made = Vec::new();
        for undo in [false, true, true, true] {
            let (id, folder) = new_folder(&dir, undo)
                .await
                .unwrap_or_else(|e| panic!("{e}"));
            std::fs::create_dir(saved_data(&folder)).unwrap_or_else(|e| panic!("{e}"));
            made.push(id);
        }
        // Ids are unique even within one millisecond, and foreign names are left out.
        std::fs::create_dir(dir.join("notes")).unwrap_or_else(|e| panic!("{e}"));
        let listed = list(root.path(), &device()).await;
        let ids: Vec<&str> = listed.iter().map(|c| c.id.as_str()).collect();
        let mut newest: Vec<&str> = made.iter().map(String::as_str).collect();
        newest.reverse();
        assert_eq!(ids, newest);
        assert!(listed[0].before_restore && !listed[3].before_restore);
        assert!(copy_folder(root.path(), &device(), "com.example.mail", &made[0]).is_ok());
        for (bundle, id) in [
            ("com.example.mail", "../x"),
            ("com.example.mail", "notes"),
            ("../mail", made[0].as_str()),
        ] {
            assert!(
                copy_folder(root.path(), &device(), bundle, id).is_err(),
                "{bundle} {id}"
            );
        }
        prune(&dir).await;
        assert_eq!(list(root.path(), &device()).await.len(), KEPT);
        assert!(copy_folder(root.path(), &device(), "com.example.mail", &made[0]).is_err());
        assert!(dir.join("notes").is_dir());
    }

    #[test]
    fn the_label_at_a_point_is_axes_label() {
        assert_eq!(
            label(br#"[{"AXLabel":"Delete All","type":"Button"}]"#),
            "Delete All"
        );
        assert_eq!(label(br#"{"AXLabel":"Send"}"#), "Send");
        assert_eq!(label(br#"[{"type":"Other"}]"#), "");
        assert_eq!(label(b"not json"), "");
    }
}
