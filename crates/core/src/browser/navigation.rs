//! Which origins a session's browser may load. A granted server of the
//! session (`http://localhost:P` or `http://127.0.0.1:P` while its grant
//! holds) loads at once; any other origin asks the person once per session
//! and waits a little for `browser.answer_navigation`. Without an answer by
//! then the navigation is refused but the ask stays on the person's card:
//! the agent hears that the person has not answered yet, not a denial, and
//! opens the page again once they answer. Every answer is kept for the
//! session and audited. A site on the project's network list loads
//! without a card: the person allowed it already, as when they allow it
//! while a card waits (transcript review 2026-12-08: a site applied for the
//! whole project still asked, and the page stayed blocked).

use std::time::Duration;

use tokio::sync::watch;

use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::audit::{AuditEvent, NavigationBy};
use crate::protocol::browser::{BrowserEvent, PageId};
use crate::protocol::netproxy::AllowedHost;
use crate::protocol::{ErrorCode, ProtocolError};

use super::{Result, emit_pages, page_not_found};

/// How long a navigation waits for the person before the agent hears that
/// the card still waits (owner's Mac check, 2026-12-06: two minutes of
/// waiting looked like a slow agent).
pub(super) const ASK_TIMEOUT: Duration = Duration::from_secs(20);

/// Whether the session's browser may load `origin` (`scheme://host[:port]`).
pub(super) async fn decide(
    core: &Core,
    session: &SessionId,
    page: &PageId,
    origin: String,
) -> bool {
    if origin == "about:blank" || granted(core, session, &origin) {
        return true;
    }
    let allowed = listed(core, session, &origin) || ask(core, session, page, origin, false).await;
    if allowed {
        read_the_web(core, session);
    }
    allowed
}

/// The session's browser loads a page from outside this computer: what it
/// reads there is anyone's text, which may try to steer it (owner
/// 2026-12-10). From now on, for the rest of the session, Bypass no
/// longer skips what Full access asks about (`agents::policy_and_why`).
fn read_the_web(core: &Core, session: &SessionId) {
    let mut st = core.browser_state().lock();
    if let Some(pages) = st.sessions.get_mut(session) {
        pages.read_the_web = true;
    }
}

/// [`read_the_web`] for a session that has no browser in a test.
#[cfg(test)]
pub(crate) fn mark_read_the_web(core: &Core, session: &SessionId) {
    let mut st = core.browser_state().lock();
    st.sessions.entry(session.clone()).or_default().read_the_web = true;
}

/// Whether `session`'s browser has loaded a page from outside this
/// computer ([`read_the_web`]).
pub(crate) fn has_read_the_web(core: &Core, session: &SessionId) -> bool {
    let st = core.browser_state().lock();
    st.sessions.get(session).is_some_and(|p| p.read_the_web)
}

/// Whether the site of `origin` is on the network list of `session`'s
/// project, which the browser's door of the netproxy reaches too.
fn listed(core: &Core, session: &SessionId, origin: &str) -> bool {
    let Some(site) = super::site_of(origin) else {
        return false;
    };
    let Ok(project) = core.sessions().find(session, |s| s.info().project) else {
        return false;
    };
    core.project_store()
        .allowlist(&project)
        .is_ok_and(|list| list.hosts.iter().any(|h| covers(h, &site)))
}

/// Whether the list's `host` lets a connection to `site` (one port) through,
/// as the netproxy matches it: the same name, and the port, or 80 and 443
/// when it names none.
fn covers(host: &AllowedHost, site: &AllowedHost) -> bool {
    host.host == site.host
        && match (host.port, site.port) {
            (Some(p), Some(port)) => p == port,
            (None, Some(port)) => port == 443 || port == 80,
            (_, None) => false,
        }
}

/// The project's network list is now `list`: navigations of its sessions'
/// browsers that wait for a card on a site it lists load at once.
pub(crate) fn list_changed(
    core: &Core,
    project: &crate::protocol::projects::ProjectId,
    list: &crate::protocol::netproxy::Allowlist,
) {
    let sessions = core.sessions().running(project);
    let waiting: Vec<(SessionId, String, watch::Sender<Option<bool>>)> = {
        let mut st = core.browser_state().lock();
        let mut waiting = Vec::new();
        for session in sessions {
            let Some(pages) = st.sessions.get_mut(&session) else {
                continue;
            };
            let listed: Vec<Asked> = pages
                .asks
                .keys()
                .filter(|(script, origin)| {
                    !script
                        && super::site_of(origin)
                            .is_some_and(|site| list.hosts.iter().any(|h| covers(h, &site)))
                })
                .cloned()
                .collect();
            // No answer is kept: the list decides each later navigation,
            // so a site taken off it asks again.
            for asked in listed {
                if let Some(tx) = pages.asks.remove(&asked) {
                    waiting.push((session.clone(), asked.1, tx));
                }
            }
        }
        waiting
    };
    for (session, origin, tx) in waiting {
        tx.send_replace(Some(true));
        audit(core, &session, (false, origin), true, NavigationBy::Person);
    }
}

/// Refuses at once, without a card, a page on this computer (`localhost`
/// or `127.0.0.1`) at a port that is not one of the session's servers: the
/// netproxy lets the browser reach only those, so the person's Allow could
/// not open it (owner 2026-12-08: a task asked about its own
/// `python3 -m http.server` page, then could not show it).
pub(super) fn unserved_local(core: &Core, session: &SessionId, url: &str) -> Result<()> {
    let origin = super::origin(url);
    let host = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .and_then(|rest| rest.rsplit_once(':').map(|(host, _)| host).or(Some(rest)));
    let local = host.is_some_and(|h| h.eq_ignore_ascii_case("localhost") || h == "127.0.0.1");
    // A session that ended hears that from the browser instead.
    let ended = core.sessions().find(session, |s| {
        matches!(
            s.status(),
            crate::protocol::agents::AgentStatus::Stopped
                | crate::protocol::agents::AgentStatus::Failed { .. }
        )
    });
    if !local || granted(core, session, &origin) || ended.unwrap_or(true) {
        return Ok(());
    }
    Err(ProtocolError::new(
        ErrorCode::Forbidden,
        format!(
            "{origin} is no server of yours: your browser reaches only the servers you start \
             with server_start. For an .html file you need no server: open_in_ui with its path \
             shows it to the person in Preview."
        ),
    ))
}

/// For a call of `session`'s script that would load `url` from an origin
/// the person has not answered for: the refusal it hears instead of a card
/// (the navigation itself is decided outside the call's task).
pub(super) fn refused_for_script(core: &Core, session: &SessionId, url: &str) -> Result<()> {
    if !crate::code::from_code(session) {
        return Ok(());
    }
    let origin = super::origin(url);
    if origin == "about:blank" || granted(core, session, &origin) || listed(core, session, &origin)
    {
        return Ok(());
    }
    let answered = core
        .browser_state()
        .lock()
        .sessions
        .get(session)
        .is_some_and(|pages| pages.answers.contains_key(&(false, origin.clone())));
    if answered || !crate::code::script_would_wait(session) {
        return Ok(());
    }
    Err(crate::code::needs_the_person())
}

/// Whether the session's agent may run a script on `page` of `origin`,
/// which the person typed into: asked once per origin and session.
pub(super) async fn script_allowed(
    core: &Core,
    session: &SessionId,
    page: &PageId,
    origin: String,
) -> bool {
    ask(core, session, page, origin, true).await
}

/// What an answer is for: a script (`true`) or a navigation, and the
/// origin. Scripts are answered apart from navigations.
pub(super) type Asked = (bool, String);

/// Asks the person once per session about `origin`, for a navigation or a
/// script, and waits for the answer.
async fn ask(
    core: &Core,
    session: &SessionId,
    page: &PageId,
    origin: String,
    script: bool,
) -> bool {
    let asked: Asked = (script, origin.clone());
    let (mut rx, first) = {
        let mut st = core.browser_state().lock();
        let Some(pages) = st.sessions.get_mut(session) else {
            return false;
        };
        // A page may ask before its `open` answered.
        pages.had.insert(page.clone());
        if let Some(answer) = pages.answers.get(&asked) {
            return *answer;
        }
        // A script's call puts no card and waits for none.
        if crate::code::script_would_wait(session) {
            return false;
        }
        match pages.asks.get(&asked) {
            Some(tx) => (tx.subscribe(), false),
            None => {
                let (tx, rx) = watch::channel(None);
                pages.asks.insert(asked.clone(), tx);
                (rx, true)
            }
        }
    };
    if first {
        core.emit(BrowserEvent::NavigationAsked {
            page: page.clone(),
            session: session.clone(),
            origin: origin.clone(),
            script,
        });
    }
    let waited = tokio::time::timeout(ASK_TIMEOUT, rx.wait_for(Option::is_some)).await;
    match waited {
        Ok(Ok(answer)) => answer.unwrap_or(false),
        // The session ended: its asks went with it.
        Ok(Err(_)) => false,
        // Not answered yet: the ask stays on the card, for the next try.
        Err(_) => false,
    }
}

/// The person's answer for the session of `page`, kept for the session.
pub(super) fn answer(
    core: &Core,
    page: &PageId,
    origin: String,
    allow: bool,
    script: bool,
) -> Result<()> {
    let asked: Asked = (script, origin.clone());
    let session = {
        let mut st = core.browser_state().lock();
        let (session, pages) = st
            .sessions
            .iter_mut()
            .find(|(_, p)| p.had.contains(page))
            .ok_or_else(|| page_not_found(page))?;
        let ask = pages.asks.remove(&asked).ok_or_else(|| {
            let what = if script { "script on" } else { "navigation to" };
            ProtocolError::new(ErrorCode::NotFound, format!("no {what} {origin} waits"))
        })?;
        pages.answers.insert(asked.clone(), allow);
        ask.send_replace(Some(allow));
        session.clone()
    };
    // One Allow is enough: the browser's door of the netproxy lets it reach
    // that exact host and port too, for this session's browser only.
    if let (true, false, Some(site)) = (allow, script, super::site_of(&origin)) {
        core.sessions().net_allow_browser(&session, site);
    }
    audit(core, &session, asked, allow, NavigationBy::Person);
    Ok(())
}

/// The person allowed `site` for `session`'s browser alone, from an
/// agent's request (`browser.allow_site`): its origins load without asking
/// again, and the browser's door of the netproxy reaches it.
pub(super) fn allow_site(core: &Core, session: &SessionId, site: AllowedHost) -> Result<()> {
    let checked = crate::netproxy::parse_host(&site.host)
        .map_err(|why| ProtocolError::new(ErrorCode::BadRequest, why))?;
    let local = checked == "localhost" || checked.ends_with(".localhost");
    if checked != site.host || site.port == Some(0) || local {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a site is a lowercase host name or a public address and a port",
        ));
    }
    let ended = core
        .sessions()
        .find(session, |s| s.info().status.is_ended())?;
    if ended {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the session has ended",
        ));
    }
    let host = if site.host.contains(':') {
        format!("[{}]", site.host)
    } else {
        site.host.clone()
    };
    let origins: Vec<String> = match site.port {
        None => vec![format!("https://{host}"), format!("http://{host}")],
        Some(443) => vec![format!("https://{host}")],
        Some(80) => vec![format!("http://{host}")],
        Some(port) => vec![
            format!("https://{host}:{port}"),
            format!("http://{host}:{port}"),
        ],
    };
    let waiting: Vec<watch::Sender<Option<bool>>> = {
        let mut st = core.browser_state().lock();
        let pages = st.sessions.entry(session.clone()).or_default();
        origins
            .iter()
            .filter_map(|origin| {
                let asked: Asked = (false, origin.clone());
                pages.answers.insert(asked.clone(), true);
                pages.asks.remove(&asked)
            })
            .collect()
    };
    for ask in waiting {
        ask.send_replace(Some(true));
    }
    core.sessions().net_allow_browser(session, site);
    for origin in origins {
        audit(core, session, (false, origin), true, NavigationBy::Person);
    }
    Ok(())
}

/// Whether the person's card for opening `origin` in `session`'s browser
/// still waits for an answer.
pub(super) fn waits(core: &Core, session: &SessionId, origin: &str) -> bool {
    let st = core.browser_state().lock();
    st.sessions
        .get(session)
        .is_some_and(|p| p.asks.contains_key(&(false, origin.to_owned())))
}

/// Ends the session's browser and refuses what its pages wait for.
pub(crate) fn session_ended(core: &Core, session: &SessionId) {
    let state = core.browser_state();
    let ended = {
        let mut st = state.lock();
        for page in st.recordings.live_of(session) {
            st.recordings.stop(&page);
        }
        st.sessions.remove(session)
    };
    state.browser.end(session);
    let Some(pages) = ended else {
        return;
    };
    for asked in pages.asks.keys() {
        audit(
            core,
            session,
            asked.clone(),
            false,
            NavigationBy::SessionEnded,
        );
    }
    if !pages.open.is_empty() {
        let closed = super::Pages::default();
        emit_pages(core, session, &closed);
    }
}

/// Whether `origin` is exactly `http://localhost:P` or `http://127.0.0.1:P`
/// for a port the session's netproxy is granted now.
fn granted(core: &Core, session: &SessionId, origin: &str) -> bool {
    let Some((host, port)) = origin
        .strip_prefix("http://")
        .and_then(|rest| rest.rsplit_once(':'))
    else {
        return false;
    };
    let loopback = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
    let port = Some(port)
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|p| p.parse::<u16>().ok());
    match port {
        Some(port) if loopback => crate::servers::granted_ports(core, session).contains(&port),
        _ => false,
    }
}

fn audit(core: &Core, session: &SessionId, asked: Asked, allowed: bool, by: NavigationBy) {
    let (script, origin) = asked;
    let Ok(project) = core.sessions().find(session, |s| s.info().project) else {
        return;
    };
    let event = AuditEvent::BrowserNavigation {
        origin,
        allowed,
        by,
        script,
    };
    crate::audit::record(core, &project, Some(session), event);
}
