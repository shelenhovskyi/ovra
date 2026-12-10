//! Ovra between the person's sessions (Settings > General): "Open at login"
//! starts it when the person logs in, and "Keep running when closed" leaves
//! it in the menu bar when the main window closes, so scheduled tasks
//! (ADR 0017) run instead of being missed. Both are off until the person
//! turns them on.
//!
//! Open at login is the system's own list (a LaunchAgent on macOS, the Run
//! key on Windows, `~/.config/autostart` on Linux), written by the autostart
//! plugin; its start carries [`AT_LOGIN`]. Keep running is a file in the
//! data folder, read before the window shows.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::Manager;
use tauri_plugin_autostart::ManagerExt;

use crate::caller::main_only;

/// The argument a start at login carries: such a start stays in the menu
/// bar while Keep running is on.
pub(crate) const AT_LOGIN: &str = "--at-login";

/// The file that holds Keep running, in the data folder.
const FILE: &str = "keep-running";

/// Keep running, as the person set it.
#[derive(Debug)]
pub(crate) struct Background {
    file: PathBuf,
    stay: AtomicBool,
}

impl Background {
    /// Keep running as `data_dir` keeps it: on while its file is there.
    pub(crate) fn load(data_dir: &Path) -> Self {
        let file = data_dir.join(FILE);
        let stay = file.is_file();
        Self {
            file,
            stay: AtomicBool::new(stay),
        }
    }

    /// Whether the main window hides instead of closing.
    pub(crate) fn stays(&self) -> bool {
        self.stay.load(Ordering::SeqCst)
    }

    fn set_stay(&self, on: bool) -> Result<(), String> {
        let done = if on {
            std::fs::write(&self.file, b"")
        } else {
            match std::fs::remove_file(&self.file) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            }
        };
        done.map_err(|err| format!("Ovra could not save this choice: {err}"))?;
        self.stay.store(on, Ordering::SeqCst);
        Ok(())
    }
}

/// What the Settings rows show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub(crate) struct BackgroundState {
    /// Ovra starts when the person logs in.
    login: bool,
    /// Closing the main window leaves Ovra running in the menu bar.
    stay: bool,
}

/// A change the person made; a missing part stays as it is.
#[derive(Debug, Default, Clone, Copy, serde::Deserialize)]
pub(crate) struct BackgroundChange {
    #[serde(default)]
    login: Option<bool>,
    #[serde(default)]
    stay: Option<bool>,
}

/// The state after `change`. Turning Open at login on turns Keep running on
/// too: a start at login that quits with the window would miss the schedules
/// it starts for. Keep running stays on its own after that.
fn after(now: BackgroundState, change: BackgroundChange) -> BackgroundState {
    let login = change.login.unwrap_or(now.login);
    let stay = match change.stay {
        Some(stay) => stay,
        None => now.stay || (login && !now.login),
    };
    BackgroundState { login, stay }
}

/// Reads Open at login and Keep running, changing them first when the
/// person did. For the main window only.
#[tauri::command]
pub(crate) fn ovra_background(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    change: Option<BackgroundChange>,
) -> Result<BackgroundState, String> {
    main_only(&webview)?;
    let background = app.state::<Background>();
    let launch = app.autolaunch();
    let now = BackgroundState {
        login: launch.is_enabled().unwrap_or(false),
        stay: background.stays(),
    };
    let Some(change) = change else {
        return Ok(now);
    };
    let wanted = after(now, change);
    if wanted.login != now.login {
        let done = if wanted.login {
            launch.enable()
        } else {
            launch.disable()
        };
        done.map_err(|err| format!("Ovra could not change Open at login: {err}"))?;
    }
    if wanted.stay != now.stay {
        background.set_stay(wanted.stay)?;
        if let Some(outside) = app.try_state::<crate::outside::Outside>() {
            let _ = outside.redraw(&app);
        }
    }
    Ok(wanted)
}

/// Whether a start with `args` (the program's name left out) begins in the
/// menu bar, its window hidden.
pub(crate) fn starts_hidden(args: &[String], stay: bool) -> bool {
    stay && args.iter().any(|arg| arg == AT_LOGIN)
}

/// Whether closing the window labelled `label` hides it instead: the main
/// window while Keep running is on, where the person has a way back (the
/// Dock on macOS, the icon elsewhere).
pub(crate) fn hides_on_close(label: &str, stay: bool, way_back: bool) -> bool {
    label == "main" && stay && way_back
}

/// Whether the menu-bar icon shows: as the person set it, and off macOS
/// also while Keep running is on, as the only way back to a hidden window.
pub(crate) fn icon_shown(icon: bool, stay: bool, mac: bool) -> bool {
    icon || (stay && !mac)
}

/// Whether a hidden main window must show: off macOS (no Dock) with no
/// icon to bring it back by.
pub(crate) fn must_show(mac: bool, has_icon: bool, visible: bool) -> bool {
    !mac && !has_icon && !visible
}

/// The plugin that writes the system's login list, with [`AT_LOGIN`].
pub(crate) fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri_plugin_autostart::Builder::new().arg(AT_LOGIN).build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(login: bool, stay: bool) -> BackgroundState {
        BackgroundState { login, stay }
    }

    fn change(login: Option<bool>, stay: Option<bool>) -> BackgroundChange {
        BackgroundChange { login, stay }
    }

    #[test]
    fn open_at_login_turns_keep_running_on_and_each_goes_off_alone() {
        assert_eq!(
            after(state(false, false), change(Some(true), None)),
            state(true, true)
        );
        assert_eq!(
            after(state(true, true), change(None, Some(false))),
            state(true, false)
        );
        assert_eq!(
            after(state(true, false), change(Some(false), None)),
            state(false, false)
        );
        assert_eq!(
            after(state(true, true), change(Some(false), None)),
            state(false, true)
        );
        assert_eq!(
            after(state(false, false), change(None, Some(true))),
            state(false, true)
        );
        // Login already on: asking for it again leaves Keep running as it is.
        assert_eq!(
            after(state(true, false), change(Some(true), None)),
            state(true, false)
        );
    }

    #[test]
    fn keep_running_is_kept_in_the_data_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        let background = Background::load(dir.path());
        assert!(!background.stays());
        background.set_stay(true).expect("saved");
        assert!(Background::load(dir.path()).stays());
        background.set_stay(false).expect("saved");
        background.set_stay(false).expect("saved");
        assert!(!Background::load(dir.path()).stays());
    }

    #[test]
    fn only_a_start_at_login_with_keep_running_begins_hidden() {
        let at_login = vec![AT_LOGIN.to_owned()];
        assert!(starts_hidden(&at_login, true));
        assert!(!starts_hidden(&at_login, false));
        assert!(!starts_hidden(&["~/code".to_owned()], true));
    }

    #[test]
    fn off_macos_keep_running_keeps_a_way_back() {
        assert!(icon_shown(false, true, false), "the icon is the way back");
        assert!(!icon_shown(false, true, true), "the Dock is");
        assert!(!icon_shown(false, false, false));
        assert!(icon_shown(true, false, true));
        // The icon failed or is off: a hidden window shows, off macOS only.
        assert!(must_show(false, false, false));
        assert!(!must_show(false, true, false));
        assert!(!must_show(false, false, true));
        assert!(!must_show(true, false, false));
    }

    #[test]
    fn only_the_main_window_hides_and_only_with_a_way_back() {
        assert!(hides_on_close("main", true, true));
        assert!(!hides_on_close("main", false, true));
        assert!(!hides_on_close("main", true, false));
        assert!(!hides_on_close("ssh-box", true, true));
    }
}
