//! `servers.page`: a page of a work dir in Preview without a dev server
//! (`docs/specs/servers-and-browser.md`, "Static pages"). The files are
//! served read only by [`DevServers::pages`](crate::services::DevServers::pages),
//! one address per work dir.

use crate::Core;
use crate::path::RelPath;
use crate::protocol::agents::SandboxNetwork;
use crate::protocol::agents::SessionId;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{Result, SandboxStatus};

/// Where the page at `raw` (relative to the work dir, `.html` or `.htm`)
/// of `work_dir` (a worker's copy, else the project) shows, and whether
/// its scripts run there.
pub(crate) async fn page(
    core: &Core,
    project: &ProjectId,
    work_dir: Option<&SessionId>,
    raw: &str,
) -> Result<(String, bool)> {
    let path = page_path(raw)?;
    if core.on_remote_machine() {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "pages of another machine cannot be shown here yet",
        ));
    }
    let place = super::place(core, project, work_dir)?;
    let servers = core.dev_servers();
    // A page runs scripts and reaches the web only where the project's
    // agents reach it themselves: no sandbox is there for them and none of
    // them ran in one that limits its network. Under a sandbox a script
    // could navigate or signal its way past the netproxy.
    let sandbox = core
        .sandbox()
        .is_some_and(|s| matches!(s.status(), SandboxStatus::Available { .. }));
    let limited = core.sessions().list(project).iter().any(|s| {
        s.sandbox
            .as_ref()
            .is_some_and(|b| b.network != SandboxNetwork::Open)
    });
    let open_web = !sandbox && !limited;
    let base = servers.dev.pages(place.dir, open_web).await?;
    Ok((format!("{base}{}", encode(&path)), open_web))
}

/// `raw` as a path inside the work dir, if it names a page that can show:
/// no part starting with a dot (those are never served).
pub(crate) fn page_path(raw: &str) -> Result<String> {
    let path = RelPath::parse(raw)?;
    let text = path.as_str();
    let lower = text.to_ascii_lowercase();
    if path.is_root() || !(lower.ends_with(".html") || lower.ends_with(".htm")) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("{raw:?} is not an .html page"),
        ));
    }
    if text.split('/').any(|part| part.starts_with('.')) {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{raw:?} is in a hidden folder, which Preview does not show"),
        ));
    }
    Ok(text.to_owned())
}

/// Each part of `path` percent-encoded, the slashes kept.
fn encode(path: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{encode, page_path};

    #[test]
    fn only_pages_outside_hidden_folders_show() {
        assert_eq!(
            page_path("site/index.html").ok().as_deref(),
            Some("site/index.html")
        );
        assert_eq!(page_path("./Deck.HTM").ok().as_deref(), Some("Deck.HTM"));
        for bad in [
            "site/app.js",
            "",
            "../x.html",
            "/etc/x.html",
            ".git/x.html",
            "a/.hidden.html",
            "site",
        ] {
            assert!(page_path(bad).is_err(), "{bad}");
        }
        assert_eq!(encode("site/\u{e9} 1#.html"), "site/%C3%A9%201%23.html");
    }
}
