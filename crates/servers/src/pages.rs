//! A task's own web pages in Preview without a dev server
//! (`docs/specs/servers-and-browser.md`, "Static pages"): a loopback HTTP
//! listener per folder asked for (an origin of its own), read only, under a
//! path nobody can guess (`/<token>/`).
//!
//! What it serves: regular files under that folder, never a name that
//! starts with a dot (`.git`, `.env`, `.ovra-copies`) and never through a
//! symbolic link (each part of the path is opened beside the last one
//! with `O_NOFOLLOW`, so a link swapped in meanwhile is refused too). Only
//! `GET` and `HEAD`, only with this server's own `Host` (a web page cannot
//! reach it through a name of its own), with a Content-Security-Policy
//! that lets the page run no script and reach only this server unless
//! `open_web`. With `open_web`, HTML gets one script of Ovra's
//! (`pages/live.js`): reload when the folder changes, and the person's
//! element pick.

use std::collections::HashMap;
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::Result;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// The largest file served; Preview is for pages, not downloads.
const MAX_FILE: u64 = 32 * 1024 * 1024;
/// The largest request head read.
const MAX_HEAD: usize = 16 * 1024;
/// How long a connection may take to send its request.
pub(crate) const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// How long an answer may take to be read.
pub(crate) const SEND_TIMEOUT: Duration = Duration::from_secs(30);
/// At most this many connections at once.
const MAX_CONNECTIONS: usize = 64;
/// The folder a page's reload check looks at counts at most this many entries.
const MAX_WATCHED: usize = 3000;

const LIVE_JS: &str = include_str!("pages/live.js");
/// Ovra's own paths under a folder's token: a name with a dot is never a file served.
const OWN: &str = ".ovra/";

/// Under a sandbox: no scripts at all and nothing but this server. A
/// script could navigate its frame, or open a WebRTC or DNS side channel,
/// which no CSP covers: a way past the agent's netproxy.
const CSP_SELF: &str = "default-src 'self' data: blob:; script-src 'none'; \
    style-src 'self' 'unsafe-inline'; connect-src 'none'; \
    form-action 'none'; base-uri 'self'; object-src 'none'";
/// Where the agent reaches the web itself: the page's own scripts too.
const CSP_WEB: &str = "default-src 'self' https: data: blob:; \
    script-src 'self' 'unsafe-inline' 'unsafe-eval' https: blob:; \
    style-src 'self' 'unsafe-inline' https:; connect-src 'self' https:; \
    form-action 'none'; base-uri 'self'; object-src 'none'";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Site {
    /// Canonical.
    root: PathBuf,
    open_web: bool,
}

type Sites = Arc<Mutex<HashMap<String, Site>>>;

/// The pages server: one listener per folder, each started at the
/// folder's first use, so no two folders share an origin (a page could
/// otherwise read another folder's frame, its token and its storage).
#[derive(Debug)]
pub struct StaticPages {
    /// Each folder served, its address and the token map its listener reads.
    served: tokio::sync::Mutex<Vec<(Site, String, Sites)>>,
    /// Connections of all folders at once.
    room: Arc<tokio::sync::Semaphore>,
}

impl Default for StaticPages {
    fn default() -> Self {
        Self {
            served: tokio::sync::Mutex::default(),
            room: Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS)),
        }
    }
}

impl StaticPages {
    /// Where `root`'s pages are served: `http://localhost:<port>/<token>/`,
    /// a port of its own. The same folder asked for again keeps its address.
    pub async fn serve(&self, root: PathBuf, open_web: bool) -> Result<String> {
        let root = std::fs::canonicalize(&root)
            .ok()
            .filter(|r| r.is_dir())
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("no folder at {}", root.display()),
                )
            })?;
        let site = Site { root, open_web };
        let mut served = self.served.lock().await;
        // A folder only ever tightens: asked for without the web, its
        // address with scripts stops answering, wherever it is still open
        // (a frame that reloads, the person's browser).
        if !open_web {
            served.retain(|(s, _, sites)| {
                let looser = s.root == site.root && s.open_web;
                if looser {
                    lock(sites).clear();
                }
                !looser
            });
        }
        if let Some((_, url, _)) = served.iter().find(|(s, _, _)| *s == site) {
            return Ok(url.clone());
        }
        let token = format!("{:032x}", rand::random::<u128>());
        let sites = Arc::new(Mutex::new(HashMap::from([(token.clone(), site.clone())])));
        let port = start(sites.clone(), self.room.clone()).await?;
        let url = format!("http://localhost:{port}/{token}/");
        served.push((site, url.clone(), sites));
        Ok(url)
    }
}

/// Listens for one folder's pages; answers its port.
async fn start(sites: Sites, room: Arc<tokio::sync::Semaphore>) -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| {
        ProtocolError::new(
            ErrorCode::Unavailable,
            format!("could not start the pages server: {e}"),
        )
    })?;
    let port = listener
        .local_addr()
        .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))?
        .port();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                // Out of file handles, say: no busy loop while it lasts.
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let Ok(permit) = room.clone().try_acquire_owned() else {
                continue;
            };
            let sites = sites.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let _ = connection(stream, port, &sites).await;
            });
        }
    });
    Ok(port)
}

/// An answer: status, content type and body, or a redirect.
#[derive(Debug, PartialEq, Eq)]
struct Answer {
    status: u16,
    kind: &'static str,
    body: Vec<u8>,
    location: Option<String>,
    csp: Option<&'static str>,
}

impl Answer {
    fn plain(status: u16, text: &str) -> Self {
        Self {
            status,
            kind: "text/plain; charset=utf-8",
            body: text.as_bytes().to_vec(),
            location: None,
            csp: None,
        }
    }
}

async fn connection(mut stream: TcpStream, port: u16, sites: &Sites) -> std::io::Result<()> {
    let head = match tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut stream)).await {
        Ok(Ok(Some(head))) => head,
        _ => return Ok(()),
    };
    let (method, answer) = match parse(&head) {
        Some(request) => {
            let method = request.method.clone();
            let found = route(request, port, sites);
            let answer = match found {
                Route::Answer(answer) => answer,
                Route::Blocking(job) => tokio::task::spawn_blocking(job)
                    .await
                    .unwrap_or_else(|_| Answer::plain(500, "failed")),
            };
            (method, answer)
        }
        None => (String::new(), Answer::plain(400, "bad request")),
    };
    let send = async {
        stream.write_all(&head_of(&answer)).await?;
        if method != "HEAD" {
            stream.write_all(&answer.body).await?;
        }
        stream.shutdown().await
    };
    // A reader that stops reading lets go of its connection and the file.
    tokio::time::timeout(SEND_TIMEOUT, send)
        .await
        .unwrap_or(Ok(()))
}

pub(crate) async fn read_head(stream: &mut TcpStream) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            buf.truncate(end);
            return Ok(String::from_utf8(buf).ok());
        }
        if buf.len() > MAX_HEAD {
            return Ok(None);
        }
    }
}

#[derive(Debug)]
pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) target: String,
    pub(crate) host: Option<String>,
    /// `Sec-Fetch-Dest`: what the browser loads it as.
    dest: Option<String>,
}

pub(crate) fn parse(head: &str) -> Option<Request> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let target = first.next()?.to_owned();
    if !first.next()?.starts_with("HTTP/1.") {
        return None;
    }
    let mut host = None;
    let mut dest = None;
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.eq_ignore_ascii_case("sec-fetch-dest") {
            dest = Some(value.trim().to_ascii_lowercase());
        }
        if name.eq_ignore_ascii_case("host") {
            if host.is_some() {
                return None;
            }
            host = Some(value.trim().to_ascii_lowercase());
        }
    }
    Some(Request {
        method,
        target,
        host,
        dest,
    })
}

enum Route {
    Answer(Answer),
    Blocking(Box<dyn FnOnce() -> Answer + Send>),
}

fn route(request: Request, port: u16, sites: &Sites) -> Route {
    let hosts = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    if !request.host.as_ref().is_some_and(|h| hosts.contains(h)) {
        return Route::Answer(Answer::plain(421, "wrong host"));
    }
    if request.method != "GET" && request.method != "HEAD" {
        return Route::Answer(Answer::plain(405, "only GET and HEAD"));
    }
    let path = request.target.split(['?', '#']).next().unwrap_or_default();
    let Some((token, rest)) = path
        .strip_prefix('/')
        .and_then(|p| p.split_once('/').or(Some((p, ""))))
    else {
        return Route::Answer(Answer::plain(404, "not found"));
    };
    let Some(site) = lock(sites).get(token).cloned() else {
        return Route::Answer(Answer::plain(404, "not found"));
    };
    if path == format!("/{token}") {
        return Route::Answer(redirect(format!("/{token}/")));
    }
    if rest == format!("{OWN}live.js") {
        return Route::Answer(Answer {
            status: 200,
            kind: "text/javascript; charset=utf-8",
            body: LIVE_JS.as_bytes().to_vec(),
            location: None,
            csp: None,
        });
    }
    if let Some(dir) = rest.strip_prefix(&format!("{OWN}v/")) {
        let Some(parts) = parts(dir) else {
            return Route::Answer(Answer::plain(404, "not found"));
        };
        return Route::Blocking(Box::new(move || version(&site.root, &parts)));
    }
    let Some(mut parts) = parts(rest) else {
        return Route::Answer(Answer::plain(404, "not found"));
    };
    let dir_asked = rest.is_empty() || rest.ends_with('/');
    if dir_asked {
        parts.push("index.html".to_owned());
    }
    let script = format!("/{token}/{OWN}live.js");
    // Said again from the decoded parts: nothing of the request is echoed.
    let asked = format!("/{token}/{}", encode(&parts));
    let image = request.dest.as_deref() == Some("image");
    Route::Blocking(Box::new(move || {
        file(&site, &parts, &script, &asked, image)
    }))
}

/// Parts percent-encoded but for `[A-Za-z0-9-._~]`, joined with `/`.
fn encode(parts: &[String]) -> String {
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out.push('/');
        }
        for byte in part.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                out.push(char::from(byte));
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

fn redirect(location: String) -> Answer {
    Answer {
        location: Some(location),
        ..Answer::plain(301, "moved")
    }
}

/// The decoded parts of a path under a folder, or `None` for one that
/// is not served: a part that is empty (but the last), starts with a dot,
/// or holds `\`, NUL or bytes that are not UTF-8.
fn parts(rest: &str) -> Option<Vec<String>> {
    let decoded = String::from_utf8(decode(rest)?).ok()?;
    let mut parts: Vec<String> = decoded.split('/').map(str::to_owned).collect();
    if parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    let ok = |p: &String| !p.is_empty() && !p.starts_with('.') && !p.contains(['\\', '\0']);
    parts.iter().all(ok).then_some(parts)
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(out)
}

enum Opened {
    File(File),
    Dir,
}

fn file(site: &Site, parts: &[String], script: &str, asked: &str, image: bool) -> Answer {
    let not_found = || Answer::plain(404, "not found");
    let name = parts.last().map(String::as_str).unwrap_or_default();
    // Without scripts an SVG shows only as a picture: as a document of its
    // own it could hold link hints in other namespaces.
    if !site.open_web && kind(name) == "image/svg+xml" && !image {
        return not_found();
    }
    let mut file = match open(&site.root, parts) {
        Some(Opened::File(file)) => file,
        // A folder asked for without its slash: its page is under it.
        Some(Opened::Dir) => return redirect(format!("{asked}/")),
        None => return not_found(),
    };
    let mut body = Vec::new();
    // Read up to the cap, past it only by a byte: a file that grows meanwhile stays out too.
    if (&mut file)
        .take(MAX_FILE + 1)
        .read_to_end(&mut body)
        .is_err()
    {
        return not_found();
    }
    if body.len() as u64 > MAX_FILE {
        return Answer::plain(413, "too large for Preview");
    }
    let kind = kind(name);
    if kind.starts_with("text/html") {
        if site.open_web {
            body.extend_from_slice(format!("\n<script src=\"{script}\"></script>\n").as_bytes());
        } else if body.starts_with(&[0xFE, 0xFF]) || body.starts_with(&[0xFF, 0xFE]) {
            // A UTF-16 mark wins over the header's charset, and the tags
            // in it are not where `without_hints` looks.
            return Answer::plain(415, "only UTF-8 pages show here");
        } else {
            body = without_hints(&body);
        }
    }
    Answer {
        status: 200,
        kind,
        body,
        location: None,
        csp: Some(if site.open_web { CSP_WEB } else { CSP_SELF }),
    }
}

/// Opens `parts` under `root`, each part beside the last without following
/// a link; `None` for anything else than a regular file or a folder.
#[cfg(unix)]
fn open(root: &Path, parts: &[String]) -> Option<Opened> {
    use rustix::fs::{CWD, FileType, Mode, OFlags, fstat, openat};
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NOCTTY;
    let mut fd = openat(CWD, root, flags | OFlags::DIRECTORY, Mode::empty()).ok()?;
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let more = if last {
            OFlags::empty()
        } else {
            OFlags::DIRECTORY
        };
        // NONBLOCK: a FIFO planted in the folder must not hang the open.
        fd = openat(
            &fd,
            part.as_str(),
            flags | more | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .ok()?;
    }
    match FileType::from_raw_mode(fstat(&fd).ok()?.st_mode) {
        FileType::RegularFile => Some(Opened::File(File::from(fd))),
        FileType::Directory => Some(Opened::Dir),
        _ => None,
    }
}

/// Without `openat`: the path must stay in `root` once its links are
/// followed.
#[cfg(not(unix))]
fn open(root: &Path, parts: &[String]) -> Option<Opened> {
    let path =
        std::fs::canonicalize(parts.iter().fold(root.to_path_buf(), |p, s| p.join(s))).ok()?;
    if !path.starts_with(root) {
        return None;
    }
    let meta = std::fs::metadata(&path).ok()?;
    if meta.is_dir() {
        return Some(Opened::Dir);
    }
    meta.is_file()
        .then(|| File::open(&path).ok().map(Opened::File))
        .flatten()
}

/// A fingerprint of a folder's files (names, sizes, times), for the
/// page's reload check: links are not followed, dot names and
/// `node_modules` are skipped, and at most [`MAX_WATCHED`] entries count.
fn version(root: &Path, parts: &[String]) -> Answer {
    let start = parts.iter().fold(root.to_path_buf(), |p, s| p.join(s));
    let Ok(start) = std::fs::canonicalize(start) else {
        return Answer::plain(404, "not found");
    };
    if !start.starts_with(root) || !start.is_dir() {
        return Answer::plain(404, "not found");
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut stack = vec![start];
    let mut count = 0;
    while let Some(dir) = stack.pop() {
        if count > MAX_WATCHED {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().take(MAX_WATCHED).collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') || name == "node_modules" {
                continue;
            }
            count += 1;
            if count > MAX_WATCHED {
                break;
            }
            let Ok(meta) = entry.metadata() else { continue };
            entry.path().hash(&mut hasher);
            meta.len().hash(&mut hasher);
            meta.modified().ok().hash(&mut hasher);
            if meta.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    Answer {
        csp: Some(CSP_SELF),
        ..Answer::plain(200, &format!("{:016x}", hasher.finish()))
    }
}

/// `html` with nothing that makes the browser reach elsewhere by itself,
/// which no CSP covers: every `<link>` but a plain stylesheet or icon
/// (`dns-prefetch`, `preconnect` and the like) and every `<meta>` (a
/// refresh) is renamed to an element that does nothing (`<xoff`), so
/// where such a tag ends never matters. A link stays only when its whole
/// tag reads, quotes and all, as `rel` `stylesheet` or `icon` with plain
/// `href`, `type`, `media`, `sizes` or `title`, and no character reference.
fn without_hints(html: &[u8]) -> Vec<u8> {
    let lower = html.to_ascii_lowercase();
    let mut out = html.to_vec();
    for tag in [b"<link".as_slice(), b"<meta".as_slice()] {
        let mut at = 0;
        while let Some(found) = find(&lower[at..], tag) {
            let start = at + found;
            if tag == b"<meta" || !plain_link(&lower[start..]) {
                out[start + 1..start + 5].copy_from_slice(b"xoff");
            }
            at = start + tag.len();
        }
    }
    out
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Whether the lower-cased text from a `<link` on is one plain stylesheet
/// or icon link, read as the HTML tokenizer reads attributes.
fn plain_link(text: &[u8]) -> bool {
    let mut i = b"<link".len();
    // The tag name ends here, or it is another element.
    if !text.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        return false;
    }
    let mut rel = None;
    loop {
        while text
            .get(i)
            .is_some_and(|c| c.is_ascii_whitespace() || *c == b'/')
        {
            i += 1;
        }
        match text.get(i) {
            None => return false,
            Some(b'>') => break,
            Some(_) => {}
        }
        let name_start = i;
        while text
            .get(i)
            .is_some_and(|c| !c.is_ascii_whitespace() && !b"/>=".contains(c))
        {
            i += 1;
        }
        let name = &text[name_start..i];
        while text.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let mut value: &[u8] = b"";
        if text.get(i) == Some(&b'=') {
            i += 1;
            while text.get(i).is_some_and(u8::is_ascii_whitespace) {
                i += 1;
            }
            match text.get(i) {
                Some(&q) if q == b'"' || q == b'\'' => {
                    let end = match find(&text[i + 1..], &[q]) {
                        Some(e) => i + 1 + e,
                        None => return false,
                    };
                    value = &text[i + 1..end];
                    i = end + 1;
                }
                Some(_) => {
                    let start = i;
                    while text
                        .get(i)
                        .is_some_and(|c| !c.is_ascii_whitespace() && *c != b'>')
                    {
                        i += 1;
                    }
                    value = &text[start..i];
                }
                None => return false,
            }
        }
        if value.contains(&b'&') || value.contains(&b'<') {
            return false;
        }
        match name {
            b"rel" if rel.is_none() => rel = Some(value),
            b"href" | b"type" | b"media" | b"sizes" | b"title" => {}
            _ => return false,
        }
    }
    matches!(rel, Some(b"stylesheet" | b"icon"))
}

fn head_of(answer: &Answer) -> Vec<u8> {
    let reason = match answer.status {
        200 => "OK",
        301 => "Moved Permanently",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         X-DNS-Prefetch-Control: off\r\n\
         Connection: close\r\n",
        answer.status,
        answer.kind,
        answer.body.len()
    );
    if answer.status == 405 {
        head.push_str("Allow: GET, HEAD\r\n");
    }
    if let Some(location) = &answer.location {
        head.push_str(&format!("Location: {location}\r\n"));
    }
    if let Some(csp) = answer.csp {
        head.push_str(&format!("Content-Security-Policy: {csp}\r\n"));
    }
    head.push_str("\r\n");
    head.into_bytes()
}

fn kind(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(all(test, unix))]
#[path = "pages/tests.rs"]
mod tests;
