//! Tool servers' screens (MCP Apps, `docs/specs/mcp-apps.md`, ADR 0041):
//! one loopback listener per session and server, so no two servers, nor
//! two sessions of one, share an origin (a page could otherwise read
//! another's frame and its storage). Each screen is one page under a path
//! nobody can guess; only `GET` of that exact path, only with this
//! listener's own `Host`, nothing else served (no service worker script,
//! no file). The page's CSP comes from the core, with `frame-ancestors`
//! naming Ovra's own UI.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{AppPages, BoxFuture, Result, ScreenPage};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::AbortHandle;

use crate::pages::{HEAD_TIMEOUT, SEND_TIMEOUT, lock, parse, read_head};

/// Listeners at once, of all sessions.
const MAX_ORIGINS: usize = 16;
/// Pages an origin keeps: a session keeps as many screens.
const MAX_PAGES: usize = 50;
/// Bytes of pages an origin keeps; older pages go first. All origins
/// together keep at most 16 times this.
const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Connections at once, of all origins.
const MAX_CONNECTIONS: usize = 32;

type Pages = Arc<Mutex<VecDeque<(String, Arc<ScreenPage>)>>>;

#[derive(Debug)]
struct Origin {
    port: u16,
    pages: Pages,
    listening: AbortHandle,
}

/// The screens' page server: implements [`AppPages`].
#[derive(Debug)]
pub struct ScreenPages {
    /// `frame-ancestors`: the origins Ovra's UI runs at.
    ancestors: String,
    origins: Mutex<HashMap<String, Origin>>,
    room: Arc<tokio::sync::Semaphore>,
}

impl ScreenPages {
    /// `ancestors`: the origins of Ovra's own UI, the only pages that may
    /// frame a screen.
    pub fn new(ancestors: &[String]) -> Self {
        let ancestors = if ancestors.is_empty() {
            "'none'".to_owned()
        } else {
            ancestors.join(" ")
        };
        Self {
            ancestors,
            origins: Mutex::default(),
            room: Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS)),
        }
    }

    async fn served(&self, origin: &str, page: ScreenPage) -> Result<String> {
        if page.csp.chars().any(char::is_control) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "a screen's policy is one line",
            ));
        }
        let token = format!("{:032x}", rand::random::<u128>());
        let page = Arc::new(ScreenPage {
            csp: format!("{}; frame-ancestors {}", page.csp, self.ancestors),
            html: page.html,
        });
        if let Some(port) = self.add(origin, &token, &page) {
            return Ok(url(port, &token));
        }
        // A listener of its own, bound before the map is held again.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not start the screens' server: {e}"),
            )
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))?
            .port();
        let mut origins = lock(&self.origins);
        if let Some(found) = origins.get(origin) {
            // Another page of the same origin started it meanwhile.
            push(&found.pages, token.clone(), page);
            return Ok(url(found.port, &token));
        }
        if origins.len() >= MAX_ORIGINS {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "too many tool server screens are open; finish a task first",
            ));
        }
        let pages: Pages = Arc::default();
        push(&pages, token.clone(), page);
        let listening =
            tokio::spawn(listen(listener, port, pages.clone(), self.room.clone())).abort_handle();
        origins.insert(
            origin.to_owned(),
            Origin {
                port,
                pages,
                listening,
            },
        );
        Ok(url(port, &token))
    }

    /// Adds the page to `origin`'s listener if it runs; answers its port.
    fn add(&self, origin: &str, token: &str, page: &Arc<ScreenPage>) -> Option<u16> {
        let origins = lock(&self.origins);
        let found = origins.get(origin)?;
        push(&found.pages, token.to_owned(), page.clone());
        Some(found.port)
    }
}

impl AppPages for ScreenPages {
    fn serve<'a>(&'a self, origin: &'a str, page: ScreenPage) -> BoxFuture<'a, Result<String>> {
        Box::pin(self.served(origin, page))
    }

    fn close(&self, origin: &str) {
        if let Some(gone) = lock(&self.origins).remove(origin) {
            gone.listening.abort();
            lock(&gone.pages).clear();
        }
    }
}

impl Drop for ScreenPages {
    fn drop(&mut self) {
        for (_, gone) in lock(&self.origins).drain() {
            gone.listening.abort();
        }
    }
}

fn url(port: u16, token: &str) -> String {
    format!("http://localhost:{port}/{token}")
}

fn push(pages: &Pages, token: String, page: Arc<ScreenPage>) {
    let mut pages = lock(pages);
    pages.push_back((token, page));
    let bytes = |pages: &VecDeque<(String, Arc<ScreenPage>)>| -> usize {
        pages.iter().map(|(_, p)| p.html.len()).sum()
    };
    while pages.len() > MAX_PAGES || (pages.len() > 1 && bytes(&pages) > MAX_BYTES) {
        pages.pop_front();
    }
}

async fn listen(listener: TcpListener, port: u16, pages: Pages, room: Arc<tokio::sync::Semaphore>) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            // Out of file handles, say: no busy loop while it lasts.
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            continue;
        };
        let Ok(permit) = room.clone().try_acquire_owned() else {
            continue;
        };
        let pages = pages.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = connection(stream, port, &pages).await;
        });
    }
}

/// An answer: status and body, and the page's CSP for a page.
struct Answer {
    status: u16,
    body: Vec<u8>,
    csp: Option<String>,
}

impl Answer {
    fn plain(status: u16, text: &str) -> Self {
        Self {
            status,
            body: text.as_bytes().to_vec(),
            csp: None,
        }
    }
}

async fn connection(mut stream: TcpStream, port: u16, pages: &Pages) -> std::io::Result<()> {
    let head = match tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut stream)).await {
        Ok(Ok(Some(head))) => head,
        _ => return Ok(()),
    };
    let answer = answer(&head, port, pages);
    let send = async {
        stream.write_all(&head_of(&answer)).await?;
        stream.write_all(&answer.body).await?;
        stream.shutdown().await
    };
    tokio::time::timeout(SEND_TIMEOUT, send)
        .await
        .unwrap_or(Ok(()))
}

fn answer(head: &str, port: u16, pages: &Pages) -> Answer {
    let Some(request) = parse(head) else {
        return Answer::plain(400, "bad request");
    };
    let hosts = [format!("localhost:{port}"), format!("127.0.0.1:{port}")];
    if !request.host.as_ref().is_some_and(|h| hosts.contains(h)) {
        return Answer::plain(421, "wrong host");
    }
    if request.method != "GET" {
        return Answer::plain(405, "only GET");
    }
    let path = request.target.split(['?', '#']).next().unwrap_or_default();
    let token = path.strip_prefix('/').unwrap_or_default();
    let found = lock(pages)
        .iter()
        .find(|(t, _)| !token.is_empty() && t == token)
        .map(|(_, page)| page.clone());
    match found {
        Some(page) => Answer {
            status: 200,
            body: page.html.as_bytes().to_vec(),
            csp: Some(page.csp.clone()),
        },
        None => Answer::plain(404, "not found"),
    }
}

fn head_of(answer: &Answer) -> Vec<u8> {
    let (reason, kind) = match answer.status {
        200 => ("OK", "text/html; charset=utf-8"),
        400 => ("Bad Request", "text/plain; charset=utf-8"),
        404 => ("Not Found", "text/plain; charset=utf-8"),
        405 => ("Method Not Allowed", "text/plain; charset=utf-8"),
        421 => ("Misdirected Request", "text/plain; charset=utf-8"),
        _ => ("Error", "text/plain; charset=utf-8"),
    };
    let mut head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         X-DNS-Prefetch-Control: off\r\nConnection: close\r\n",
        answer.status,
        answer.body.len()
    );
    if answer.status == 405 {
        head.push_str("Allow: GET\r\n");
    }
    match &answer.csp {
        Some(csp) => {
            // A port used again never hands one server's storage to another.
            head.push_str("Clear-Site-Data: \"storage\"\r\n");
            head.push_str(&format!("Content-Security-Policy: {csp}\r\n"));
        }
        None => head.push_str("Content-Security-Policy: default-src 'none'\r\n"),
    }
    head.push_str("\r\n");
    head.into_bytes()
}

#[cfg(test)]
#[path = "screens/tests.rs"]
mod tests;
