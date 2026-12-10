//! The `Content-Security-Policy` of a server's screen, from the hosts its
//! resource declared (`_meta.ui.csp`, `docs/specs/mcp-apps.md`). Only
//! `https` hosts by name are kept; anything else is dropped, and the screen
//! runs without it.

use serde_json::Value;

/// At most this many hosts are kept.
const MAX_HOSTS: usize = 32;

/// The header and the hosts kept (resource hosts first, then connect
/// hosts, each once).
pub(crate) fn build(meta: &Value) -> (String, Vec<String>) {
    let list = |field: &str| -> Vec<String> {
        meta.pointer(&format!("/csp/{field}"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|host| kept(host))
            .map(str::to_owned)
            .collect()
    };
    // One list, capped, that both directives and the person's view come
    // from: a host is in the header only when the person sees it.
    let mut hosts: Vec<String> = Vec::new();
    let mut resources = Vec::new();
    let mut connects = Vec::new();
    for (host, resource) in list("resourceDomains")
        .into_iter()
        .map(|h| (h, true))
        .chain(list("connectDomains").into_iter().map(|h| (h, false)))
    {
        if !hosts.contains(&host) {
            if hosts.len() == MAX_HOSTS {
                continue;
            }
            hosts.push(host.clone());
        }
        let to = if resource {
            &mut resources
        } else {
            &mut connects
        };
        if !to.contains(&host) {
            to.push(host);
        }
    }
    let with = |base: &str| {
        std::iter::once(base.to_owned())
            .chain(resources.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let connect = if connects.is_empty() {
        "'none'".to_owned()
    } else {
        connects.join(" ")
    };
    let header = format!(
        "default-src 'none'; script-src {}; style-src {}; img-src {}; font-src {}; \
         media-src {}; connect-src {connect}; frame-src 'none'; object-src 'none'; \
         base-uri 'self'; form-action 'none'",
        with("'self' 'unsafe-inline'"),
        with("'self' 'unsafe-inline'"),
        with("'self' data:"),
        with("'self'"),
        with("'self' data:"),
    );
    (header, hosts)
}

/// `https://name.tld` or `https://*.name.tld`, lowercase, with an optional
/// port; no IP literal, no local name, no wildcard over one label.
fn kept(host: &str) -> bool {
    let Some(rest) = host.strip_prefix("https://") else {
        return false;
    };
    let (name, port) = match rest.rsplit_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (rest, None),
    };
    if port.is_some_and(|p| p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let name = name.strip_prefix("*.").unwrap_or(name);
    let labels: Vec<&str> = name.split('.').collect();
    let label_ok = |l: &&str| {
        !l.is_empty()
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if labels.len() < 2 || !labels.iter().all(label_ok) {
        return false;
    }
    let last = labels[labels.len() - 1];
    let numeric = last.bytes().all(|b| b.is_ascii_digit());
    !numeric && !matches!(last, "localhost" | "local" | "internal" | "lan" | "home")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_https_names_are_kept_and_the_rest_is_dropped() {
        let meta = json!({"csp": {
            "resourceDomains": ["https://cdn.example.com", "https://*.cdn.net", "http://x.com",
                "https://*", "https://*.com", "https://10.0.0.1", "https://app.localhost",
                "https://Up.example.com", "https://a.example.com/path", "https://x.com; script-src *",
                "https://x.com:8443", "https://x.com:"],
            "connectDomains": ["https://api.example.com", "https://cdn.example.com", "wss://w.example.com"],
        }});
        let (header, hosts) = build(&meta);
        assert_eq!(
            hosts,
            [
                "https://cdn.example.com",
                "https://*.cdn.net",
                "https://x.com:8443",
                "https://api.example.com"
            ]
        );
        insta::assert_snapshot!(header, @"default-src 'none'; script-src 'self' 'unsafe-inline' https://cdn.example.com https://*.cdn.net https://x.com:8443; style-src 'self' 'unsafe-inline' https://cdn.example.com https://*.cdn.net https://x.com:8443; img-src 'self' data: https://cdn.example.com https://*.cdn.net https://x.com:8443; font-src 'self' https://cdn.example.com https://*.cdn.net https://x.com:8443; media-src 'self' data: https://cdn.example.com https://*.cdn.net https://x.com:8443; connect-src https://api.example.com https://cdn.example.com; frame-src 'none'; object-src 'none'; base-uri 'self'; form-action 'none'");
    }

    #[test]
    fn without_hosts_the_screen_reaches_nothing() {
        let (header, hosts) = build(&Value::Null);
        assert!(hosts.is_empty());
        assert!(header.contains("connect-src 'none'"));
        assert!(header.contains("script-src 'self' 'unsafe-inline';"));
    }

    #[test]
    fn the_header_holds_only_the_hosts_the_person_sees() {
        let many = |prefix: &str| -> Vec<String> {
            (0..30)
                .map(|n| format!("https://{prefix}{n}.example.com"))
                .collect()
        };
        let meta = json!({"csp": {"resourceDomains": many("r"), "connectDomains": many("c")}});
        let (header, hosts) = build(&meta);
        assert_eq!(hosts.len(), MAX_HOSTS);
        for n in 0..30 {
            let connect = format!("https://c{n}.example.com");
            assert_eq!(
                header.contains(&connect),
                hosts.contains(&connect),
                "{connect}"
            );
        }
        assert!(header.contains("https://c1.example.com"));
        assert!(!header.contains("https://c2.example.com"));
    }
}
