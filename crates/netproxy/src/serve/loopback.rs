//! The loopback rule (`docs/specs/servers-and-browser.md`, "The netproxy
//! rule"): exactly `localhost:P` or `127.0.0.1:P` reaches the pod of a
//! managed server the core granted on `P`, through the grant's dial, never
//! a host port. Plain HTTP only, one request per connection except a
//! WebSocket upgrade; `Host` must name the target and `Origin`, if any, a
//! granted server. No secret is ever added here.

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::time::Instant;

use ovra_core::services::LoopbackGrant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tokio::time::timeout;

use super::{
    DIAL_TIMEOUT, HEAD_TIMEOUT, IDLE_TIMEOUT, Request, SessionNet, Tally, one_request, read_head,
    record, relay, relay_one_way, respond,
};
use crate::dial::Stream;

/// One session's grants by port.
pub(crate) type Grants = BTreeMap<u16, LoopbackGrant>;

/// The grants of one `NetProxy::grant` call; a later one for the same port
/// wins.
pub(crate) fn grants(list: Vec<LoopbackGrant>) -> Grants {
    list.into_iter().map(|g| (g.port, g)).collect()
}

/// The port of exactly `localhost[:P]` (any case) or `127.0.0.1[:P]`, 80
/// without one. Nothing else counts: no trailing dot, no other spelling.
pub(super) fn authority(text: &str) -> Option<u16> {
    let (host, port) = match text.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (text, None),
    };
    if !host.eq_ignore_ascii_case("localhost") && host != "127.0.0.1" {
        return None;
    }
    match port {
        None => Some(80),
        Some(p) if (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()) => {
            p.parse::<u16>().ok().filter(|p| *p != 0)
        }
        Some(_) => None,
    }
}

/// The rest of an `OVRA-LOCAL <P>\r\n` line: the port and what follows.
pub(super) fn preamble(after: &[u8]) -> Option<(u16, &[u8])> {
    let end = after.windows(2).position(|w| w == b"\r\n")?;
    let digits = std::str::from_utf8(&after[..end]).ok()?;
    if !(1..=5).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = digits.parse::<u16>().ok().filter(|p| *p != 0)?;
    Some((port, &after[end + 2..]))
}

/// Checks the request against the rule: the grant to dial and the host
/// name to send on, or the refusal's reason.
fn check(request: &Request, session: &SessionNet) -> Result<(LoopbackGrant, String), &'static str> {
    if request.connect {
        return Err("connect to loopback");
    }
    let grants = session.grants.borrow();
    let grant = grants.get(&request.port).ok_or("no grant")?.clone();
    let host = match request.hosts.as_slice() {
        [one] => std::str::from_utf8(one)
            .ok()
            .filter(|h| authority(h) == Some(request.port)),
        _ => None,
    }
    .ok_or("bad host")?;
    let origin_ok = match request.origins.as_slice() {
        [] => true,
        [one] => std::str::from_utf8(one)
            .ok()
            .and_then(|o| o.strip_prefix("http://"))
            .and_then(authority)
            .is_some_and(|port| grants.contains_key(&port)),
        _ => false,
    };
    if !origin_ok {
        return Err("bad origin");
    }
    let name = host.split_once(':').map_or(host, |(name, _)| name);
    Ok((grant, name.to_ascii_lowercase()))
}

/// Returns once the grant `port` had as `granted` is revoked or replaced.
async fn stale(watch: &mut watch::Receiver<Arc<Grants>>, granted: &LoopbackGrant) {
    loop {
        let same = watch
            .borrow_and_update()
            .get(&granted.port)
            .is_some_and(|g| g.generation == granted.generation && g.server == granted.server);
        if !same || watch.changed().await.is_err() {
            return;
        }
    }
}

pub(super) async fn serve(
    client: &mut impl Stream,
    mut request: Request,
    rest: Vec<u8>,
    session: &SessionNet,
) -> io::Result<()> {
    let name = request.name();
    let mut watch = session.grants.subscribe();
    let (grant, host) = match check(&request, session) {
        Ok(checked) => checked,
        Err(why) => {
            session.reporter.refused(&name, why);
            return respond(client, 403, why).await;
        }
    };
    request.host = host;
    let started = Instant::now();
    let opened = tokio::select! {
        opened = timeout(DIAL_TIMEOUT, (grant.dial)()) => opened,
        () = stale(&mut watch, &grant) => {
            session.reporter.refused(&name, "stale grant");
            return respond(client, 403, "stale grant").await;
        }
    };
    let server = match opened {
        Ok(Ok(server)) => server,
        Ok(Err(e)) => {
            let why = format!("could not reach the server: {}", e.message);
            let mut failed = record(&request, started);
            failed.error = Some(why.clone());
            session.reporter.passed(failed);
            return respond(client, 502, &why).await;
        }
        Err(_) => {
            let why = "reaching the server timed out";
            let mut failed = record(&request, started);
            failed.error = Some(why.to_owned());
            session.reporter.passed(failed);
            return respond(client, 502, why).await;
        }
    };
    // A revoked or replaced grant ends what it opened.
    let (up, down) = (Tally::default(), Tally::default());
    let (result, cut) = tokio::select! {
        result = exchange(client, server, &request, &rest, [&up, &down]) => (result, None),
        () = stale(&mut watch, &grant) => (Ok(()), Some("the server's grant ended")),
    };
    // Reported once it ends, whatever way: a request, or a WebSocket by
    // its upgrade and the bytes that passed.
    let mut done = record(&request, started);
    done.sent = Some(up.bytes());
    done.received = Some(down.bytes());
    done.status = down.status();
    done.error = match (&result, cut) {
        (Err(e), _) => Some(e.to_string()),
        (Ok(()), cut) => cut.map(str::to_owned),
    };
    session.reporter.passed(done);
    result
}

async fn exchange(
    client: &mut impl Stream,
    mut server: impl Stream,
    request: &Request,
    rest: &[u8],
    [up, down]: [&Tally; 2],
) -> io::Result<()> {
    if !request.websocket {
        let head = request.head(None, false);
        up.add(&head);
        up.add(
            &rest[..rest
                .len()
                .min(usize::try_from(request.body).unwrap_or(usize::MAX))],
        );
        return one_request(client, server, &head, rest, request.body, [up, down]).await;
    }
    let upgrade = request.head(None, true);
    server.write_all(&upgrade).await?;
    up.add(&upgrade);
    // Only a `101` opens the relay, so no second request passes unchecked.
    let Ok(answer) = timeout(HEAD_TIMEOUT, read_head(&mut server)).await else {
        return Err(io::Error::other(
            "the server did not answer the upgrade in time",
        ));
    };
    let Some((head, early)) = answer? else {
        return Err(io::Error::other(
            "the server's answer to the upgrade was cut off",
        ));
    };
    client.write_all(&head).await?;
    client.write_all(&early).await?;
    down.add(&head);
    down.add(&early);
    let mut headers = [httparse::EMPTY_HEADER; super::MAX_HEADERS];
    let mut response = httparse::Response::new(&mut headers);
    let switched = matches!(response.parse(&head), Ok(httparse::Status::Complete(_)))
        && response.code == Some(101);
    if switched {
        server.write_all(rest).await?;
        up.add(rest);
        return relay(client, &mut server, IDLE_TIMEOUT, [up, down]).await;
    }
    // Refused: the answer goes back, and the client's next bytes (its close
    // or a second request) end the connection.
    let (mut from_client, mut to_client) = tokio::io::split(client);
    let mut probe = [0u8; 1];
    tokio::select! {
        result = relay_one_way(&mut server, &mut to_client, IDLE_TIMEOUT) => result,
        _ = from_client.read(&mut probe) => Ok(()),
    }
}

#[cfg(test)]
mod tests;
