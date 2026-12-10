//! Properties of the allowlist's host checks over generated input: the
//! examples in `tests.rs` hold for any address and any text.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use proptest::prelude::*;

use super::{is_broad, is_reachable, parse_host};

/// 256 cases a run; `PROPTEST_CASES` asks for more in a longer search.
fn config() -> ProptestConfig {
    ProptestConfig {
        cases: std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

/// An IPv4 address in a range no session may reach: this machine,
/// private networks, link-local (the metadata service), shared space,
/// "this network" and multicast or reserved.
fn closed_v4() -> impl Strategy<Value = Ipv4Addr> {
    let net = |a: u8, b: std::ops::RangeInclusive<u8>| {
        (b, any::<u8>(), any::<u8>()).prop_map(move |(b, c, d)| Ipv4Addr::new(a, b, c, d))
    };
    prop_oneof![
        net(0, 0..=255),
        net(10, 0..=255),
        net(127, 0..=255),
        net(100, 64..=127),
        net(169, 254..=254),
        net(172, 16..=31),
        net(192, 168..=168),
        (224u8..=255, any::<[u8; 3]>()).prop_map(|(a, [b, c, d])| Ipv4Addr::new(a, b, c, d)),
    ]
}

proptest! {
    #![proptest_config(config())]

    /// No text makes the check panic. What it keeps is kept as is when
    /// checked again, has no wildcard or capital, fits DNS, and is never
    /// an address a session may not reach.
    #[test]
    fn a_kept_host_is_stable_and_reachable(text in "\\PC{0,40}|[0-9a-fA-Fx.:\\[\\]*-]{0,24}") {
        if let Ok(host) = parse_host(&text) {
            prop_assert_eq!(parse_host(&host), Ok(host.clone()));
            prop_assert!(!host.contains('*'));
            prop_assert!(!host.bytes().any(|b| b.is_ascii_uppercase()));
            prop_assert!(host.len() <= 253);
            if let Ok(ip) = host.parse::<IpAddr>() {
                prop_assert!(is_reachable(ip), "{host}");
            }
        }
        let _ = is_broad(&text);
    }

    /// An address is kept exactly when a session may reach it, written
    /// bare or in brackets.
    #[test]
    fn an_address_is_kept_only_if_reachable(ip in any::<IpAddr>(), brackets in any::<bool>()) {
        let text = if brackets { format!("[{ip}]") } else { ip.to_string() };
        prop_assert_eq!(parse_host(&text).is_ok(), is_reachable(ip));
    }

    /// Closed ranges stay closed however the address is carried: as
    /// itself, mapped into IPv6, or inside a 6to4 address.
    #[test]
    fn a_closed_address_is_closed_in_every_form(v4 in closed_v4()) {
        prop_assert!(!is_reachable(IpAddr::V4(v4)));
        prop_assert!(!is_reachable(IpAddr::V6(v4.to_ipv6_mapped())));
        let [a, b, c, d] = v4.octets();
        let six_to_four = Ipv6Addr::new(
            0x2002,
            u16::from_be_bytes([a, b]),
            u16::from_be_bytes([c, d]),
            0, 0, 0, 0, 1,
        );
        prop_assert!(!is_reachable(IpAddr::V6(six_to_four)));
        prop_assert!(parse_host(&v4.to_string()).is_err());
    }

    /// Any IPv4 address reads the same mapped into IPv6.
    #[test]
    fn a_mapped_address_reads_as_its_ipv4(v4 in any::<Ipv4Addr>()) {
        prop_assert_eq!(
            is_reachable(IpAddr::V6(v4.to_ipv6_mapped())),
            is_reachable(IpAddr::V4(v4))
        );
    }

    /// Text some resolvers read as an address (`127.1`, `0x7f.1`,
    /// `2130706433`) is never kept as a name.
    #[test]
    fn numeric_names_are_not_names(
        labels in proptest::collection::vec("[0-9]{1,4}|0x[0-9a-f]{1,4}", 0..4),
        last in "[0-9]{1,10}|0x[0-9a-f]{1,8}",
    ) {
        let mut text = labels.join(".");
        if !text.is_empty() {
            text.push('.');
        }
        text.push_str(&last);
        if let Ok(host) = parse_host(&text) {
            prop_assert!(host.parse::<IpAddr>().is_ok(), "{text} kept as {host}");
        }
    }
}
