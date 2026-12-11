//! Where a phone-access address belongs, by one table ([`RANGES`]): this
//! computer itself, the local network, the person's tailnet, or the public
//! internet. The listener binds only a private or tailnet address of this
//! computer ([`listenable`]); a connection is let in only from an address
//! whose source address is not public ([`admits`]). A router or tunnel that
//! rewrites the source address is not caught here (companion spec,
//! section 3).
//! The CA's name constraints come from the same table (`ca.rs`).

use std::net::{IpAddr, SocketAddr, TcpListener};

/// Which kind of network an address is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// This computer.
    Loopback,
    /// The local network: RFC 1918, IPv6 unique-local.
    Private,
    /// The same link, without a router: `169.254.0.0/16`, `fe80::/10`.
    LinkLocal,
    /// Tailscale: the shared range `100.64.0.0/10` and `fd7a:115c:a1e0::/48`.
    Tailnet,
    /// Anything else, the unspecified and broadcast addresses too.
    Public,
}

/// An address range: the network and its prefix length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Net {
    V4([u8; 4], u8),
    V6([u8; 16], u8),
}

impl Net {
    fn contains(self, ip: IpAddr) -> bool {
        fn within(net: &[u8], ip: &[u8], prefix: u8) -> bool {
            let (whole, rest) = (usize::from(prefix / 8), prefix % 8);
            net[..whole] == ip[..whole]
                && (rest == 0 || (net[whole] ^ ip[whole]) & (0xff << (8 - rest)) == 0)
        }
        match (self, ip) {
            (Self::V4(net, prefix), IpAddr::V4(ip)) => within(&net, &ip.octets(), prefix),
            (Self::V6(net, prefix), IpAddr::V6(ip)) => within(&net, &ip.octets(), prefix),
            _ => false,
        }
    }

    fn address(self) -> IpAddr {
        match self {
            Self::V4(net, _) => net.into(),
            Self::V6(net, _) => net.into(),
        }
    }

    fn prefix(self) -> u8 {
        match self {
            Self::V4(_, p) | Self::V6(_, p) => p,
        }
    }
}

const fn v6(head: [u8; 6]) -> [u8; 16] {
    [
        head[0], head[1], head[2], head[3], head[4], head[5], 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ]
}

/// Every range that is not public, with its kind; the first match wins,
/// so a narrower range comes before the wider one it sits in.
pub(crate) const RANGES: [(Net, Source); 10] = [
    (Net::V4([127, 0, 0, 0], 8), Source::Loopback),
    (
        Net::V6([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 128),
        Source::Loopback,
    ),
    (Net::V4([10, 0, 0, 0], 8), Source::Private),
    (Net::V4([172, 16, 0, 0], 12), Source::Private),
    (Net::V4([192, 168, 0, 0], 16), Source::Private),
    (Net::V4([100, 64, 0, 0], 10), Source::Tailnet),
    (
        Net::V6(v6([0xfd, 0x7a, 0x11, 0x5c, 0xa1, 0xe0]), 48),
        Source::Tailnet,
    ),
    (Net::V6(v6([0xfc, 0, 0, 0, 0, 0]), 7), Source::Private),
    (Net::V4([169, 254, 0, 0], 16), Source::LinkLocal),
    (Net::V6(v6([0xfe, 0x80, 0, 0, 0, 0]), 10), Source::LinkLocal),
];

/// The kind of network `ip` is on. An IPv4 address carried in IPv6
/// (`::ffff:a.b.c.d`) counts as itself.
pub(crate) fn source(ip: IpAddr) -> Source {
    let ip = ip.to_canonical();
    RANGES
        .iter()
        .find(|(net, _)| net.contains(ip))
        .map_or(Source::Public, |(_, source)| *source)
}

fn listens_on(source: Source) -> bool {
    matches!(source, Source::Private | Source::Tailnet)
}

/// Whether phone access may listen on `ip`: a private or tailnet address,
/// never a public, loopback, link-local or unspecified one.
pub(crate) fn listenable(ip: IpAddr) -> bool {
    listens_on(source(ip))
}

/// Whether a connection from `ip` is let in: from anywhere but the public
/// internet.
pub(crate) fn admits(ip: IpAddr) -> bool {
    source(ip) != Source::Public
}

/// The ranges phone access listens on, each once: a range inside a wider
/// one of them (Tailscale's IPv6 inside unique-local) is left out.
pub(crate) fn listen_ranges() -> Vec<Net> {
    let all: Vec<Net> = RANGES
        .iter()
        .filter(|(_, source)| listens_on(*source))
        .map(|(net, _)| *net)
        .collect();
    all.iter()
        .copied()
        .filter(|net| {
            !all.iter()
                .any(|wider| wider.prefix() < net.prefix() && wider.contains(net.address()))
        })
        .collect()
}

/// This computer's private addresses, IPv4 first; with `loopback` (tests)
/// 127.0.0.1 too.
pub(crate) fn private_addresses(loopback: bool) -> Vec<IpAddr> {
    let mut found: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.ip())
        .filter(|ip| listenable(*ip))
        .collect();
    if loopback {
        found.push(IpAddr::from([127, 0, 0, 1]));
    }
    found.sort_by_key(|ip| (ip.is_ipv6(), ip.to_string()));
    found.dedup();
    found
}

/// Binds `ip` on the port used before, else on a free port from the
/// dynamic range.
pub(crate) fn bind(ip: IpAddr, port: Option<u16>) -> std::io::Result<TcpListener> {
    if let Some(port) = port
        && let Ok(listener) = TcpListener::bind(SocketAddr::new(ip, port))
    {
        return Ok(listener);
    }
    let mut last = None;
    for _ in 0..20 {
        let port = 49152 + rand::random::<u16>() % (65535 - 49152);
        match TcpListener::bind(SocketAddr::new(ip, port)) {
            Ok(listener) => return Ok(listener),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no free port")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().expect("ip")
    }

    #[test]
    fn each_address_is_on_one_kind_of_network() {
        let cases = [
            ("127.0.0.1", Source::Loopback),
            ("127.200.0.9", Source::Loopback),
            ("::1", Source::Loopback),
            ("10.0.0.5", Source::Private),
            ("172.16.0.1", Source::Private),
            ("172.31.255.254", Source::Private),
            ("192.168.1.2", Source::Private),
            ("fd00::1", Source::Private),
            ("fc12::1", Source::Private),
            ("100.64.0.1", Source::Tailnet),
            ("100.100.1.1", Source::Tailnet),
            ("100.127.255.254", Source::Tailnet),
            ("fd7a:115c:a1e0::5", Source::Tailnet),
            ("169.254.10.1", Source::LinkLocal),
            ("fe80::1", Source::LinkLocal),
            ("febf::1", Source::LinkLocal),
            ("8.8.8.8", Source::Public),
            ("172.32.0.1", Source::Public),
            ("172.15.255.255", Source::Public),
            ("100.128.0.1", Source::Public),
            ("100.63.255.255", Source::Public),
            ("192.169.0.1", Source::Public),
            ("0.0.0.0", Source::Public),
            ("255.255.255.255", Source::Public),
            ("::", Source::Public),
            ("2001:db8::1", Source::Public),
            ("fec0::1", Source::Public),
            // IPv4 carried in IPv6, as a dual-stack socket reports it.
            ("::ffff:192.168.1.5", Source::Private),
            ("::ffff:8.8.8.8", Source::Public),
            ("::ffff:127.0.0.1", Source::Loopback),
        ];
        for (address, kind) in cases {
            assert_eq!(source(ip(address)), kind, "{address}");
        }
    }

    #[test]
    fn listens_only_on_private_and_tailnet_addresses() {
        for address in [
            "192.168.1.2",
            "10.0.0.5",
            "172.20.1.1",
            "100.100.1.1",
            "fd00::1",
        ] {
            assert!(listenable(ip(address)), "{address}");
        }
        for address in [
            "8.8.8.8",
            "127.0.0.1",
            "0.0.0.0",
            "172.32.0.1",
            "100.128.0.1",
            "2001:db8::1",
            "::1",
            "fe80::1",
            "169.254.1.1",
        ] {
            assert!(!listenable(ip(address)), "{address}");
        }
    }

    // The whole class: no address phone access listens on refuses its own
    // network's phones, and no public address is ever let in, written
    // however it may arrive.
    #[test]
    fn public_peers_never_come_in_and_every_listening_network_does() {
        for (net, _) in RANGES {
            assert!(admits(net.address()), "{net:?}");
        }
        for net in listen_ranges() {
            assert!(
                admits(net.address()) && listenable(net.address()),
                "{net:?}"
            );
        }
        for address in [
            "8.8.8.8",
            "1.1.1.1",
            "2606:4700::1111",
            "::ffff:1.1.1.1",
            "::",
            "0.0.0.0",
        ] {
            assert!(!admits(ip(address)), "{address}");
        }
    }

    #[test]
    fn the_certificate_names_the_ranges_listened_on_once_each() {
        assert_eq!(
            listen_ranges(),
            [
                Net::V4([10, 0, 0, 0], 8),
                Net::V4([172, 16, 0, 0], 12),
                Net::V4([192, 168, 0, 0], 16),
                Net::V4([100, 64, 0, 0], 10),
                Net::V6(v6([0xfc, 0, 0, 0, 0, 0]), 7),
            ]
        );
    }
}
