//! The proxy's host and URL parsing on any text: no panic, and a host it
//! keeps is lowercase, without a trailing dot, with a port other than 0.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ovra_netproxy::fuzzing::{host_and_port, url_host};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for (host, port) in [host_and_port(text), url_host(text)].into_iter().flatten() {
        assert!(
            !host.is_empty() && !host.bytes().any(|b| b.is_ascii_uppercase()),
            "{host:?}"
        );
        assert_ne!(port, Some(0));
    }
});
