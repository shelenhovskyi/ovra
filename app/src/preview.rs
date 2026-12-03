//! A dev server's page in a window of its own (docs/specs/servers-and-browser.md,
//! "Without a sandbox"): only servers on this computer's loopback, which run
//! without a sandbox (macOS). The window loads the page as an outside site:
//! no capability names `preview-*`, so it reaches none of Ovra's commands, it
//! stays on this computer's loopback, opens no other windows and keeps its
//! cookies and storage apart from Ovra's own window.

use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

/// The window's label prefix; one window per port.
const PREFIX: &str = "preview-";

/// The page's address when it is a dev server on this computer's loopback,
/// with the window's label; `None` for anything else.
fn target(url: &str) -> Option<(String, Url)> {
    let url = Url::parse(url).ok()?;
    if url.scheme() != "http" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    if !loopback(&url) {
        return None;
    }
    let port = url.port()?;
    Some((format!("{PREFIX}{port}"), url))
}

/// Where the window may go: pages on this computer's loopback only, so a
/// link out of the site goes nowhere instead of opening the web inside Ovra.
fn loopback(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// Opens `url` in its own window, or focuses the window already showing its
/// port and loads `url` there.
pub(crate) fn open(app: &AppHandle, url: &str) -> Result<(), String> {
    let (label, url) = target(url)
        .ok_or_else(|| "Ovra opens only dev servers on this computer in a window.".to_owned())?;
    if let Some(window) = app.get_webview_window(&label) {
        window.navigate(url).map_err(|e| e.to_string())?;
        return window.set_focus().map_err(|e| e.to_string());
    }
    let title = format!(
        "{}:{}",
        url.host_str().unwrap_or("localhost"),
        url.port().unwrap_or(80)
    );
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title(title)
        .inner_size(1100.0, 800.0)
        .min_inner_size(320.0, 240.0)
        .disable_drag_drop_handler()
        .on_navigation(loopback)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
    #[cfg(not(target_os = "macos"))]
    let builder = {
        let dir = app
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?
            .join("webview")
            .join("preview");
        builder.data_directory(dir)
    };
    #[cfg(target_os = "macos")]
    let builder = builder.data_store_identifier(*b"ovra-preview-v1\0");
    builder.build().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dev_servers_on_this_computers_loopback_get_a_window() {
        assert_eq!(
            target("http://localhost:5173/").map(|(label, url)| (label, url.to_string())),
            Some((
                "preview-5173".to_owned(),
                "http://localhost:5173/".to_owned()
            ))
        );
        assert_eq!(
            target("http://127.0.0.1:8080/app?x=1").map(|(label, _)| label),
            Some("preview-8080".to_owned())
        );
        for refused in [
            "http://localhost/",
            "https://localhost:5173/",
            "http://example.com:5173/",
            "http://user:pw@localhost:5173/",
            "http://localhost.example.com:5173/",
            "http://192.168.1.2:5173/",
            "file:///etc/passwd",
            "tauri://localhost/",
            "javascript:alert(1)",
            "not a url",
        ] {
            assert!(target(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn the_window_stays_on_this_computers_loopback() {
        let at = |text: &str| loopback(&Url::parse(text).unwrap_or_else(|e| panic!("{e}")));
        assert!(at("http://localhost:5173/next"));
        assert!(at("http://127.0.0.1:3000/"));
        assert!(at("http://[::1]:3000/"));
        assert!(!at("https://example.com/"));
        assert!(!at("tauri://localhost/"));
        assert!(!at("file:///etc/passwd"));
        assert!(!at("http://localhost.evil.com/"));
    }
}
