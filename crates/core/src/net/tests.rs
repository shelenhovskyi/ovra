use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::fakes::{MemoryFs, MemoryProjects};
use crate::protocol::Request;

#[test]
fn urls_split_into_host_port_and_path() {
    let parts = |url: &str| split_url(url);
    assert_eq!(
        parts("http://localhost:5173/api?x=1"),
        Some(("localhost".into(), 5173, "/api?x=1".into()))
    );
    assert_eq!(
        parts("https://user:pw@example.com"),
        Some(("example.com".into(), 443, "/".into()))
    );
    assert_eq!(
        parts("http://[::1]:8080/a"),
        Some(("[::1]".into(), 8080, "/a".into()))
    );
    assert_eq!(
        parts("http://a.com?x=1"),
        Some(("a.com".into(), 80, "/?x=1".into()))
    );
    assert_eq!(parts("data:text/plain,hi"), None);
    assert_eq!(parts("blob:http://a.com/x"), None);
}

fn record(host: &str, status: Option<u16>) -> NetRecord {
    NetRecord {
        method: Some("GET".into()),
        host: host.into(),
        port: 80,
        path: Some("/".into()),
        status,
        ..NetRecord::default()
    }
}

#[tokio::test]
async fn a_projects_requests_are_read_in_order_and_go_on_from_since() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .build();
    let added = core
        .handle(
            serde_json::from_value(
                json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
            )
            .expect("request"),
        )
        .await
        .expect("added");
    let Response::Projects(crate::protocol::projects::ProjectsResponse::Project(p)) = added else {
        panic!("not a project: {added:?}");
    };
    let (s1, s2) = (SessionId("s1".into()), SessionId("s2".into()));
    core.net().record(&p.id, &s1, record("a.test", Some(200)));
    core.net().record(&p.id, &s2, record("b.test", Some(500)));
    core.net()
        .record(&ProjectId("other".into()), &s1, record("c.test", None));

    let read = |since: Option<u64>| {
        let request: Request = serde_json::from_value(
            json!({"method": "net.requests", "params": {"project": p.id, "since": since}}),
        )
        .expect("request");
        request
    };
    let Response::Net(NetResponse::Page(page)) = core.handle(read(None)).await.expect("page")
    else {
        panic!("not a page");
    };
    let hosts: Vec<&str> = page.requests.iter().map(|r| r.host.as_str()).collect();
    assert_eq!(hosts, ["a.test", "b.test"]);
    assert_eq!(page.next, 2);
    core.net().record(&p.id, &s1, record("d.test", Some(204)));
    let Response::Net(NetResponse::Page(page)) = core.handle(read(Some(2))).await.expect("page")
    else {
        panic!("not a page");
    };
    assert_eq!(page.requests.iter().map(|r| r.id).collect::<Vec<_>>(), [4]);
}

#[test]
fn a_session_keeps_its_latest_requests() {
    let net = Net::default();
    let (p, s) = (ProjectId("p".into()), SessionId("s".into()));
    for _ in 0..PER_SESSION + 5 {
        net.record(&p, &s, record("a.test", Some(200)));
    }
    let owners = Owners::all_of(&p);
    let page = net.page(&owners, Some(0));
    assert_eq!(page.requests.len(), PER_SESSION);
    assert_eq!(page.requests[0].id, 6);
    assert_eq!(net.page(&owners, None).requests.len(), LAST);
}

#[test]
fn a_netproxys_reporter_hands_passed_requests_and_refusals_to_the_core() {
    let core = Core::new("test");
    let (p, s) = (ProjectId("p".into()), SessionId("s".into()));
    let reporter = crate::services::NetReporter::new(p.clone(), s.clone(), core.sink())
        .with_core(crate::net::link(Some(core.downgrade())));
    reporter.passed(record("a.test", Some(200)));
    reporter.refused("evil.example:443", "not on the list");
    let page = core.net().page(&Owners::all_of(&p), Some(0));
    let rows: Vec<(&str, u16, Option<&str>)> = page
        .requests
        .iter()
        .map(|r| (r.host.as_str(), r.port, r.error.as_deref()))
        .collect();
    assert_eq!(
        rows,
        [
            ("a.test", 80, None),
            ("evil.example", 443, Some("not on the list"))
        ]
    );
}

#[test]
fn a_reporter_whose_core_is_gone_still_tells_the_front_ends() {
    let core = Core::new("test");
    let mut events = core.subscribe();
    let (p, s) = (ProjectId("p".into()), SessionId("s".into()));
    let reporter = crate::services::NetReporter::new(p.clone(), s.clone(), core.sink())
        .with_core(crate::net::link(Some(core.downgrade())));
    drop(core);
    reporter.passed(record("a.test", Some(200)));
    reporter.secret_used("TOKEN", "a.test");
    reporter.refused("evil.example:443", "not on the list");
    let refused = std::iter::from_fn(|| events.try_recv().ok())
        .filter(|e| matches!(e, crate::protocol::Event::Netproxy(_)))
        .count();
    assert_eq!(refused, 1);
}

#[test]
fn past_the_total_the_session_written_to_longest_ago_goes_whole() {
    let net = Net::default();
    let p = ProjectId("p".into());
    for session in ["old", "mid", "new"] {
        for _ in 0..PER_SESSION {
            net.record(&p, &SessionId(session.into()), record("a.test", Some(200)));
        }
    }
    let page = net.page(&Owners::all_of(&p), Some(0));
    let sessions: std::collections::BTreeSet<&str> =
        page.requests.iter().map(|r| r.session.0.as_str()).collect();
    assert_eq!(sessions.into_iter().collect::<Vec<_>>(), ["mid", "new"]);
}

#[test]
fn an_ended_sessions_requests_go_an_hour_later_unless_it_works_again() {
    let core = Core::new("test");
    let net = core.net();
    let p = ProjectId("p".into());
    let (done, back) = (SessionId("done".into()), SessionId("back".into()));
    for s in [&done, &back] {
        net.record(&p, s, record("a.test", Some(200)));
        net.session_ended(&core, s);
    }
    net.session_working(&back);
    let owners = Owners::all_of(&p);
    assert_eq!(net.page(&owners, Some(0)).requests.len(), 2);
    let hour_later = crate::agents::now_ms() + KEPT_AFTER_END_MS + 1;
    net.lock().forget_ended(hour_later);
    let left: Vec<_> = net
        .page(&owners, Some(0))
        .requests
        .into_iter()
        .map(|r| r.session.0)
        .collect();
    assert_eq!(left, ["back"]);
}
