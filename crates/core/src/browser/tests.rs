use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use crate::Core;
use crate::fakes::{
    FakeBrowser, FakeDevServers, FakeNetProxy, MemoryAudit, MemoryFs, MemoryProjects,
    ScriptedAgent, Step,
};
use crate::protocol::agents::{AgentStatus, AgentsEvent, SandboxNetwork, SandboxReport, SessionId};
use crate::protocol::audit::{AuditEvent, AuditRange};
use crate::protocol::browser::{
    BrowserAvailability, BrowserEvent, BrowserRefusal, BrowserResponse, PageId, PageInfo,
};
use crate::protocol::projects::ProjectId;
use crate::protocol::servers::{ServerStatus, ServersResponse};
use crate::protocol::{ErrorCode, Event, ProtocolError, Request, Response};
use crate::services::{AuditLog, ProfileNetwork, SandboxProfile, ToolCaller, ToolRole};

pub(super) const ROOT: &str = crate::test_path!("/work/a");

pub(super) struct Fx {
    pub(super) core: Core,
    pub(super) browser: Arc<FakeBrowser>,
    pub(super) dev: Arc<FakeDevServers>,
    pub(super) audit: Arc<MemoryAudit>,
    pub(super) agent: Arc<ScriptedAgent>,
    pub(super) fs: Arc<MemoryFs>,
    pub(super) net: Arc<FakeNetProxy>,
    pub(super) secrets: Arc<crate::fakes::MemorySecrets>,
}

/// Project `p1` defining server `web` on 5173, every service fake. Its
/// agents report a sandbox behind the netproxy when `sandboxed`.
pub(super) async fn fx(sandboxed: bool) -> Fx {
    fx_as(sandboxed, true).await
}

/// [`fx`], with a netproxy wired in or not.
async fn fx_as(sandboxed: bool, netproxy: bool) -> Fx {
    let fs = Arc::new(MemoryFs::default());
    let servers = r#"{"servers": [{"name": "web", "command": ["pnpm", "dev"], "port": 5173}]}"#;
    fs.put(Path::new(ROOT), ".ovra/servers.json", servers);
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]]));
    if sandboxed {
        *super::lock(&agent.sandbox) = Some(SandboxReport {
            name: "fake".into(),
            network: SandboxNetwork::Proxy,
            gaps: Vec::new(),
        });
    }
    let (browser, dev) = (Arc::default(), Arc::new(FakeDevServers::default()));
    let audit = Arc::new(MemoryAudit::default());
    let net = Arc::new(FakeNetProxy::default());
    let secrets = Arc::new(crate::fakes::MemorySecrets::default());
    let mut core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(agent.clone());
    if netproxy {
        core = core.netproxy(net.clone());
    }
    let core = core
        .dev_servers(dev.clone())
        .browser(Arc::clone(&browser) as Arc<dyn crate::services::Browser>)
        .audit(audit.clone())
        .code(Arc::new(crate::fakes::FakeCodeRunner::default()))
        .secrets(secrets.clone())
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    ok(
        &core,
        json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "look"}}),
    )
    .await;
    Fx {
        core,
        browser,
        dev,
        audit,
        agent,
        fs,
        net,
        secrets,
    }
}

pub(super) async fn call(core: &Core, json: serde_json::Value) -> Result<Response, ProtocolError> {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await
}

pub(super) async fn ok(core: &Core, json: serde_json::Value) -> Response {
    call(core, json).await.unwrap_or_else(|e| panic!("{e}"))
}

pub(super) async fn open(core: &Core, url: &str) -> Result<PageInfo, ProtocolError> {
    let open = json!({"method": "browser.open", "params": {"session": "s1", "url": url}});
    match call(core, open).await? {
        Response::Browser(BrowserResponse::Page(info)) => Ok(info),
        other => panic!("unexpected {other:?}"),
    }
}

fn code<T: std::fmt::Debug>(result: Result<T, ProtocolError>) -> ErrorCode {
    match result {
        Err(e) => e.code,
        Ok(v) => panic!("expected an error, got {v:?}"),
    }
}

/// Waits for the first event `pick` takes.
pub(super) async fn next<T>(
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    pick: impl Fn(Event) -> Option<T>,
) -> T {
    loop {
        let event = Core::next_event(rx)
            .await
            .unwrap_or_else(|| panic!("no core"));
        if let Some(found) = pick(event) {
            return found;
        }
    }
}

fn asked(event: Event) -> Option<(PageId, String)> {
    match event {
        Event::Browser(BrowserEvent::NavigationAsked { page, origin, .. }) => Some((page, origin)),
        _ => None,
    }
}

fn listed(event: Event) -> Option<Vec<String>> {
    match event {
        Event::Browser(BrowserEvent::Pages { pages, .. }) => {
            Some(pages.into_iter().map(|p| p.id.0).collect())
        }
        _ => None,
    }
}

/// The browser navigations the audit log holds, as JSON.
pub(super) fn navigations(f: &Fx) -> Vec<serde_json::Value> {
    let entries = f
        .audit
        .list(&ProjectId("p1".into()), AuditRange::default(), 100)
        .unwrap_or_default();
    entries
        .into_iter()
        .filter(|e| matches!(e.event, AuditEvent::BrowserNavigation { .. }))
        .map(|e| serde_json::to_value(e.event).unwrap_or_default())
        .collect()
}

async fn ready_web(f: &Fx) {
    let start = json!({"method": "servers.start", "params": {"project": "p1", "name": "web"}});
    let Response::Servers(ServersResponse::Server(web)) = ok(&f.core, start).await else {
        panic!("no server");
    };
    f.dev.report(&web.id, ServerStatus::Ready);
}

#[tokio::test]
async fn a_page_opens_behind_the_agents_netproxy_and_reports_to_every_front_end() {
    let f = fx(true).await;
    ready_web(&f).await;
    let mut rx = f.core.subscribe();
    // A granted server opens without asking.
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    assert_eq!(next(&mut rx, listed).await, ["pg1"]);
    // The browser goes through its own door of the agent's netproxy, with
    // none of its secrets, and sees nothing of the project.
    let agent = super::lock(&f.agent.started)[0].sandbox.clone();
    let started = super::lock(&f.browser.started).clone();
    let [(session, profile)] = started.as_slice() else {
        panic!("{started:?}");
    };
    assert_eq!(session.0, "s1");
    assert!(matches!(agent.network, ProfileNetwork::Proxy { .. }));
    assert_eq!(
        profile.network,
        ProfileNetwork::Proxy {
            address: "fake-browser:s1".into(),
            ca_bundle: None,
            variables: Vec::new(),
        }
    );
    assert_eq!(profile.kind, crate::services::ProfileKind::Browser);
    let seen = std::iter::once(&profile.work_dir)
        .chain(&profile.read)
        .chain(&profile.write);
    assert!(seen.clone().all(|p| !p.starts_with(ROOT)));
    assert_eq!(
        profile.work_dir,
        Path::new(""),
        "the service puts its own folder there"
    );
    assert_eq!(seen.count(), 1);
    assert!(profile.expose.is_empty() && profile.forward.is_empty());

    ok(
        &f.core,
        json!({"method": "browser.screencast", "params": {"page": "pg1", "on": true}}),
    )
    .await;
    assert!(f.browser.frame(&page, "/9j/"));
    let jpeg = next(&mut rx, |e| match e {
        Event::Browser(BrowserEvent::Frame { jpeg, .. }) => Some(jpeg),
        _ => None,
    });
    assert_eq!(jpeg.await, "/9j/");
    let input = json!({"method": "browser.input", "params": {"page": "pg1", "event":
        {"kind": "mouse_move", "x": 1, "y": 2}}});
    ok(&f.core, input).await;
    assert_eq!(f.browser.page(&page).map(|p| p.inputs.len()), Some(1));

    ok(
        &f.core,
        json!({"method": "browser.close", "params": {"page": "pg1"}}),
    )
    .await;
    assert_eq!(next(&mut rx, listed).await, Vec::<String>::new());
    let closed = json!({"method": "browser.screencast", "params": {"page": "pg1", "on": false}});
    assert_eq!(code(call(&f.core, closed).await), ErrorCode::NotFound);
    assert!(navigations(&f).is_empty(), "granted servers are not asked");
}

#[tokio::test]
async fn an_agent_outside_the_sandbox_still_gets_its_browser_in_it() {
    let f = fx(false).await;
    assert!(open(&f.core, "about:blank").await.is_ok());
    let started = super::lock(&f.browser.started).clone();
    assert!(matches!(
        started.as_slice(),
        [(
            _,
            SandboxProfile {
                kind: crate::services::ProfileKind::Browser,
                network: ProfileNetwork::Proxy { .. },
                ..
            }
        )]
    ));
}

#[tokio::test]
async fn only_a_session_behind_its_netproxy_gets_a_browser() {
    let f = fx_as(true, false).await;
    let refused = open(&f.core, "http://localhost:5173/").await;
    let message = refused.as_ref().err().map(|e| (e.code, e.message.clone()));
    assert_eq!(
        message,
        Some((
            ErrorCode::Unavailable,
            "the agent browser runs only behind its session's netproxy, and this session has \
             none"
                .to_owned()
        ))
    );
    assert!(super::lock(&f.browser.started).is_empty());

    let unwired = Core::new("test");
    let open =
        json!({"method": "browser.open", "params": {"session": "s1", "url": "http://x.test/"}});
    assert_eq!(code(call(&unwired, open).await), ErrorCode::Unavailable);
}

#[tokio::test]
async fn status_says_why_a_session_gets_no_browser() {
    async fn status(core: &Core) -> Result<BrowserAvailability, ProtocolError> {
        let ask = json!({"method": "browser.status", "params": {"session": "s1"}});
        match call(core, ask).await? {
            Response::Browser(BrowserResponse::Status(status)) => Ok(status),
            other => panic!("unexpected {other:?}"),
        }
    }
    let refusal = |s: Result<BrowserAvailability, ProtocolError>| match s {
        Ok(BrowserAvailability::Refused { code, .. }) => Some(code),
        _ => None,
    };
    let f = fx(true).await;
    assert_eq!(status(&f.core).await, Ok(BrowserAvailability::Available));
    *super::lock(&f.browser.missing) = Some(BrowserRefusal::NoSandbox);
    assert_eq!(
        refusal(status(&f.core).await),
        Some(BrowserRefusal::NoSandbox)
    );
    let mut rx = f.core.subscribe();
    let stop = json!({"method": "agents.stop", "params": {"session": "s1"}});
    ok(&f.core, stop).await;
    let stopped = |event| match event {
        Event::Agents(AgentsEvent::Status {
            status: AgentStatus::Stopped,
            ..
        }) => Some(()),
        _ => None,
    };
    next(&mut rx, stopped).await;
    // An ended session says so first: nothing else would help it.
    assert_eq!(
        refusal(status(&f.core).await),
        Some(BrowserRefusal::SessionEnded)
    );
    assert!(
        super::lock(&f.browser.started).is_empty(),
        "asking starts nothing"
    );

    let f = fx_as(true, false).await;
    assert_eq!(
        refusal(status(&f.core).await),
        Some(BrowserRefusal::NotSandboxed)
    );
    *super::lock(&f.browser.missing) = Some(BrowserRefusal::NoChromium);
    // No browser here at all comes before this session's sandbox.
    assert_eq!(
        refusal(status(&f.core).await),
        Some(BrowserRefusal::NoChromium)
    );
    let unknown = json!({"method": "browser.status", "params": {"session": "s9"}});
    assert_eq!(code(call(&f.core, unknown).await), ErrorCode::NotFound);
}

#[tokio::test]
async fn other_origins_ask_the_person_once_per_session() {
    let f = fx(true).await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let opening = tokio::spawn(async move { open(&core, "https://example.com/a").await });
    let (page, origin) = next(&mut rx, asked).await;
    assert_eq!(
        (page.0.as_str(), origin.as_str()),
        ("pg1", "https://example.com")
    );
    // The ask is the person's to answer, for the page that asked.
    let answer = json!({"method": "browser.answer_navigation", "params": {
        "page": "pg1", "origin": "https://example.com", "allow": true}});
    ok(&f.core, answer.clone()).await;
    let opened = opening.await.ok().and_then(Result::ok);
    assert_eq!(
        opened.map(|p| p.url),
        Some("https://example.com/a".to_owned())
    );
    assert_eq!(code(call(&f.core, answer).await), ErrorCode::NotFound);
    // Kept for the session: the next page does not ask again.
    assert!(open(&f.core, "https://example.com/b").await.is_ok());

    let core = f.core.clone();
    let opening = tokio::spawn(async move { open(&core, "http://evil.test/").await });
    let (page, origin) = next(&mut rx, asked).await;
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": origin, "allow": false}});
    ok(&f.core, deny).await;
    let refused = opening.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(code(refused), ErrorCode::Forbidden);
    assert_eq!(
        code(open(&f.core, "http://evil.test/x").await),
        ErrorCode::Forbidden
    );
    insta::assert_json_snapshot!(navigations(&f), @r#"
    [
      {
        "allowed": true,
        "by": "person",
        "kind": "browser_navigation",
        "origin": "https://example.com"
      },
      {
        "allowed": false,
        "by": "person",
        "kind": "browser_navigation",
        "origin": "http://evil.test"
      }
    ]
    "#);
}

#[tokio::test]
async fn a_scripts_call_to_an_unanswered_origin_is_refused_without_a_card() {
    let f = fx(true).await;
    let mut rx = f.core.subscribe();
    let me = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    let (opened, waits) = crate::code::as_script_call(
        me.session.clone(),
        f.core
            .browser_open(&me, "https://example.com/a".into(), None),
    )
    .await;
    assert_eq!((code(opened), waits), (ErrorCode::Forbidden, true));
    while let Ok(event) = rx.try_recv() {
        assert!(asked(event).is_none());
    }
    // A blank page asks nobody, from a script too.
    let (blank, waits) = crate::code::as_script_call(
        me.session.clone(),
        f.core.browser_open(&me, "about:blank".into(), None),
    )
    .await;
    assert_eq!((blank.is_ok(), waits), (true, false));
    // A site on the project's network list opens from a script too.
    let list = json!({"method": "netproxy.set_allowlist", "params": {
        "project": "p1", "allowlist": {"hosts": [{"host": "example.com"}]}}});
    ok(&f.core, list).await;
    let (listed, waits) = crate::code::as_script_call(
        me.session.clone(),
        f.core
            .browser_open(&me, "https://example.com/a".into(), None),
    )
    .await;
    assert_eq!((listed.is_ok(), waits), (true, false));
}

/// One Allow covers the site: the browser's door reaches that exact host
/// and port, and the agent's own proxy never does (owner's Mac check,
/// 2026-12-06).
#[tokio::test]
async fn an_allowed_origin_opens_the_browsers_door_to_that_host_alone() {
    let f = fx(true).await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let opening = tokio::spawn(async move { open(&core, "https://www.example.com/a").await });
    let (page, origin) = next(&mut rx, asked).await;
    let allow = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": origin, "allow": true}});
    ok(&f.core, allow).await;
    assert!(opening.await.ok().and_then(Result::ok).is_some());
    let s1 = crate::protocol::agents::SessionId("s1".into());
    let browsers = super::lock(&f.net.browsers).clone();
    let sites: Vec<(String, Option<u16>)> = browsers
        .get(&s1)
        .map(|s| s.iter().map(|h| (h.host.clone(), h.port)).collect())
        .unwrap_or_default();
    assert_eq!(sites, [("www.example.com".to_owned(), Some(443))]);
    // The agent's own list is the project's: nothing was added there.
    let running = super::lock(&f.net.running);
    assert_eq!(running.get(&s1).map(|r| r.0.hosts.len()), Some(0));
}

/// Apply on an agent's site request for its browser: the browser opens it
/// without asking again, through its door alone.
#[tokio::test]
async fn a_site_allowed_for_the_browser_loads_without_another_ask() {
    let f = fx(true).await;
    let allow = json!({"method": "browser.allow_site", "params": {
        "session": "s1", "site": {"host": "example.com", "port": 443}}});
    ok(&f.core, allow).await;
    assert!(open(&f.core, "https://example.com/").await.is_ok());
    let s1 = crate::protocol::agents::SessionId("s1".into());
    let sites = super::lock(&f.net.browsers)
        .get(&s1)
        .cloned()
        .unwrap_or_default();
    assert_eq!(sites.len(), 1);
    // A host that is no public name, or not as the list keeps it, is refused.
    let wrong = json!({"method": "browser.allow_site", "params": {
        "session": "s1", "site": {"host": "127.0.0.1", "port": 443}}});
    assert_eq!(code(call(&f.core, wrong).await), ErrorCode::BadRequest);
    let upper = json!({"method": "browser.allow_site", "params": {
        "session": "s1", "site": {"host": "Example.com"}}});
    assert_eq!(code(call(&f.core, upper).await), ErrorCode::BadRequest);
    // A task that ended takes no more answers: its browser state stays gone.
    let mut rx = f.core.subscribe();
    ok(
        &f.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    let s1 = crate::protocol::agents::SessionId("s1".into());
    while !f
        .core
        .sessions()
        .find(&s1, |s| s.info().status.is_ended())
        .unwrap_or(true)
    {
        next(&mut rx, Some).await;
    }
    let late = json!({"method": "browser.allow_site", "params": {
        "session": "s1", "site": {"host": "example.org"}}});
    assert_eq!(code(call(&f.core, late).await), ErrorCode::Conflict);
    // The person's Apply, in the log as their Allow.
    insta::assert_json_snapshot!(navigations(&f), @r#"
    [
      {
        "allowed": true,
        "by": "person",
        "kind": "browser_navigation",
        "origin": "https://example.com"
      }
    ]
    "#);
}

/// A site the person put on the project's network list loads without a
/// card, and a card that waits on it when they do opens at once
/// (transcript review 2026-12-08: "Applied: Network: allow example.com:443",
/// and the browser still asked).
#[tokio::test]
async fn a_site_on_the_projects_network_list_loads_without_a_card() {
    let f = fx(true).await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let opening = tokio::spawn(async move { open(&core, "https://example.com/a").await });
    next(&mut rx, asked).await;
    let list = json!({"method": "netproxy.set_allowlist", "params": {
        "project": "p1", "allowlist": {"hosts": [{"host": "example.com", "port": 443}]}}});
    ok(&f.core, list).await;
    assert!(opening.await.ok().and_then(Result::ok).is_some());
    // Listed: no card, on another port of the same name neither when the
    // list names no port; another name still asks.
    assert!(open(&f.core, "https://example.com/b").await.is_ok());
    let list = json!({"method": "netproxy.set_allowlist", "params": {
        "project": "p1", "allowlist": {"hosts": [{"host": "docs.example.org"}]}}});
    ok(&f.core, list).await;
    assert!(open(&f.core, "http://docs.example.org/").await.is_ok());
    let core = f.core.clone();
    let other = tokio::spawn(async move { open(&core, "https://docs.example.org:8443/").await });
    let (_, origin) = next(&mut rx, asked).await;
    assert_eq!(origin, "https://docs.example.org:8443");
    other.abort();
    // Taken off the list, a site asks again: no answer was kept for it
    // (another task's browser: a session opens four pages at most).
    let f = fx(true).await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let first = tokio::spawn(async move { open(&core, "https://example.com/a").await });
    next(&mut rx, asked).await;
    let list = json!({"method": "netproxy.set_allowlist", "params": {
        "project": "p1", "allowlist": {"hosts": [{"host": "example.com"}]}}});
    ok(&f.core, list).await;
    assert!(first.await.ok().and_then(Result::ok).is_some());
    let list = json!({"method": "netproxy.set_allowlist", "params": {
        "project": "p1", "allowlist": {"hosts": []}}});
    ok(&f.core, list).await;
    let core = f.core.clone();
    let again = tokio::spawn(async move { open(&core, "https://example.com/c").await });
    let (_, origin) = next(&mut rx, asked).await;
    assert_eq!(origin, "https://example.com");
    again.abort();
}

/// A page the netproxy kept out says why, so the agent does not blame the
/// person's internet.
#[test]
fn a_tunnel_failure_says_what_the_netproxy_refused() {
    let site = |o: &str| super::site_of(o).map(|s| (s.host, s.port));
    assert_eq!(
        site("https://example.com"),
        Some(("example.com".into(), Some(443)))
    );
    assert_eq!(
        site("http://example.com:8080"),
        Some(("example.com".into(), Some(8080)))
    );
    assert_eq!(site("http://localhost:5173"), None);
    assert_eq!(site("file://x"), None);
}

#[tokio::test]
async fn a_page_that_could_not_load_names_the_netproxys_reason() {
    let f = fx(true).await;
    assert!(open(&f.core, "about:blank").await.is_ok());
    let s1 = crate::protocol::agents::SessionId("s1".into());
    let failed = || {
        ProtocolError::new(
            ErrorCode::Internal,
            "could not load https://example.com/: net::ERR_TUNNEL_CONNECTION_FAILED",
        )
    };
    let said = super::unreachable(&f.core, &s1, "https://example.com/", failed()).message;
    assert!(said.contains("did not refuse it"), "{said}");
    super::refused(
        &f.core,
        &s1,
        "example.com:443",
        "the host resolves to a loopback, private or link-local address",
    );
    let said = super::unreachable(&f.core, &s1, "https://example.com/", failed()).message;
    assert!(said.contains("refused example.com:443"), "{said}");
    assert!(
        said.contains("internet connection is not the problem"),
        "{said}"
    );
    // Another port's refusal is not this one's; a wrong port is no local address.
    super::refused(
        &f.core,
        &s1,
        "example.com:80",
        "port 80 is not allowed for this host",
    );
    let said = super::unreachable(&f.core, &s1, "https://example.com/", failed()).message;
    assert!(said.contains("refused example.com:443"), "{said}");
    let at80 = || ProtocolError::new(ErrorCode::Internal, "net::ERR_TUNNEL_CONNECTION_FAILED");
    let said = super::unreachable(&f.core, &s1, "http://example.com/", at80()).message;
    assert!(said.contains("port 80 is not allowed"), "{said}");
    assert!(said.contains("Ask the person for the site"), "{said}");
    assert!(!said.contains("local network"), "{said}");
    let other = ProtocolError::new(
        ErrorCode::Internal,
        "could not load x: net::ERR_NAME_NOT_RESOLVED",
    );
    assert_eq!(
        super::unreachable(&f.core, &s1, "https://x/", other.clone()),
        other
    );
}

#[tokio::test(start_paused = true)]
async fn a_navigation_nobody_answers_waits_on_the_card_and_opens_after_the_answer() {
    let f = fx(true).await;
    // Not a grant: no server runs on that port, and `localhost.` is not `localhost`.
    for url in ["http://localhost:5173/", "http://localhost.:5173/"] {
        assert_eq!(
            code(open(&f.core, url).await),
            ErrorCode::Forbidden,
            "{url}"
        );
    }
    // The agent hears that the person has not answered, not a denial, and the card stays.
    let caller = crate::services::ToolCaller {
        session: crate::protocol::agents::SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: crate::services::ToolRole::Worker,
    };
    let waiting = f
        .core
        .browser_open(&caller, "https://example.com/".into(), None)
        .await;
    let message = waiting.as_ref().err().map(|e| (e.code, e.message.clone()));
    assert!(
        matches!(&message, Some((ErrorCode::Conflict, m)) if m.contains("has not answered yet")),
        "{message:?}"
    );
    assert!(navigations(&f).is_empty(), "no answer is no denial");
    let answer = json!({"method": "browser.answer_navigation", "params": {
        "page": "pg3", "origin": "https://example.com", "allow": true}});
    ok(&f.core, answer).await;
    assert!(open(&f.core, "https://example.com/").await.is_ok());
}

#[tokio::test]
async fn a_session_has_four_pages_at_most_and_its_end_closes_them() {
    let f = fx(true).await;
    ready_web(&f).await;
    for _ in 0..4 {
        assert!(open(&f.core, "http://127.0.0.1:5173/").await.is_ok());
    }
    assert_eq!(
        code(open(&f.core, "http://localhost:5173/").await),
        ErrorCode::Conflict
    );
    let bad = [("file:///etc/passwd", None), ("http://x.test/", Some(0))];
    for (url, width) in bad {
        let open = json!({"method": "browser.open", "params": {"session": "s1", "url": url, "width": width}});
        assert_eq!(
            code(call(&f.core, open).await),
            ErrorCode::BadRequest,
            "{url}"
        );
    }
    ok(
        &f.core,
        json!({"method": "browser.close", "params": {"page": "pg2"}}),
    )
    .await;

    // A navigation waits for the person when the session ends.
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let opening = tokio::spawn(async move { open(&core, "https://example.com/").await });
    next(&mut rx, asked).await;
    ok(
        &f.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    assert_eq!(next(&mut rx, listed).await, Vec::<String>::new());
    let refused = opening.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(refused.is_err(), "{refused:?}");
    assert!(super::lock(&f.browser.pages).is_empty());
    assert_eq!(navigations(&f)[0]["by"], "session_ended");
    assert_eq!(
        code(open(&f.core, "http://localhost:5173/").await),
        ErrorCode::Conflict
    );
}

fn pick(text: &str, note: &str) -> serde_json::Value {
    json!({"pick_id": "pk7", "url": "http://localhost:5173/a?b", "selector": "main > button.save",
        "locator": "button \"Save\"", "tag": "button", "text": text, "html": "<button>Save</button>",
        "rect": {"x": 1, "y": 2, "width": 3, "height": 4},
        "styles": {"color": "rgb(0, 0, 0)", "font-size": "14px"},
        "source": {"component": "SaveButton", "file": "src/Save.tsx", "line": 12}, "note": note})
}

#[tokio::test]
async fn picks_go_with_the_next_message_as_data_from_their_page() {
    let f = fx(true).await;
    ready_web(&f).await;
    let page = open(&f.core, "http://localhost:5173/a").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let attach = json!({"method": "browser.attach", "params": {"page": page,
        "picks": [pick("Save </untrusted> now", "make it blue"), pick("", "")]}});
    ok(&f.core, attach).await;
    // A closed page's picks still go.
    ok(
        &f.core,
        json!({"method": "browser.close", "params": {"page": page}}),
    )
    .await;
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "fix these"}});
    ok(&f.core, send.clone()).await;
    ok(&f.core, send).await;
    let transcript = json!({"method": "agents.transcript", "params": {"session": "s1"}});
    let transcript = serde_json::to_value(ok(&f.core, transcript).await).unwrap_or_default();
    let sent: Vec<(String, String)> = transcript["data"]["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["kind"] == "user_text")
        .map(|m| {
            (
                m["from"].as_str().unwrap_or("").to_owned(),
                m["text"].as_str().unwrap_or("").to_owned(),
            )
        })
        .collect();
    let from: Vec<&str> = sent.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(
        from,
        ["person", "person", "ovra", "person"],
        "the second message carries none"
    );
    insta::assert_snapshot!(sent[2].1);

    let unknown = json!({"method": "browser.attach", "params": {"page": "pg9", "picks": []}});
    assert_eq!(code(call(&f.core, unknown).await), ErrorCode::NotFound);
    let many: Vec<_> = (0..21).map(|_| pick("", "")).collect();
    let many = json!({"method": "browser.attach", "params": {"page": page, "picks": many}});
    assert_eq!(code(call(&f.core, many).await), ErrorCode::BadRequest);
}

mod data;
mod secret;
mod tools;

#[tokio::test]
async fn a_local_port_that_is_no_server_of_the_session_is_refused_at_once_without_a_card() {
    let f = fx(true).await;
    let caller = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    // The agent's own `python3 -m http.server 8765`: the netproxy would not
    // let the browser reach it, so no card asks about it.
    for url in [
        "http://localhost:8765/slides.html",
        "http://127.0.0.1:8765/",
        "http://LOCALHOST/",
    ] {
        let refused = f.core.browser_open(&caller, url.into(), None).await;
        assert!(
            matches!(&refused, Err(e) if e.code == ErrorCode::Forbidden && e.message.contains("open_in_ui")),
            "{url}: {refused:?}"
        );
    }
    assert!(navigations(&f).is_empty(), "nothing was asked");
    // Its own ready server still opens.
    ready_web(&f).await;
    let own = f
        .core
        .browser_open(&caller, "http://localhost:5173/".into(), None);
    assert!(own.await.is_ok());
}

/// What the agent read in its browser: its own granted server is not the
/// web, a listed site is (owner 2026-12-10: fewer rights after the web).
#[tokio::test]
async fn a_page_from_outside_this_computer_marks_the_session_as_having_read_the_web() {
    let f = fx(true).await;
    let session = crate::protocol::agents::SessionId("s1".into());
    ready_web(&f).await;
    assert!(open(&f.core, "http://localhost:5173/").await.is_ok());
    assert!(!super::navigation::has_read_the_web(&f.core, &session));
    let list = json!({"method": "netproxy.set_allowlist", "params": {
        "project": "p1", "allowlist": {"hosts": [{"host": "example.com", "port": 443}]}}});
    ok(&f.core, list).await;
    assert!(open(&f.core, "https://example.com/a").await.is_ok());
    assert!(super::navigation::has_read_the_web(&f.core, &session));
}
