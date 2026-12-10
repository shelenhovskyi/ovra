//! The network requests of tasks (`docs/specs/network-tab.md`): what each
//! session's netproxy let through or refused, and what the pages of its
//! agent browser asked for, numbered in one order and kept per session in
//! memory only.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::core::WeakCore;
use crate::logs::Owners;
use crate::protocol::agents::SessionId;
use crate::protocol::audit::AuditEvent;
use crate::protocol::browser::PageId;
use crate::protocol::net::{NetFrom, NetPage, NetRequest, NetRequestMsg, NetResponse};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ProtocolError, Response};
use crate::services::{NetCore, NetRecord};

type Result<T> = std::result::Result<T, ProtocolError>;

/// Requests kept per session; older ones go first.
const PER_SESSION: usize = 2000;
/// Requests a page without `since` gets: the latest.
const LAST: usize = 200;
/// Paths and reasons are cut to this many characters; hosts and methods
/// to [`MAX_NAME`].
const MAX_TEXT: usize = 2048;
const MAX_NAME: usize = 256;
/// Browser requests read at once per page, and reads at most per pull.
const BROWSER_BATCH: usize = 500;
const BROWSER_ROUNDS: usize = 4;
/// Requests a page of the agent browser keeps.
const BROWSER_KEPT: u64 = 1000;
/// Requests kept in all; past it the sessions written to longest ago go
/// first, whole. Small in tests, so passing it is cheap.
#[cfg(not(test))]
const ALL: usize = 40_000;
#[cfg(test)]
const ALL: usize = 5_000;
/// How long a session's requests stay after it ended.
const KEPT_AFTER_END_MS: u64 = 60 * 60 * 1000;

#[derive(Debug, Default)]
pub(crate) struct Net {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    last: u64,
    rings: BTreeMap<(ProjectId, SessionId), VecDeque<NetRequest>>,
    /// Requests in all rings.
    count: usize,
    pages: BTreeMap<PageId, Page>,
    /// When sessions that ended did, in ms; their rings go an hour later.
    ended: BTreeMap<SessionId, u64>,
}

/// A page of an agent browser whose requests are read when the log is.
#[derive(Debug)]
struct Page {
    project: ProjectId,
    session: SessionId,
    /// Every request up to this one is done and taken, or pending.
    seen: u64,
    /// Requests seen running: taken once they end.
    pending: BTreeSet<u64>,
}

fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

fn name(text: &str) -> String {
    text.chars().take(MAX_NAME).collect()
}

/// A row for an ended request of a page; `None` for one that is not
/// HTTP (`data:`, `blob:`).
fn browser_row(session: &SessionId, entry: &crate::services::NetworkEntry) -> Option<NetRequest> {
    let (host, port, path) = split_url(&entry.url)?;
    Some(NetRequest {
        id: 0,
        at_ms: crate::agents::now_ms(),
        session: session.clone(),
        from: NetFrom::Browser,
        method: Some(name(&entry.method)),
        host: name(&host),
        port,
        path: Some(cut(&path)),
        status: entry.status,
        sent: None,
        received: None,
        ms: None,
        error: entry.error.as_deref().map(cut),
    })
}

impl Net {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps a request the session's netproxy saw end.
    pub(crate) fn record(&self, project: &ProjectId, session: &SessionId, record: NetRecord) {
        let row = NetRequest {
            id: 0,
            at_ms: crate::agents::now_ms(),
            session: session.clone(),
            from: NetFrom::Proxy,
            method: record.method.as_deref().map(name),
            host: name(&record.host),
            port: record.port,
            path: record.path.as_deref().map(cut),
            status: record.status,
            sent: record.sent,
            received: record.received,
            ms: record.ms,
            error: record.error.as_deref().map(cut),
        };
        self.lock().keep(project, row);
    }

    /// Reads `page`'s requests from now on, for `session`'s task.
    pub(crate) fn page_opened(&self, project: &ProjectId, session: &SessionId, page: &PageId) {
        self.lock().pages.entry(page.clone()).or_insert(Page {
            project: project.clone(),
            session: session.clone(),
            seen: 0,
            pending: BTreeSet::new(),
        });
    }

    pub(crate) fn page_closed(&self, page: &PageId) {
        self.lock().pages.remove(page);
    }

    /// Takes what `session`'s pages asked for while its browser still
    /// answers, and keeps its requests for an hour more.
    pub(crate) fn session_ended(&self, core: &Core, session: &SessionId) {
        let pages: Vec<PageId> = self
            .lock()
            .pages
            .iter()
            .filter(|(_, p)| p.session == *session)
            .map(|(id, _)| id.clone())
            .collect();
        for page in &pages {
            self.pull_page(core, page);
        }
        let mut inner = self.lock();
        for page in &pages {
            inner.pages.remove(page);
        }
        inner.ended.insert(session.clone(), crate::agents::now_ms());
    }

    #[cfg(test)]
    pub(crate) fn ended(&self, session: &SessionId) -> bool {
        self.lock().ended.contains_key(session)
    }

    /// `session` works again: its requests are kept again.
    pub(crate) fn session_working(&self, session: &SessionId) {
        self.lock().ended.remove(session);
    }

    /// Takes the ended requests of the pages `owners` covers.
    fn pull(&self, core: &Core, owners: &Owners) {
        let pages: Vec<PageId> = self
            .lock()
            .pages
            .iter()
            .filter(|(_, p)| owners.has(&p.project, Some(&p.session)))
            .map(|(id, _)| id.clone())
            .collect();
        for page in pages {
            self.pull_page(core, &page);
        }
    }

    /// Takes `page`'s new requests that ended, and those seen running
    /// before that ended since. New ones are read from where the last read
    /// stopped, so a request that never ends holds nothing up.
    pub(crate) fn pull_page(&self, core: &Core, page: &PageId) {
        let Some((seen, oldest_pending)) = self
            .lock()
            .pages
            .get(page)
            .map(|p| (p.seen, p.pending.first().copied()))
        else {
            return;
        };
        let browser = core.browser_state();
        let mut entries = Vec::new();
        // Running ones seen before, up to where new ones start.
        let mut from = oldest_pending.map_or(seen, |first| first.saturating_sub(1));
        while from < seen {
            let Ok(batch) = browser.network(page, from, BROWSER_BATCH) else {
                break;
            };
            let full = batch.len() == BROWSER_BATCH;
            from = batch.last().map_or(seen, |e| e.n);
            entries.extend(batch.into_iter().filter(|e| e.n <= seen));
            if !full {
                break;
            }
        }
        let mut from = seen;
        for _ in 0..BROWSER_ROUNDS {
            let Ok(batch) = browser.network(page, from, BROWSER_BATCH) else {
                break;
            };
            let full = batch.len() == BROWSER_BATCH;
            from = batch.last().map_or(from, |e| e.n);
            entries.extend(batch);
            if !full {
                break;
            }
        }
        let mut inner = self.lock();
        let Some(known) = inner.pages.get_mut(page) else {
            return;
        };
        let (project, session) = (known.project.clone(), known.session.clone());
        let mut rows = Vec::new();
        for entry in entries {
            let fresh = entry.n > known.seen || known.pending.contains(&entry.n);
            if !fresh {
                continue;
            }
            known.seen = known.seen.max(entry.n);
            if entry.status.is_none() && entry.error.is_none() {
                known.pending.insert(entry.n);
                continue;
            }
            known.pending.remove(&entry.n);
            if let Some(row) = browser_row(&session, &entry) {
                rows.push(row);
            }
        }
        // The browser keeps its latest requests only: older running ones
        // are gone from it and never end here.
        let kept_from = known.seen.saturating_sub(BROWSER_KEPT);
        known.pending.retain(|n| *n > kept_from);
        for row in rows {
            inner.keep(&project, row);
        }
    }

    fn page(&self, owners: &Owners, since: Option<u64>) -> NetPage {
        let mut inner = self.lock();
        inner.forget_ended(crate::agents::now_ms());
        let mut requests: Vec<NetRequest> = inner
            .rings
            .iter()
            .filter(|((project, session), _)| owners.has(project, Some(session)))
            .flat_map(|(_, ring)| ring.iter())
            .filter(|r| since.is_none_or(|s| r.id > s))
            .cloned()
            .collect();
        requests.sort_by_key(|r| r.id);
        if since.is_none() {
            requests.drain(..requests.len().saturating_sub(LAST));
        }
        let next = requests.last().map_or(since.unwrap_or(0), |r| r.id);
        NetPage { requests, next }
    }
}

impl Inner {
    /// Drops the rings of sessions that ended over an hour before `now`.
    fn forget_ended(&mut self, now: u64) {
        let gone: BTreeSet<SessionId> = self
            .ended
            .iter()
            .filter(|(_, at)| now.saturating_sub(**at) > KEPT_AFTER_END_MS)
            .map(|(session, _)| session.clone())
            .collect();
        if gone.is_empty() {
            return;
        }
        self.ended.retain(|session, _| !gone.contains(session));
        let count = &mut self.count;
        self.rings.retain(|(_, session), ring| {
            let keep = !gone.contains(session);
            if !keep {
                *count -= ring.len();
            }
            keep
        });
    }

    fn keep(&mut self, project: &ProjectId, mut row: NetRequest) {
        self.forget_ended(row.at_ms);
        self.last += 1;
        row.id = self.last;
        let ring = self
            .rings
            .entry((project.clone(), row.session.clone()))
            .or_default();
        if ring.len() >= PER_SESSION {
            ring.pop_front();
            self.count -= 1;
        }
        ring.push_back(row);
        self.count += 1;
        while self.count > ALL {
            // The ring whose newest request is oldest: a session long done.
            let Some(stale) = self
                .rings
                .iter()
                .min_by_key(|(_, ring)| ring.back().map_or(0, |r| r.id))
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(ring) = self.rings.remove(&stale) {
                self.count -= ring.len();
            }
        }
    }
}

/// Host, port and path with query of an `http(s)` or `ws(s)` URL; the
/// scheme's port when none is named. `None` for other schemes.
fn split_url(url: &str) -> Option<(String, u16, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme {
        "http" | "ws" => 80,
        "https" | "wss" => 443,
        _ => return None,
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    // `[::1]:8080`: the port follows the bracket.
    let (host, port) = match authority.strip_prefix('[') {
        Some(inside) => match inside.split_once(']') {
            Some((ip, after)) => (format!("[{ip}]"), after.strip_prefix(':')),
            None => (authority.to_owned(), None),
        },
        None => match authority.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port)),
            None => (authority.to_owned(), None),
        },
    };
    let port = port.and_then(|p| p.parse().ok()).unwrap_or(default);
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    Some((host, port, path))
}

impl Core {
    /// The requests of `session`'s task, or of the whole project without
    /// one (`net.requests`).
    pub(crate) fn net_page(
        &self,
        project: &ProjectId,
        session: Option<&SessionId>,
        since: Option<u64>,
    ) -> Result<NetPage> {
        let owners = match session {
            Some(session) => crate::logs::task_owners(self, project, session)?,
            None => crate::logs::project_owners(self, project)?,
        };
        self.net().pull(self, &owners);
        Ok(self.net().page(&owners, since))
    }
}

/// The core behind a netproxy's reporter, held weakly: once the core is
/// gone the reporter's calls do nothing.
#[derive(Debug)]
struct NetLink(WeakCore);

impl NetCore for NetLink {
    fn audit(&self, project: &ProjectId, session: &SessionId, event: AuditEvent) {
        if let Some(core) = self.0.upgrade() {
            crate::audit::record(&core, project, Some(session), event);
        }
    }
    fn record(&self, project: &ProjectId, session: &SessionId, record: NetRecord) {
        if let Some(core) = self.0.upgrade() {
            core.net().record(project, session, record);
        }
    }
    fn browser_refused(&self, session: &SessionId, host: &str, reason: &str) {
        if let Some(core) = self.0.upgrade() {
            crate::browser::refused(&core, session, host, reason);
        }
    }
}

/// What a [`crate::services::NetReporter`] reports to besides the front
/// ends: this core, while it lives.
pub(crate) fn link(core: Option<WeakCore>) -> Option<Arc<dyn NetCore>> {
    core.map(|core| Arc::new(NetLink(core)) as Arc<dyn NetCore>)
}

pub(crate) fn handle(core: &Core, request: NetRequestMsg) -> Result<Response> {
    match request {
        NetRequestMsg::Requests {
            project,
            session,
            since,
        } => core
            .net_page(&project, session.as_ref(), since)
            .map(|page| Response::Net(NetResponse::Page(page))),
    }
}
