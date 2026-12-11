//! The agent browser: the user's own Chromium per agent session, started
//! through the `Sandbox` and driven over `--remote-debugging-pipe`
//! (`docs/specs/servers-and-browser.md`, ADR 0009).
//! Contract: `ovra_services::Browser`.
//!
//! The CDP client is Ovra's own ([`cdp`]): a few hundred lines over the
//! pipe with tokio and serde_json, where `chromiumoxide` speaks CDP only
//! over a WebSocket, which would need a debugging port.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ovra_services::protocol::agents::SessionId;
use ovra_services::protocol::browser::{BrowserRefusal, InputEvent, PageId, PageInfo, Pick};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{
    AuditFinding, BoxFuture, Browser, BrowserSink, Conditions, ConsoleEntry, ElementRef, Inspected,
    Located, NetworkEntry, PageAction, PageMetrics, Profile, Profiling, RequestDetail, Result,
    Route, Sandbox, SandboxProfile, SandboxStatus, StorageOp,
};

mod cdp;
mod input;
mod launch;
mod logs;
mod origin;
mod page;
mod pick;
mod session;
mod snapshot;
mod sourcemap;

use launch::Launch;
use page::Page;
use session::{Session, Sessions, lock};

/// At most this many pages per session (the spec's limit).
const PAGES_PER_SESSION: usize = 4;

/// The viewport when `open` names none.
const DEFAULT_SIZE: (u32, u32) = (1280, 800);

/// The real agent browser.
#[derive(Debug)]
pub struct ChromiumBrowser {
    launcher: Option<Box<dyn Launch>>,
    /// The sandbox and browser it was made with, judged again on every
    /// call: a sandbox whose probe failed can work later without a
    /// restart. `None`: `status` holds.
    live: Option<Live>,
    status: SandboxStatus,
    /// Why `status` is unavailable.
    refusal: Option<BrowserRefusal>,
    sessions: Sessions,
    /// One browser starts at a time, so a session never gets two.
    starting: tokio::sync::Mutex<()>,
    /// Numbers pages and picks.
    count: AtomicU64,
}

impl ChromiumBrowser {
    /// The user's Chromium at `chromium`, else the first of `chromium`,
    /// `chromium-browser`, `google-chrome` and `google-chrome-stable` on
    /// `PATH`, else on a Mac Google Chrome or Chromium in `Applications`,
    /// run in `sandbox`. Never downloads one.
    pub fn new(sandbox: Arc<dyn Sandbox>, chromium: Option<PathBuf>) -> Self {
        let path = ovra_services::child_path::or_inherited(std::env::var_os("PATH"));
        let found = launch::find(chromium.as_deref(), path.as_deref(), &launch::apps());
        let live = Live {
            sandbox: sandbox.clone(),
            found: found.clone(),
            chromium,
        };
        // Whether it may run is asked at each start, before the launcher
        // runs anything (`now`).
        let launcher = found
            .filter(|_| cfg!(unix))
            .map(|program| Box::new(launch::Chromium { program, sandbox }) as Box<dyn Launch>);
        let status = live.judge().0;
        Self {
            live: Some(live),
            ..Self::with(launcher, status)
        }
    }

    /// Whether a browser may start now, and if not why.
    fn now(&self) -> (SandboxStatus, Option<BrowserRefusal>) {
        match &self.live {
            Some(live) => live.judge(),
            None => (self.status.clone(), self.refusal),
        }
    }

    fn with(launcher: Option<Box<dyn Launch>>, status: SandboxStatus) -> Self {
        Self {
            launcher,
            live: None,
            status,
            refusal: None,
            sessions: Sessions::default(),
            starting: tokio::sync::Mutex::new(()),
            count: AtomicU64::new(0),
        }
    }

    fn next(&self) -> u64 {
        self.count.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn page(&self, id: &PageId) -> Result<Arc<Page>> {
        let sessions: Vec<Arc<Session>> = lock(&self.sessions).values().cloned().collect();
        sessions.iter().find_map(|s| s.page(id)).ok_or_else(|| {
            ProtocolError::new(ErrorCode::NotFound, format!("page {} not found", id.0))
        })
    }

    /// The session's browser, started in `profile` if it does not run.
    async fn session(
        &self,
        id: &SessionId,
        mut profile: SandboxProfile,
        sink: Arc<dyn BrowserSink>,
    ) -> Result<Arc<Session>> {
        let _one = self.starting.lock().await;
        if let Some(session) = lock(&self.sessions).get(id).cloned() {
            return Ok(session);
        }
        let launcher = match (self.now().0, self.launcher.as_ref()) {
            (SandboxStatus::Available { .. }, Some(launcher)) => launcher,
            (SandboxStatus::Unavailable { reason }, _) => {
                return Err(ProtocolError::new(ErrorCode::Unavailable, reason));
            }
            (SandboxStatus::Available { .. }, None) => {
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "the agent browser is unavailable",
                ));
            }
        };
        let dir = profile_dir(&std::env::temp_dir())?;
        // The core passes a placeholder: the browser's folder is its work dir.
        profile.work_dir.clone_from(&dir);
        // Whatever the caller said: a browser gets none of the person's state.
        profile.kind = ovra_services::ProfileKind::Browser;
        let launched = match launcher.launch(&profile, &dir) {
            Ok(launched) => launched,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        let session = Session::start(id.clone(), launched, sink, Some(dir), &self.sessions).await?;
        lock(&self.sessions).insert(id.clone(), session.clone());
        Ok(session)
    }
}

/// What [`ChromiumBrowser::new`] found, judged again on each call.
#[derive(Debug)]
struct Live {
    sandbox: Arc<dyn Sandbox>,
    found: Option<PathBuf>,
    /// The path the person chose, for the refusal's words.
    chromium: Option<PathBuf>,
}

impl Live {
    fn judge(&self) -> (SandboxStatus, Option<BrowserRefusal>) {
        let unavailable =
            |code, reason: String| (SandboxStatus::Unavailable { reason }, Some(code));
        match (&self.found, self.sandbox.browser_status()) {
            _ if !cfg!(unix) => unavailable(
                BrowserRefusal::NotSupported,
                "the agent browser needs Linux for now".into(),
            ),
            (_, SandboxStatus::Unavailable { reason }) => unavailable(
                BrowserRefusal::NoSandbox,
                format!(
                    "the agent browser runs only in the sandbox, which is unavailable: {reason}"
                ),
            ),
            (None, _) => unavailable(
                BrowserRefusal::NoChromium,
                match &self.chromium {
                    Some(path) => format!("no browser at {}", path.display()),
                    None => format!(
                        "install Chromium or Google Chrome: none of {} is on PATH",
                        launch::NAMES.join(", ")
                    ),
                },
            ),
            // What the sandbox does not cover, the browser in it does not either.
            (Some(program), SandboxStatus::Available { gaps, .. }) => (
                SandboxStatus::Available {
                    name: format!("Chromium at {}", program.display()),
                    gaps,
                },
                None,
            ),
        }
    }
}

/// A new, empty folder in `parent` only this user can enter, with a name
/// nobody can guess ahead: made here, never one planted there.
fn profile_dir(parent: &std::path::Path) -> Result<PathBuf> {
    let failed = |e: std::io::Error| {
        ProtocolError::new(
            ErrorCode::Internal,
            format!("no profile folder for the browser: {e}"),
        )
    };
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    loop {
        // Windows has no /dev/urandom.
        let dir = parent.join(format!("ovra-browser-{:032x}", rand::random::<u128>()));
        // `create` fails on anything already there, a link included.
        match builder.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(failed(e)),
        }
    }
}

impl Browser for ChromiumBrowser {
    fn status(&self) -> SandboxStatus {
        self.now().0
    }

    fn refusal(&self) -> Option<BrowserRefusal> {
        self.now().1
    }

    fn open(
        &self,
        session: SessionId,
        profile: SandboxProfile,
        url: String,
        size: Option<(u32, u32)>,
        sink: Arc<dyn BrowserSink>,
    ) -> BoxFuture<'_, Result<PageInfo>> {
        Box::pin(async move {
            let browser = self.session(&session, profile, sink).await?;
            if browser.pages().len() >= PAGES_PER_SESSION {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("a session has {PAGES_PER_SESSION} pages at most: close one first"),
                ));
            }
            let id = PageId(format!("pg{}", self.next()));
            browser.open(id, &url, size.unwrap_or(DEFAULT_SIZE)).await
        })
    }

    fn close(&self, page: &PageId) -> BoxFuture<'_, Result<()>> {
        let page = page.clone();
        Box::pin(async move {
            let sessions: Vec<Arc<Session>> = lock(&self.sessions).values().cloned().collect();
            sessions
                .iter()
                .any(|s| s.close(&page))
                .then_some(())
                .ok_or_else(|| {
                    ProtocolError::new(ErrorCode::NotFound, format!("page {} not found", page.0))
                })
        })
    }

    fn pid(&self, session: &SessionId) -> Option<u32> {
        lock(&self.sessions).get(session).and_then(|s| s.pid())
    }

    fn end(&self, session: &SessionId) {
        let ended = lock(&self.sessions).remove(session);
        if let Some(ended) = ended {
            ended.end();
        }
    }

    fn screencast(&self, page: &PageId, on: bool) -> Result<()> {
        self.page(page)?.screencast(on);
        Ok(())
    }

    fn input(&self, page: &PageId, event: InputEvent) -> BoxFuture<'_, Result<()>> {
        let page = self.page(page);
        Box::pin(async move { page?.input(&[event]).await })
    }

    fn snapshot(
        &self,
        page: &PageId,
        target: Option<String>,
        depth: Option<u32>,
    ) -> BoxFuture<'_, Result<String>> {
        let page = self.page(page);
        Box::pin(async move { page?.snapshot(target, depth).await })
    }

    fn act(&self, page: &PageId, action: PageAction) -> BoxFuture<'_, Result<()>> {
        let page = self.page(page);
        Box::pin(async move { page?.act(action).await })
    }

    fn changes(&self, page: &PageId) -> BoxFuture<'_, Result<Option<String>>> {
        let page = self.page(page);
        Box::pin(async move { page?.changes().await })
    }

    fn locate(&self, page: &PageId, target: &str, scroll: bool) -> BoxFuture<'_, Result<Located>> {
        let page = self.page(page);
        let target = target.to_owned();
        Box::pin(async move { page?.locate(&target, scroll).await })
    }

    fn console(&self, page: &PageId, since: u64, limit: usize) -> Result<Vec<ConsoleEntry>> {
        Ok(self.page(page)?.console(since, limit))
    }

    fn network(&self, page: &PageId, since: u64, limit: usize) -> Result<Vec<NetworkEntry>> {
        Ok(self.page(page)?.network(since, limit))
    }

    fn screenshot(
        &self,
        page: &PageId,
        target: Option<String>,
        full_page: bool,
    ) -> BoxFuture<'_, Result<Vec<u8>>> {
        let page = self.page(page);
        Box::pin(async move { page?.screenshot(target, full_page).await })
    }

    fn pick_at(&self, page: &PageId, x: i32, y: i32, up: u32) -> BoxFuture<'_, Result<Pick>> {
        let page = self.page(page);
        Box::pin(async move { page?.pick_at(x, y, up, format!("pk{}", self.next())).await })
    }

    fn inspect(&self, page: &PageId, element: ElementRef) -> BoxFuture<'_, Result<Inspected>> {
        let page = self.page(page);
        Box::pin(async move {
            let (element, png) = page?.inspect(element, format!("pk{}", self.next())).await?;
            Ok(Inspected { element, png })
        })
    }

    fn route(&self, page: &PageId, routes: Vec<Route>) -> BoxFuture<'_, Result<()>> {
        let page = self.page(page);
        Box::pin(async move { page?.route(routes).await })
    }

    fn audit(&self, page: &PageId) -> BoxFuture<'_, Result<Vec<AuditFinding>>> {
        let page = self.page(page);
        Box::pin(async move { page?.audit().await })
    }

    fn metrics(&self, page: &PageId) -> BoxFuture<'_, Result<PageMetrics>> {
        let page = self.page(page);
        Box::pin(async move { page?.metrics().await })
    }

    fn request(&self, page: &PageId, n: u64, bodies: bool) -> BoxFuture<'_, Result<RequestDetail>> {
        let page = self.page(page);
        Box::pin(async move { page?.request(n, bodies).await })
    }

    fn conditions(&self, page: &PageId, conditions: Conditions) -> BoxFuture<'_, Result<()>> {
        let sessions: Vec<Arc<Session>> = lock(&self.sessions).values().cloned().collect();
        let found = sessions
            .iter()
            .find_map(|s| s.page(page).map(|p| (s.clone(), p)))
            .ok_or_else(|| {
                ProtocolError::new(ErrorCode::NotFound, format!("page {} not found", page.0))
            });
        Box::pin(async move {
            let (session, page) = found?;
            page.conditions(conditions).await?;
            // The person sees the marks on Preview.
            session.report(&page);
            Ok(())
        })
    }

    fn profile(
        &self,
        page: &PageId,
        kind: Profiling,
        seconds: u32,
    ) -> BoxFuture<'_, Result<Profile>> {
        let page = self.page(page);
        Box::pin(async move { page?.profile(kind, seconds).await })
    }

    fn storage(&self, page: &PageId, op: StorageOp) -> BoxFuture<'_, Result<String>> {
        let page = self.page(page);
        Box::pin(async move { page?.storage(op).await })
    }

    fn eval(&self, page: &PageId, script: String) -> BoxFuture<'_, Result<String>> {
        let page = self.page(page);
        Box::pin(async move { page?.eval(&script).await })
    }
}

#[cfg(test)]
mod tests;
