//! One GET for an extension's Python tool (`NetProxy::fetch`,
//! `docs/specs/ext-python-tools.md`): `https://` on port 443 to one of the
//! tool's hosts, decided and connected as an extension's proxy decides a
//! CONNECT (exact hosts, public addresses only, through the person's own
//! proxy where they have one), then TLS against the roots Ovra trusts.
//! Nothing of the person's goes with it: no cookies, credentials or
//! secrets; a redirect is answered, not followed.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use ovra_core::protocol::netproxy::AllowedHost;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::Fetched;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::ClientConfig;
use tokio_rustls::rustls::pki_types::ServerName;

use crate::dial::Stream;
use crate::rules::Rules;
use crate::serve::{Shared, tunnel};
use crate::url::Authority;

/// The whole fetch, connecting included.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
/// The longest answer head read.
const MAX_HEAD: usize = 16 * 1024;
/// The longest path and query sent.
const MAX_TARGET: usize = 4096;

fn refused(why: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Forbidden, why)
}

fn failed(why: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, why)
}

/// `url`'s host and its path with query, when it is `https://` on port
/// 443 to one of `hosts`, without credentials, and its path is plain
/// visible ASCII.
pub(crate) fn target(url: &str, hosts: &[String]) -> Result<(String, String), ProtocolError> {
    let at = Authority::parse(url).ok_or_else(|| refused("only https:// URLs"))?;
    if at.scheme != "https" {
        return Err(refused("only https:// URLs"));
    }
    if at.userinfo.is_some() {
        return Err(refused("no credentials in the URL"));
    }
    if at.port.is_some_and(|p| p != 443) {
        return Err(refused("only port 443"));
    }
    if !hosts.contains(&at.host) {
        return Err(refused(format!(
            "{} is not one of the tool's hosts",
            at.host
        )));
    }
    let rest = url.trim().split_once("://").map_or("", |(_, rest)| rest);
    let start = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let path = rest[start..].split('#').next().unwrap_or("");
    let path = match path.chars().next() {
        Some('/') => path.to_owned(),
        _ => format!("/{path}"),
    };
    if path.len() > MAX_TARGET || !path.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(refused(
            "the path holds spaces, control or non-ASCII characters",
        ));
    }
    Ok((at.host, path))
}

/// Fetches `url` from one of `hosts`; see the module docs.
pub(crate) async fn fetch(
    shared: &Shared,
    client: Arc<ClientConfig>,
    hosts: Vec<String>,
    url: &str,
    max: usize,
) -> Result<Fetched, ProtocolError> {
    let (host, path) = target(url, &hosts)?;
    let rules = RwLock::new(Rules {
        base: Arc::default(),
        project: hosts
            .into_iter()
            .map(|host| AllowedHost {
                host,
                port: Some(443),
            })
            .collect(),
    });
    let run = async {
        let (conn, early) = tunnel(&host, 443, shared, &rules)
            .await
            .map_err(|(refusal, why)| if refusal { refused(why) } else { failed(why) })?;
        if !early.is_empty() {
            return Err(failed("the upstream proxy sent bytes before TLS"));
        }
        let name = ServerName::try_from(host.clone())
            .map_err(|_| refused("the host is not a DNS name"))?;
        let tls = TlsConnector::from(client)
            .connect(name, conn)
            .await
            .map_err(|e| failed(format!("TLS with {host}: {e}")))?;
        exchange(tls, &host, &path, max).await
    };
    timeout(FETCH_TIMEOUT, run)
        .await
        .map_err(|_| failed("the fetch timed out"))?
}

/// Sends the GET on `stream` and reads the answer: at most `max` bytes of
/// body, a chunked one decoded.
pub(crate) async fn exchange(
    mut stream: impl Stream,
    host: &str,
    path: &str,
    max: usize,
) -> Result<Fetched, ProtocolError> {
    let io = |e: std::io::Error| failed(format!("the connection: {e}"));
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Ovra\r\nAccept: */*\r\n\
         Accept-Encoding: identity\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.map_err(io)?;
    // Room for a chunked body's sizes besides the body itself.
    let limit = MAX_HEAD + max + max / 8 + 64;
    let mut read = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut ended = false;
    while read.len() < limit {
        let n = stream.read(&mut chunk).await.map_err(io)?;
        if n == 0 {
            ended = true;
            break;
        }
        read.extend_from_slice(&chunk[..n]);
        // A server that keeps the connection open is not waited for once
        // the whole body is here.
        if complete(&read) {
            break;
        }
    }
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut answer = httparse::Response::new(&mut headers);
    let (head, status) = match answer.parse(&read) {
        Ok(httparse::Status::Complete(head)) => (head, answer.code.unwrap_or(0)),
        _ => return Err(failed("a malformed answer")),
    };
    let header = |name: &str| {
        answer
            .headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| String::from_utf8_lossy(h.value).trim().to_ascii_lowercase())
    };
    let raw = &read[head..];
    let (mut body, complete) =
        if header("transfer-encoding").is_some_and(|t| t.ends_with("chunked")) {
            dechunk(raw)
        } else {
            let length = header("content-length").and_then(|l| l.parse::<usize>().ok());
            match length {
                Some(length) => (raw[..raw.len().min(length)].to_vec(), raw.len() >= length),
                None => (raw.to_vec(), ended),
            }
        };
    let cut = body.len() > max || !complete;
    body.truncate(max);
    Ok(Fetched { status, body, cut })
}

/// Whether `read` holds a whole answer by its own length or last chunk.
fn complete(read: &[u8]) -> bool {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut answer = httparse::Response::new(&mut headers);
    let Ok(httparse::Status::Complete(head)) = answer.parse(read) else {
        return false;
    };
    let header = |name: &str| {
        answer
            .headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| String::from_utf8_lossy(h.value).trim().to_ascii_lowercase())
    };
    let raw = &read[head..];
    if header("transfer-encoding").is_some_and(|t| t.ends_with("chunked")) {
        return dechunk(raw).1;
    }
    header("content-length")
        .and_then(|l| l.parse::<usize>().ok())
        .is_some_and(|length| raw.len() >= length)
}

/// A chunked body's bytes, as far as `raw` holds them, and whether its
/// last chunk was there.
fn dechunk(mut raw: &[u8]) -> (Vec<u8>, bool) {
    let mut body = Vec::new();
    loop {
        let Some(end) = raw.windows(2).position(|w| w == b"\r\n") else {
            return (body, false);
        };
        let size = String::from_utf8_lossy(&raw[..end]);
        let size = size.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size, 16) else {
            return (body, false);
        };
        raw = &raw[end + 2..];
        if size == 0 {
            return (body, true);
        }
        let take = size.min(raw.len());
        body.extend_from_slice(&raw[..take]);
        if take < size || raw.len() < size + 2 {
            return (body, false);
        }
        raw = &raw[size + 2..];
    }
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
