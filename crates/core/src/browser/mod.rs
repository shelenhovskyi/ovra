//! The agent browser's core state (`docs/specs/servers-and-browser.md`,
//! ADR 0009): which session each page belongs to, the person's answers
//! to its navigations and the elements the person picked. Pages themselves are the [`Browser`] service's.
//!
//! A session's browser runs in a sandbox of its own that sees none of the
//! project, behind the session's netproxy, so the allowlist and the
//! loopback grants apply to it as to the agent. Nothing here calls the service with the lock held:
//! it may report through the sink at once.

mod acting;
pub(crate) mod navigation;
mod picks;
mod recordings;
mod shots;
mod tools;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::watch;

use crate::Core;
use crate::core::WeakCore;
use crate::protocol::agents::SessionId;
use crate::protocol::browser::{
    BrowserAvailability, BrowserEvent, BrowserRefusal, BrowserRequest, BrowserResponse,
    FrameMetadata, InputEvent, PageId, PageInfo, Pick,
};
use crate::protocol::netproxy::AllowedHost;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{
    BoxFuture, Browser, BrowserSink, ProfileNetwork, SandboxProfile, SandboxStatus,
};

pub(crate) use navigation::session_ended;
pub(crate) use picks::{pending, sent};

type Result<T> = std::result::Result<T, ProtocolError>;

/// At most this many pages per session (the spec's limit).
pub(crate) const MAX_PAGES: usize = 4;
/// The viewport when `open` names only one side, or none.
const DEFAULT_SIZE: (u32, u32) = (1280, 800);
/// The largest viewport side, in CSS pixels.
const MAX_SIDE: u32 = 4096;

#[derive(Debug)]
pub(crate) struct BrowserState {
    browser: Arc<dyn Browser>,
    state: Mutex<State>,
    /// Held while a page's screencast is decided and set (`recast`), so
    /// two decisions cannot land in the wrong order.
    casting: Mutex<()>,
}

#[derive(Debug, Default)]
struct State {
    sessions: BTreeMap<SessionId, Pages>,
    /// Agents' screenshots, kept past their sessions' browsers.
    shots: shots::Shots,
    /// Agents' recordings, running and kept.
    recordings: recordings::Recordings,
}

/// One session's browser, for this run of the session.
#[derive(Debug, Default)]
struct Pages {
    /// Open pages, in the order they opened.
    open: Vec<PageInfo>,
    /// Every page the session had, open or closed.
    had: BTreeSet<PageId>,
    /// Pages being opened, counted against [`MAX_PAGES`].
    opening: usize,
    /// The person's answers, for navigations and for scripts, by origin.
    answers: BTreeMap<navigation::Asked, bool>,
    /// Navigations and scripts waiting for the person.
    asks: BTreeMap<navigation::Asked, watch::Sender<Option<bool>>>,
    /// Origins the person typed on: a script there asks them first.
    typed: BTreeSet<String>,
    /// Origins where Ovra typed one of the project's keys (a script's
    /// `secret()`): what its tools answer is cleaned of the keys' values,
    /// and pictures of these origins ask as a script there does.
    keyed: BTreeSet<String>,
    /// Origins where the agent's own code ran (`browser_eval`, routes): no
    /// key is typed there, as that code could read it.
    scripted: BTreeSet<String>,
    /// The page `secret()` is about to type a key on: that one
    /// `browser_type` goes, though further typing on a keyed origin asks.
    key_typing: Option<PageId>,
    /// Keys the person pressed, counted: a script that ran while they
    /// typed sees what they typed.
    keys: u64,
    /// Per page, the last console message whose errors the agent heard of
    /// after an action.
    heard: BTreeMap<PageId, u64>,
    /// Pages the person watches: their screencast stays on when a
    /// recording ends.
    watched: BTreeSet<PageId>,
    /// Picks for the session's next message, with their pages.
    picks: Vec<(PageId, Pick)>,
    /// Picks its messages carried, the latest last.
    sent: Vec<(PageId, Pick)>,
    /// What the session's netproxy refused last (`host:port`, why), the
    /// latest last: what a page that could not load is told.
    refused: Vec<(String, String)>,
    /// A page from outside this computer loaded: the session read text
    /// anyone may write ([`navigation::has_read_the_web`]).
    read_the_web: bool,
}

/// The refusals a session's pages keep for their errors.
const REFUSALS_KEPT: usize = 8;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl BrowserState {
    /// The session's browser process while it runs.
    pub(crate) fn pid(&self, session: &SessionId) -> Option<u32> {
        self.browser.pid(session)
    }

    /// Up to `limit` console messages of `page` numbered above `since`,
    /// for the task's log (`docs/specs/logs.md`).
    pub(crate) fn console(
        &self,
        page: &PageId,
        since: u64,
        limit: usize,
    ) -> Result<Vec<crate::services::ConsoleEntry>> {
        self.browser.console(page, since, limit)
    }

    /// Up to `limit` requests of `page` numbered above `since`, for the
    /// task's Network tab (`docs/specs/network-tab.md`).
    pub(crate) fn network(
        &self,
        page: &PageId,
        since: u64,
        limit: usize,
    ) -> Result<Vec<crate::services::NetworkEntry>> {
        self.browser.network(page, since, limit)
    }

    pub(crate) fn new(browser: Arc<dyn Browser>) -> Self {
        Self {
            browser,
            state: Mutex::new(State::default()),
            casting: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Whether `session`'s agent has pages open.
    pub(crate) fn has_pages(&self, session: &SessionId) -> bool {
        self.lock()
            .sessions
            .get(session)
            .is_some_and(|p| !p.open.is_empty() || p.opening > 0)
    }

    /// Keeps a picture of `session`'s agent that is not of a page, as its
    /// screenshots are kept; its id, or `None` for one too large.
    pub(crate) fn keep_shot(&self, session: &SessionId, title: String, png: &[u8]) -> Option<u64> {
        self.lock()
            .shots
            .keep_named(session, String::new(), title, png)
    }

    /// Keeps a picture `session`'s agent looked at (agents/pictures.rs);
    /// its id, or `None` for one too large.
    pub(crate) fn keep_looked(
        &self,
        session: &SessionId,
        title: String,
        picture: &[u8],
    ) -> Option<u64> {
        self.lock().shots.keep_looked(session, title, picture)
    }

    /// Sets `page`'s screencast to what it needs now: on while the person
    /// watches it or it records.
    fn recast(&self, session: &SessionId, page: &PageId) -> Result<()> {
        let _order = lock(&self.casting);
        let on = {
            let st = self.lock();
            let watched = st
                .sessions
                .get(session)
                .is_some_and(|p| p.watched.contains(page));
            watched || st.recordings.recording(page)
        };
        self.browser.screencast(page, on)
    }
}

pub(crate) async fn handle(core: &Core, request: BrowserRequest) -> Result<Response> {
    let browser = core.browser_state().browser.clone();
    // `status` says why, even when no browser runs here; screenshots
    // taken before stay readable.
    if !matches!(
        request,
        BrowserRequest::Status { .. }
            | BrowserRequest::Shots { .. }
            | BrowserRequest::Shot { .. }
            | BrowserRequest::Recordings { .. }
            | BrowserRequest::Recording { .. }
    ) {
        available(browser.as_ref())?;
    }
    let answer = match request {
        BrowserRequest::Status { session } => {
            BrowserResponse::Status(availability(core, &session)?)
        }
        BrowserRequest::Open {
            session,
            url,
            width,
            height,
        } => {
            let size = match (width, height) {
                (None, None) => None,
                (w, h) => Some((w.unwrap_or(DEFAULT_SIZE.0), h.unwrap_or(DEFAULT_SIZE.1))),
            };
            BrowserResponse::Page(open(core, &session, url, size).await?)
        }
        BrowserRequest::Close { page } => {
            owner(core, &page)?;
            core.net().pull_page(core, &page);
            browser.close(&page).await?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        BrowserRequest::Screencast { page, on } => {
            let session = owner(core, &page)?;
            {
                let mut st = core.browser_state().lock();
                if let Some(pages) = st.sessions.get_mut(&session) {
                    if on {
                        pages.watched.insert(page.clone());
                    } else {
                        pages.watched.remove(&page);
                    }
                }
            }
            // A recording keeps its frames whoever stops watching.
            core.browser_state().recast(&session, &page)?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        BrowserRequest::Input { page, event } => {
            let session = owner(core, &page)?;
            // What the person types may be a password: scripts ask from now on.
            if matches!(event, InputEvent::KeyDown { .. }) {
                typed_on(core, &session, &page).await;
            }
            browser.input(&page, event).await?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        BrowserRequest::Pick { page, x, y, up } => {
            owner(core, &page)?;
            BrowserResponse::Picked(Box::new(browser.pick_at(&page, x, y, up).await?))
        }
        BrowserRequest::Attach { page, picks } => {
            picks::attach(core, &page, picks)?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        BrowserRequest::AnswerNavigation {
            page,
            origin,
            allow,
            script,
        } => {
            navigation::answer(core, &page, origin, allow, script)?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        BrowserRequest::AllowSite { session, site } => {
            navigation::allow_site(core, &session, site)?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        BrowserRequest::Shots { session } => {
            BrowserResponse::Shots(core.browser_state().lock().shots.of(&session))
        }
        BrowserRequest::Shot { session, id } => {
            let png = core.browser_state().lock().shots.png(&session, id)?;
            BrowserResponse::Shot { png }
        }
        BrowserRequest::Console { page, since } => {
            owner(core, &page)?;
            BrowserResponse::Console {
                lines: tools::problems(browser.as_ref(), &page, since)?,
            }
        }
        BrowserRequest::Recordings { session } => {
            BrowserResponse::Recordings(core.browser_state().lock().recordings.of(&session))
        }
        BrowserRequest::Recording { session, id } => {
            let frames = core
                .browser_state()
                .lock()
                .recordings
                .frames(&session, id)?;
            BrowserResponse::Recording { frames }
        }
    };
    Ok(Response::Browser(answer))
}

/// Opens `url` in a new page of `session`'s browser, starting it in the
/// session's sandbox profile if it does not run.
pub(crate) async fn open(
    core: &Core,
    session: &SessionId,
    url: String,
    size: Option<(u32, u32)>,
) -> Result<PageInfo> {
    let state = core.browser_state();
    available(state.browser.as_ref())?;
    if url != "about:blank" {
        crate::core::check_web_url(&url)?;
    }
    if size.is_some_and(|(w, h)| !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h)) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("width and height are 1 to {MAX_SIDE}"),
        ));
    }
    navigation::refused_for_script(core, session, &url)?;
    let mut profile = profile(core, session)?;
    // Its own door of the session's netproxy: the sites the person allowed
    // this browser reach it, and the agent's commands never do.
    if let Some(door) = core.sessions().net_browser(session).await? {
        profile.network = ProfileNetwork::Proxy {
            address: door.address,
            ca_bundle: door.ca_bundle,
            variables: Vec::new(),
        };
    }
    {
        let mut st = state.lock();
        let pages = st.sessions.entry(session.clone()).or_default();
        if pages.open.len() + pages.opening >= MAX_PAGES {
            return Err(conflict(format!(
                "a session has {MAX_PAGES} pages at most: close one first"
            )));
        }
        pages.opening += 1;
    }
    let sink = Arc::new(Sink {
        core: core.downgrade(),
        session: session.clone(),
    });
    let opened = (state.browser)
        .open(session.clone(), profile, url, size, sink)
        .await;
    let mut st = state.lock();
    let Some(pages) = st.sessions.get_mut(session) else {
        // The session ended meanwhile, and its browser with it.
        drop(st);
        state.browser.end(session);
        return Err(conflict("the session has ended"));
    };
    pages.opening -= 1;
    let info = opened?;
    upsert(core, session, pages, info.clone());
    Ok(info)
}

/// What the session's browser may touch: its own fresh profile folder,
/// which the service makes and puts in `work_dir` (the core passes an
/// empty placeholder, so a service that does not replace it cannot start
/// one), and the session's netproxy as its only way out. Never the
/// project: Chromium runs with `--no-sandbox` inside Ovra's sandbox, so a
/// page that breaks its renderer gets what this profile allows. The
/// browser runs in the sandbox whatever the agent's level, even where the
/// person switched it off for agents (`docs/specs/browser-in-sandbox.md`).
fn profile(core: &Core, session: &SessionId) -> Result<SandboxProfile> {
    let (info, network) = core.sessions().find(session, |s| (s.info(), s.network()))?;
    if info.status.is_ended() {
        return Err(conflict("the session has ended"));
    }
    match network {
        Some(network @ ProfileNetwork::Proxy { .. }) => Ok(SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: crate::services::ProfileKind::Browser,
            agent_state: None,
            project: None,
            work_env: None,
            grants: Vec::new(),
            work_dir: PathBuf::new(),
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network,
        }),
        _ => Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "the agent browser runs only behind its session's netproxy, and this session has \
             none",
        )),
    }
}

/// Whether `session`'s browser can run, and if not, why, most basic first:
/// the session ended, no browser here, or no netproxy for it.
fn availability(core: &Core, session: &SessionId) -> Result<BrowserAvailability> {
    let refused = |code, reason| Ok(BrowserAvailability::Refused { code, reason });
    let profile = profile(core, session);
    match &profile {
        Err(e) if e.code == ErrorCode::Conflict => {
            return refused(BrowserRefusal::SessionEnded, e.message.clone());
        }
        Err(e) if e.code != ErrorCode::Unavailable => return Err(e.clone()),
        _ => {}
    }
    let browser = core.browser_state().browser.as_ref();
    if let SandboxStatus::Unavailable { reason } = browser.status() {
        // A service that gives no code is not here, for this build.
        let code = browser.refusal().unwrap_or(BrowserRefusal::NotSupported);
        return refused(code, reason);
    }
    match profile {
        Ok(_) => Ok(BrowserAvailability::Available),
        Err(e) => refused(BrowserRefusal::NotSandboxed, e.message),
    }
}

/// The session an open page belongs to.
pub(crate) fn owner(core: &Core, page: &PageId) -> Result<SessionId> {
    let st = core.browser_state().lock();
    st.sessions
        .iter()
        .find(|(_, p)| p.open.iter().any(|i| i.id == *page))
        .map(|(s, _)| s.clone())
        .ok_or_else(|| page_not_found(page))
}

/// The session's open pages.
pub(crate) fn pages(core: &Core, session: &SessionId) -> Vec<PageInfo> {
    let st = core.browser_state().lock();
    st.sessions
        .get(session)
        .map(|p| p.open.clone())
        .unwrap_or_default()
}

/// Adds or updates a page and tells every front end.
fn upsert(core: &Core, session: &SessionId, pages: &mut Pages, info: PageInfo) {
    if info.session != *session {
        return;
    }
    pages.had.insert(info.id.clone());
    if let Ok(project) = core.sessions().find(session, |s| s.info().project.clone()) {
        let label = if info.title.trim().is_empty() {
            origin(&info.url)
        } else {
            info.title.clone()
        };
        core.net().page_opened(&project, session, &info.id);
        core.logs().add(
            crate::logs::NewSource {
                project,
                session: Some(session.clone()),
                kind: crate::protocol::logs::LogSourceKind::Browser,
                key: info.id.0.clone(),
                label: format!("Page: {label}"),
            },
            Some(std::sync::Arc::new(crate::logs::sources::Console::new(
                info.id.clone(),
            ))),
        );
    }
    match pages.open.iter_mut().find(|p| p.id == info.id) {
        Some(known) if *known == info => return,
        Some(known) => *known = info,
        None => pages.open.push(info),
    }
    emit_pages(core, session, pages);
}

fn emit_pages(core: &Core, session: &SessionId, pages: &Pages) {
    core.emit(BrowserEvent::Pages {
        session: session.clone(),
        pages: pages.open.clone(),
    });
}

/// How one session's browser reports; holds the core weakly.
#[derive(Debug)]
struct Sink {
    core: WeakCore,
    session: SessionId,
}

impl BrowserSink for Sink {
    fn frame(&self, page: &PageId, jpeg: String, metadata: FrameMetadata) {
        let Some(core) = self.core.upgrade() else {
            return;
        };
        let open = pages(&core, &self.session).iter().any(|p| p.id == *page);
        if open {
            let wanted = {
                let mut st = core.browser_state().lock();
                st.recordings.frame(page, &jpeg);
                st.recordings.recording(page)
                    || st
                        .sessions
                        .get(&self.session)
                        .is_some_and(|p| p.watched.contains(page))
            };
            // A recording that ended and nobody watches: no more frames.
            // Turning off never sends a frame back here.
            if !wanted {
                let _ = core.browser_state().recast(&self.session, page);
            }
            core.emit(BrowserEvent::Frame {
                page: page.clone(),
                jpeg,
                metadata,
            });
        }
    }

    fn page(&self, info: PageInfo) {
        if let Some(core) = self.core.upgrade() {
            let mut st = core.browser_state().lock();
            // Pages of an ended session are gone with it.
            if let Some(pages) = st.sessions.get_mut(&self.session) {
                upsert(&core, &self.session, pages, info);
            }
        }
    }

    fn closed(&self, page: &PageId) {
        if let Some(core) = self.core.upgrade() {
            let mut st = core.browser_state().lock();
            // What it recorded until it closed is kept.
            st.recordings.stop(page);
            core.logs().end(&format!("browser:{}", page.0));
            core.net().page_closed(page);
            if let Some(pages) = st.sessions.get_mut(&self.session) {
                let before = pages.open.len();
                pages.open.retain(|p| p.id != *page);
                pages.heard.remove(page);
                pages.watched.remove(page);
                if pages.open.len() != before {
                    emit_pages(&core, &self.session, pages);
                }
            }
        }
    }

    fn navigation(&self, page: &PageId, origin: String) -> BoxFuture<'_, bool> {
        let page = page.clone();
        Box::pin(async move {
            match self.core.upgrade() {
                Some(core) => navigation::decide(&core, &self.session, &page, origin).await,
                None => false,
            }
        })
    }
}

/// The netproxy refused `host` (`host:port`) for `why` on `session`'s
/// proxy or its browser's door: kept while the session has a browser, for
/// [`unreachable`].
pub(crate) fn refused(core: &Core, session: &SessionId, host: &str, why: &str) {
    let mut st = core.browser_state().lock();
    if let Some(pages) = st.sessions.get_mut(session) {
        pages.refused.push((host.to_owned(), why.to_owned()));
        let over = pages.refused.len().saturating_sub(REFUSALS_KEPT);
        pages.refused.drain(..over);
    }
}

/// A page of `session` that could not load through the netproxy says why,
/// as the netproxy said it, so the agent asks for the site rather than
/// telling the person to check their internet. Other errors stay as they are.
pub(crate) fn unreachable(
    core: &Core,
    session: &SessionId,
    url: &str,
    err: ProtocolError,
) -> ProtocolError {
    let at = origin(url);
    if err.code == ErrorCode::Forbidden && navigation::waits(core, session, &at) {
        return ProtocolError::new(
            ErrorCode::Conflict,
            format!(
                "The person has not answered yet: a card in the task asks them to let your browser \
                 open {at}. This is not a denial. Work on what does not need the page, or end your \
                 turn; open it again once they answer."
            ),
        );
    }
    let tunnel = [
        "ERR_TUNNEL_CONNECTION_FAILED",
        "ERR_PROXY_CONNECTION_FAILED",
    ];
    if !tunnel.iter().any(|t| err.message.contains(t)) {
        return err;
    }
    // The netproxy names what it refused as `host:port`.
    let at = site_of(&origin(url)).map(|s| format!("{}:{}", s.host, s.port.unwrap_or(443)));
    let why = at.and_then(|at| {
        let st = core.browser_state().lock();
        let pages = st.sessions.get(session)?;
        pages.refused.iter().rev().find(|(h, _)| *h == at).cloned()
    });
    let said = match why {
        Some((at, why)) if why.contains("loopback, private or link-local") => format!(
            "Ovra's network filter refused {at}: {why}. On this network the name points to this \
             machine or the local network, which agents never reach; the internet connection is \
             not the problem."
        ),
        Some((at, why)) => format!(
            "Ovra's network filter refused {at}: {why}. Ask the person for the site with \
             request_settings_change; the internet connection is not the problem."
        ),
        None => "The site could not be reached from this computer: its name did not resolve or \
                 the network did not answer. Ovra's network filter did not refuse it."
            .to_owned(),
    };
    ProtocolError::new(err.code, format!("{} {said}", err.message))
}

/// The site a navigation's `origin` (`scheme://host[:port]`) names, as the
/// netproxy lists it: the host and its port, the scheme's when none is
/// given. None for an origin that is no public http or https host.
pub(crate) fn site_of(origin: &str) -> Option<AllowedHost> {
    let (scheme, rest) = origin.split_once("://")?;
    let default = match scheme {
        "https" => 443,
        "http" => 80,
        _ => return None,
    };
    // `[::1]:8080`, `host:8080` or a bare host.
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(':') && port.bytes().all(|b| b.is_ascii_digit()) => {
            (host, port.parse::<u16>().ok()?)
        }
        _ => (rest, default),
    };
    let host = crate::netproxy::parse_host(host).ok()?;
    // This machine is the session's servers' (loopback grants), never a site.
    if host == "localhost" || host.ends_with(".localhost") {
        return None;
    }
    Some(AllowedHost {
        host,
        port: Some(port),
    })
}

/// Someone typed on `page` of `session`: its origin counts as typed on,
/// so scripts there ask first, and routes set before on that origin end.
pub(super) async fn typed_on(core: &Core, session: &SessionId, page: &PageId) {
    let mut unroute = Vec::new();
    {
        let mut st = core.browser_state().lock();
        if let Some(pages) = st.sessions.get_mut(session) {
            let at = pages
                .open
                .iter()
                .find(|p| p.id == *page)
                .map(|p| origin(&p.url));
            if let Some(at) = at {
                // Routes set before were never asked about here, on any of
                // the session's pages of this origin.
                let allowed = pages.answers.get(&(true, at.clone())) == Some(&true);
                if pages.typed.insert(at.clone()) && !allowed {
                    unroute = pages
                        .open
                        .iter()
                        .filter(|p| origin(&p.url) == at)
                        .map(|p| p.id.clone())
                        .collect();
                }
            }
            pages.keys += 1;
        }
    }
    let browser = core.browser_state().browser.clone();
    for page in &unroute {
        // The browser forgets its routes before it tells Chromium, so a
        // failure here still answers nothing: the key goes on.
        let _ = browser.route(page, Vec::new()).await;
    }
}

/// `scheme://host[:port]` of a URL, as the browser names origins.
pub(crate) fn origin(url: &str) -> String {
    let start = url.find("://").map_or(0, |i| i + 3);
    let end = url[start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| start + i);
    url[..end].to_owned()
}

fn available(browser: &dyn Browser) -> Result<()> {
    match browser.status() {
        SandboxStatus::Unavailable { reason } => {
            Err(ProtocolError::new(ErrorCode::Unavailable, reason))
        }
        SandboxStatus::Available { .. } => Ok(()),
    }
}

fn page_not_found(page: &PageId) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("page {} not found", page.0))
}

fn conflict(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, message)
}

#[cfg(test)]
mod tests;
