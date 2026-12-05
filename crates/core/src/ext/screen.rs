//! Level 4's rules that need no screen to check (`docs/specs/extensions.md`,
//! "Level 4: screens for a file type"): what the served path answers and
//! with which headers, which links a screen may hand to the person, how
//! often its changes go through, and the theme it is given. The app's
//! custom protocol and bridge commands ask these; nothing here runs.

use std::time::{Duration, Instant};

use super::manifest::hidden;
use crate::path::RelPath;

/// The custom protocol's scheme and host: `ovra-ext://localhost/<id>/`.
pub const SCHEME: &str = "ovra-ext";
const HOST: &str = "localhost";

/// A bridge message past this many bytes is dropped.
pub const MAX_MESSAGE: usize = 16 * 1024 * 1024;
/// `ext_changed` messages that go through at once in one second; past
/// them only the latest text is kept for the end of that second.
pub const CHANGES_PER_SECOND: u32 = 20;
/// The longest link `ext_open` takes, in characters.
pub const MAX_LINK: usize = 2_000;

/// The screen's own path, the only source its page may load from.
pub fn base(ext: &str) -> String {
    format!("{SCHEME}://{HOST}/{ext}/")
}

/// Whether `url` stays on extension `ext`'s served path: the screen's
/// navigation is cancelled otherwise (`blob:`, `data:`, `about:` and
/// every other scheme too).
pub fn stays_on(url: &str, ext: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    plain(&url) && url.path().starts_with(&format!("/{ext}/"))
}

/// `ovra-ext://localhost/...` with nothing else: no user, password or port.
fn plain(url: &url::Url) -> bool {
    url.scheme() == SCHEME
        && url.host_str() == Some(HOST)
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
}

/// What the served path answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    pub status: u16,
    /// Every answer carries the policy headers, also errors.
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Served {
    /// An answer without a body for a screen of `ext` (`None`: no screen).
    pub fn refused(status: u16, ext: Option<&str>) -> Self {
        Self {
            status,
            headers: headers(ext, None),
            body: Vec::new(),
        }
    }

    pub fn file(ext: &str, mime: &'static str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            headers: headers(Some(ext), Some(mime)),
            body,
        }
    }
}

/// The policy headers. Without a screen the CSP allows nothing at all.
fn headers(ext: Option<&str>, mime: Option<&'static str>) -> Vec<(&'static str, String)> {
    let csp = match ext {
        Some(ext) => {
            let at = base(ext);
            format!(
                "default-src 'none'; script-src {at}; style-src {at} 'unsafe-inline'; \
                 img-src {at} data: blob:; font-src {at}; connect-src 'none'; \
                 form-action 'none'; frame-src 'none'; frame-ancestors 'none'"
            )
        }
        None => "default-src 'none'; frame-ancestors 'none'".to_owned(),
    };
    let mut headers = vec![
        ("Content-Security-Policy", csp),
        ("Referrer-Policy", "no-referrer".to_owned()),
        ("X-DNS-Prefetch-Control", "off".to_owned()),
        ("X-Content-Type-Options", "nosniff".to_owned()),
        (
            "Permissions-Policy",
            "camera=(), microphone=(), geolocation=(), clipboard-read=(), \
             display-capture=(), usb=(), serial=(), hid=(), midi=()"
                .to_owned(),
        ),
        ("Cache-Control", "no-store".to_owned()),
    ];
    headers.push((
        "Content-Type",
        mime.unwrap_or("text/plain; charset=utf-8").to_owned(),
    ));
    headers
}

/// The file of extension `ext`'s folder that a `GET` of `uri` names, or
/// the status to answer: only `ovra-ext://localhost/<ext>/<file>`, a file
/// name a manifest could use, no `%` escapes, no folder or index.
pub fn route(uri: &str, ext: &str) -> Result<(RelPath, &'static str), u16> {
    // Checked before parsing, which would resolve `%2e%2e` and `..`.
    let raw = uri.split(['?', '#']).next().unwrap_or_default();
    if raw.contains(['%', '\\']) || raw.split('/').any(|s| s == "." || s == "..") {
        return Err(404);
    }
    let url = url::Url::parse(uri).map_err(|_| 400u16)?;
    if !plain(&url) {
        return Err(403);
    }
    let rest = url.path().strip_prefix(&format!("/{ext}/")).ok_or(403u16)?;
    if !super::folder_path_ok(rest) {
        return Err(404);
    }
    let path = RelPath::parse(rest).map_err(|_| 404u16)?;
    let mime = mime(rest).ok_or(404u16)?;
    Ok((path, mime))
}

/// The fixed table: a file of any other kind is not served.
fn mime(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => return None,
    })
}

/// A link a screen asked to open, as the person sees it before pressing it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Link {
    pub url: String,
    /// In punycode, so a look-alike name shows as what it is.
    pub host: String,
}

/// `ext_open`'s link: `https:` only, no user or password, no control,
/// bidi or other hidden characters, at most [`MAX_LINK`] characters.
pub fn link(text: &str) -> Result<Link, &'static str> {
    if text.chars().count() > MAX_LINK {
        return Err("the link is too long");
    }
    if text.chars().any(|c| c == ' ' || hidden(c)) {
        return Err("the link has hidden characters");
    }
    let url = url::Url::parse(text).map_err(|_| "not a link")?;
    if url.scheme() != "https" {
        return Err("only https links open");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("the link names a user");
    }
    let host = url.host_str().ok_or("the link has no host")?.to_owned();
    Ok(Link {
        url: url.into(),
        host,
    })
}

/// What [`Changes::offer`] says to do with a screen's text.
#[derive(Debug, PartialEq, Eq)]
pub enum Offer {
    /// Pass it on now.
    Now(String),
    /// Kept as the latest; call [`Changes::flush`] at `at`.
    Hold { at: Instant },
    /// Kept as the latest; a flush is already due.
    Held,
}

/// The rate rule for `ext_changed`: [`CHANGES_PER_SECOND`] go through in
/// a second; past them the latest text waits for the second's end, so an
/// edit is never lost and never piles up.
#[derive(Debug, Default)]
pub struct Changes {
    since: Option<Instant>,
    sent: u32,
    latest: Option<String>,
}

impl Changes {
    pub fn offer(&mut self, now: Instant, text: String) -> Offer {
        let window = Duration::from_secs(1);
        let since = match self.since {
            Some(since) if now.duration_since(since) < window => since,
            _ if self.latest.is_some() => {
                // A flush is due: this text replaces the one waiting.
                self.latest = Some(text);
                return Offer::Held;
            }
            _ => {
                self.since = Some(now);
                self.sent = 0;
                now
            }
        };
        if self.sent < CHANGES_PER_SECOND && self.latest.is_none() {
            self.sent += 1;
            return Offer::Now(text);
        }
        let first = self.latest.replace(text).is_none();
        if first {
            Offer::Hold { at: since + window }
        } else {
            Offer::Held
        }
    }

    /// The text that waited, if any; it counts as the first of a new second.
    pub fn flush(&mut self, now: Instant) -> Option<String> {
        let text = self.latest.take()?;
        self.since = Some(now);
        self.sent = 1;
        Some(text)
    }
}

/// Ovra's colour and type tokens for a screen, as the main window sent
/// them: CSS custom property names to values, a few short plain ones.
pub fn theme_ok(theme: &std::collections::BTreeMap<String, String>) -> bool {
    theme.len() <= 64
        && theme.iter().all(|(key, value)| {
            key.strip_prefix("--").is_some_and(|name| {
                !name.is_empty()
                    && name.len() <= 40
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            }) && value.len() <= 200
                && !value.chars().any(hidden)
        })
}

#[cfg(test)]
#[path = "screen/tests.rs"]
mod tests;
