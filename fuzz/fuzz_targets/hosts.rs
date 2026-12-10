//! The allowlist's host check and project paths on any text: a kept host
//! is kept again as it is and is never an address no session may reach;
//! a parsed path is normal and parses to itself.
#![no_main]

use std::net::IpAddr;

use libfuzzer_sys::fuzz_target;
use ovra_core::fuzzing::allowlist_host;
use ovra_core::netproxy::is_reachable;
use ovra_core::path::RelPath;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(host) = allowlist_host(text) {
        assert_eq!(allowlist_host(&host), Ok(host.clone()));
        assert!(!host.contains('*'));
        if let Ok(ip) = host.parse::<IpAddr>() {
            assert!(is_reachable(ip), "{host}");
        }
    }
    if let Ok(path) = RelPath::parse(text) {
        let normal = path.as_str();
        assert!(!normal.starts_with('/') && !normal.contains('\\'));
        assert!(
            normal.is_empty()
                || normal
                    .split('/')
                    .all(|s| !s.is_empty() && s != "." && s != "..")
        );
        assert_eq!(RelPath::parse(normal).as_ref(), Ok(&path));
    }
});
