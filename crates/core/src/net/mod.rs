//! The network requests of tasks (`docs/specs/network-tab.md`): what each
//! session's netproxy let through or refused, and what the pages of its
//! agent browser asked for, numbered in one order and kept per session in
//! memory only.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::logs::Owners;
use crate::protocol::agents::SessionId;
use crate::protocol::browser::PageId;
use crate::protocol::net::{NetFrom, NetPage, NetRequest, NetRequestMsg, NetResponse};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ProtocolError, Response};
use crate::services::NetRecord;

type Result<T> = std::result::Result<T, ProtocolError>;

/// Requests kept per session; older ones go first.
const PER_SESSION: usize = 2000;
/// Requests a page without `since` gets: the latest.
const LAST: usize = 200;
/// Hosts, paths and reasons are cut to this many characters.
const MAX_TEXT: usize = 2048;
/// Browser requests read at once per page.
const BROWSER_BATCH: usize = 500;

#[derive(Debug, Default)]
pub(crate) struct Net {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    last: u64,
    rings: BTreeMap<(ProjectId, SessionId), VecDeque<NetRequest>>,
    pages: BTreeMap<PageId, Page>,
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
            method: record.method.as_deref().map(cut),
            host: cut(&record.host),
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

    /// Takes the ended requests of the pages `owners` covers.
    fn pull(&self, core: &Core, owners: &Owners) {
        let pages: Vec<(PageId, u64)> = self
            .lock()
            .pages
            .iter()
            .filter(|(_, p)| owners.has(&p.project, Some(&p.session)))
            .map(|(id, p)| (id.clone(), p.pending.first().map_or(p.seen, |n| n - 1)))
            .collect();
        for (page, from) in pages {
            let Ok(entries) = core.browser_state().network(&page, from, BROWSER_BATCH) else {
                continue;
            };
            let mut inner = self.lock();
            let Some(known) = inner.pages.get_mut(&page) else {
                continue;
            };
            let (project, session) = (known.project.clone(), known.session.clone());
            let mut rows = Vec::new();
            for entry in entries {
                let done = entry.status.is_some() || entry.error.is_some();
                let fresh = entry.n > known.seen || known.pending.contains(&entry.n);
                if !fresh {
                    continue;
                }
                known.seen = known.seen.max(entry.n);
                if !done {
                    known.pending.insert(entry.n);
                    continue;
                }
                known.pending.remove(&entry.n);
                let (host, port, path) = split_url(&entry.url);
                rows.push(NetRequest {
                    id: 0,
                    at_ms: crate::agents::now_ms(),
                    session: session.clone(),
                    from: NetFrom::Browser,
                    method: Some(cut(&entry.method)),
                    host: cut(&host),
                    port,
                    path: Some(cut(&path)),
                    status: entry.status,
                    sent: None,
                    received: None,
                    ms: None,
                    error: entry.error.as_deref().map(cut),
                });
            }
            for row in rows {
                inner.keep(&project, row);
            }
        }
    }

    fn page(&self, owners: &Owners, since: Option<u64>) -> NetPage {
        let inner = self.lock();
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
    fn keep(&mut self, project: &ProjectId, mut row: NetRequest) {
        self.last += 1;
        row.id = self.last;
        let ring = self
            .rings
            .entry((project.clone(), row.session.clone()))
            .or_default();
        if ring.len() >= PER_SESSION {
            ring.pop_front();
        }
        ring.push_back(row);
    }
}

/// Host, port and path with query of an `http(s)://` URL; the scheme's
/// port when none is named.
fn split_url(url: &str) -> (String, u16, String) {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let slash = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(slash);
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    let default = if scheme == "https" || scheme == "wss" {
        443
    } else {
        80
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || authority.starts_with('[') => {
            match port.parse() {
                Ok(port) => (host, port),
                Err(_) => (authority, default),
            }
        }
        _ => (authority, default),
    };
    let path = if path.is_empty() { "/" } else { path };
    (host.to_owned(), port, path.to_owned())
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
