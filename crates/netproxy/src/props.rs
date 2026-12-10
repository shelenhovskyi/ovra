//! Properties of the proxy's host checks over generated input: what the
//! examples in `tests.rs` show for a few hosts holds for any host, port,
//! address and user part.

use std::net::IpAddr;
use std::sync::Arc;

use ovra_core::protocol::netproxy::AllowedHost;
use proptest::prelude::*;

use crate::rules::{Rule, Rules, Verdict};
use crate::url::{Authority, host_port};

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

/// A DNS name in any letter case, as people and programs write one.
fn name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9]([a-zA-Z0-9-]{0,8}[a-zA-Z0-9])?(\\.[a-zA-Z0-9]{1,8}){0,3}"
}

proptest! {
    #![proptest_config(config())]

    /// No text makes the parser panic, and what it keeps is a lowercase
    /// host without its trailing dot and a port that is not 0.
    #[test]
    fn any_text_gives_a_normalized_host_or_nothing(text in "\\PC{0,40}|[\\[\\]:.a-fA-F0-9@]{0,24}") {
        if let Some((host, port)) = host_port(&text) {
            prop_assert!(!host.is_empty());
            prop_assert!(!host.bytes().any(|b| b.is_ascii_uppercase()), "{host}");
            prop_assert_ne!(port, Some(0));
        }
        let _ = Authority::parse(&text);
    }

    /// A name, in any case, with a trailing dot or not, with a port or
    /// not, is one host: its lowercase form.
    #[test]
    fn a_name_is_one_host_whatever_its_case_and_dot(
        host in name(),
        dot in any::<bool>(),
        port in proptest::option::of(1u16..),
    ) {
        let mut text = host.clone();
        if dot {
            text.push('.');
        }
        if let Some(port) = port {
            text.push_str(&format!(":{port}"));
        }
        prop_assert_eq!(host_port(&text), Some((host.to_ascii_lowercase(), port)));
    }

    /// Every way to write an address is the one address, so a rule for
    /// `::1` is not dodged by `[0:0::1]` or upper case.
    #[test]
    fn an_address_is_one_host_however_it_is_written(
        ip in any::<IpAddr>(),
        upper in any::<bool>(),
        expanded in any::<bool>(),
        port in proptest::option::of(1u16..),
    ) {
        let written = match ip {
            IpAddr::V4(v4) => v4.to_string(),
            // All eight groups, zero-padded, in place of the short form.
            IpAddr::V6(v6) if expanded => {
                let groups: Vec<String> = v6.segments().iter().map(|s| format!("{s:04x}")).collect();
                format!("[{}]", groups.join(":"))
            }
            IpAddr::V6(v6) => format!("[{v6}]"),
        };
        let written = if upper { written.to_ascii_uppercase() } else { written };
        let text = match port {
            Some(p) => format!("{written}:{p}"),
            None => written,
        };
        prop_assert_eq!(host_port(&text), Some((ip.to_string(), port)));
    }

    /// The host of a URL is what follows the last `@` of its authority:
    /// a user part that looks like a host never becomes the host.
    #[test]
    fn a_user_part_never_becomes_the_host(
        user in "[a-z0-9.:@]{0,16}",
        host in name(),
        port in proptest::option::of(1u16..),
        path in "(/[a-z@:.]{0,8}){0,2}",
    ) {
        let port_text = port.map(|p| format!(":{p}")).unwrap_or_default();
        let url = format!("https://{user}@{host}{port_text}{path}");
        let parsed = Authority::parse(&url).expect("a well-formed URL parses");
        prop_assert_eq!(parsed.host, host.to_ascii_lowercase());
        prop_assert_eq!(parsed.port, port);
        prop_assert_eq!(parsed.userinfo, Some(user));
    }

    /// A rule allows its own host only: a name that merely starts or ends
    /// with it, or contains it, is not listed. A project's host never
    /// reaches a private address.
    #[test]
    fn a_rule_allows_exactly_its_host(
        listed in name(),
        project in name(),
        extra in "[a-z0-9.-]{1,8}",
        before in any::<bool>(),
        port in any::<u16>(),
    ) {
        let listed = listed.to_ascii_lowercase();
        let project = project.to_ascii_lowercase();
        let rules = Rules {
            base: Arc::from(vec![Rule::named(&listed)]),
            project: vec![AllowedHost { host: project.clone(), port: None }],
        };
        let other = if before { format!("{extra}{listed}") } else { format!("{listed}{extra}") };
        if other != project {
            prop_assert_eq!(rules.verdict(&other, port), Verdict::NotListed);
        }
        let open = port == 443 || port == 80;
        if project != listed {
            let verdict = rules.verdict(&project, port);
            prop_assert_eq!(
                verdict,
                if open { Verdict::Allowed { private_ok: false } } else { Verdict::WrongPort }
            );
        }
    }
}
