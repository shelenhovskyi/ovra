//! Entry points for the fuzz targets in `fuzz/` (`just fuzz`): the
//! parsing of hosts and URLs a session's requests carry. Built only with
//! the `fuzzing` feature.

use crate::url::{Authority, host_port};

/// `host`, `host:port` or `[v6]:port` as the proxy normalizes it.
pub fn host_and_port(text: &str) -> Option<(String, Option<u16>)> {
    host_port(text)
}

/// The host and port of an `http` or `https` URL.
pub fn url_host(url: &str) -> Option<(String, Option<u16>)> {
    Authority::parse(url).map(|a| (a.host, a.port))
}
