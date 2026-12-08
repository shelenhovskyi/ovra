//! Which webview calls a command. Capabilities (`capabilities/`) name
//! webviews, not windows, so a child webview added to a window gets none of
//! that window's commands; each command checks the calling webview's label
//! again here, should a capability ever grant it more widely. Tauri's
//! invoke key is not relied on.

use ovra_core::ssh::HostId;

/// A webview allowed to call any app command, by its label.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Caller {
    /// Ovra's own window: label `main` (`capabilities/main.json`).
    Main,
    /// A remote machine's window: label `ssh-<id>` (`capabilities/remote.json`).
    Remote(HostId),
}

/// The caller a webview label names; `None` for every other webview
/// (previews, extension screens, anything added later).
pub(crate) fn caller(label: &str) -> Option<Caller> {
    if label == "main" {
        return Some(Caller::Main);
    }
    ovra_ssh::window::machine(label).map(Caller::Remote)
}

/// Refuses a command meant for the main window from any other webview.
pub(crate) fn main_only(webview: &tauri::Webview) -> Result<(), String> {
    match caller(webview.label()) {
        Some(Caller::Main) => Ok(()),
        _ => Err("only the main window may do this".to_owned()),
    }
}

/// The machine of the calling remote window; refuses any other webview.
pub(crate) fn remote_only(webview: &tauri::Webview) -> Result<HostId, String> {
    match caller(webview.label()) {
        Some(Caller::Remote(id)) => Ok(id),
        _ => Err("not a remote window".to_owned()),
    }
}

/// The screen number of an extension screen's webview, `ext-screen-<n>`
/// (`capabilities/ext-screen.json`); `None` for every other label.
pub(crate) fn screen(label: &str) -> Option<u64> {
    let digits = label.strip_prefix("ext-screen-")?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// The calling extension screen's number; refuses any other webview.
pub(crate) fn screen_only(webview: &tauri::Webview) -> Result<u64, String> {
    screen(webview.label()).ok_or_else(|| "not an extension's screen".to_owned())
}

/// Refuses any webview but the main window's and remote windows'.
pub(crate) fn main_or_remote(webview: &tauri::Webview) -> Result<Caller, String> {
    caller(webview.label()).ok_or_else(|| "this window may not do this".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_main_and_remote_webviews_are_callers() {
        assert_eq!(caller("main"), Some(Caller::Main));
        let id = HostId::parse("devbox").unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(caller("ssh-devbox"), Some(Caller::Remote(id)));
        for refused in [
            "",
            "Main",
            "main ",
            "main-2",
            "mainx",
            "ssh-",
            "ssh",
            "preview-5173",
            "ext-screen-1",
            "ext-screen-main",
            "ssh-../x",
            "ssh-DevBox",
            "ssh-d\u{e9}v",
            "main2",
            "ssh-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert_eq!(caller(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn only_numbered_screen_labels_are_screens() {
        assert_eq!(screen("ext-screen-1"), Some(1));
        assert_eq!(screen("ext-screen-42"), Some(42));
        for refused in [
            "main",
            "ssh-devbox",
            "ext-screen-",
            "ext-screen-0",
            "ext-screen-01",
            "ext-screen-1a",
            "ext-screen--1",
            "ext-screen-+1",
            "ext-screen-1 ",
            "ext-screen-main",
            "ext-screen-99999999999999999999",
            "ext-probe",
            "Ext-screen-1",
        ] {
            assert_eq!(screen(refused), None, "{refused:?}");
        }
    }

    fn capability(name: &str) -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("capabilities")
            .join(name);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{e}"));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}"))
    }

    /// A `windows` entry grants every webview of the window, child webviews
    /// too; capabilities name webviews only (their lists are checked in
    /// `ovra-ssh`, `window.rs`).
    #[test]
    fn capabilities_name_webviews_never_windows() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
        let files = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{e}"));
        let mut checked = 0;
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let json = capability(&name);
            assert!(json.get("windows").is_none(), "{name} names windows");
            let webviews = json.get("webviews").and_then(|w| w.as_array());
            assert!(
                webviews.is_some_and(|w| !w.is_empty()),
                "{name} names no webviews"
            );
            checked += 1;
        }
        assert!(checked >= 2, "no capabilities read from {}", dir.display());
    }

    fn permissions(name: &str) -> Vec<String> {
        capability(name)["permissions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| p.as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// The menu-bar panel reaches its channel and its picks, nothing else, and
    /// no other webview reaches them.
    #[test]
    fn the_panel_reaches_only_its_two_commands_and_only_it_does() {
        let own = ["allow-ovra-tray-ready", "allow-ovra-tray-pick"];
        assert_eq!(
            capability("tray.json")["webviews"],
            serde_json::json!(["tray"])
        );
        assert_eq!(permissions("tray.json"), own);
        for other in ["main.json", "remote.json", "ext-screen.json"] {
            let granted = permissions(other);
            assert!(
                own.iter().all(|o| !granted.iter().any(|g| g == o)),
                "{other}: {granted:?}"
            );
            let webviews = capability(other)["webviews"].to_string();
            assert!(!webviews.contains("tray"), "{other}: {webviews}");
        }
        // Not a caller: the core and every other command refuse it.
        assert_eq!(caller("tray"), None);
    }

    /// A screen reaches the three bridge commands and nothing else, and no
    /// other webview reaches them.
    #[test]
    fn screens_reach_only_the_bridge_and_only_screens_reach_it() {
        let bridge = ["allow-ext-ready", "allow-ext-changed", "allow-ext-open"];
        let json = capability("ext-screen.json");
        assert_eq!(json["webviews"], serde_json::json!(["ext-screen-*"]));
        assert_eq!(json.get("remote"), None);
        assert_eq!(permissions("ext-screen.json"), bridge);
        for other in ["main.json", "remote.json"] {
            let granted = permissions(other);
            assert!(
                bridge.iter().all(|b| !granted.iter().any(|g| g == b)),
                "{other}: {granted:?}"
            );
            let webviews = capability(other)["webviews"].to_string();
            assert!(!webviews.contains("ext-"), "{other}: {webviews}");
        }
    }
}
