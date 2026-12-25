//! `ServerProfile`: what kind of installation this process is, and the settings that come with it
//! (the trusted proxies and the format of the log). For the configuration from the environment
//! (`OBLIK_*`), see `crate::config`.
//!
//! | Profile | Command | Login | Loopback is «this computer» |
//! |---|---|---|---|
//! | [`ServerProfile::Desktop`] | `ledgerd app` | required | yes |
//! | [`ServerProfile::Single`] | `ledgerd serve --db FILE` | optional or required | yes |
//! | [`ServerProfile::Server`] | `ledgerd serve --data-dir DIR` | required | **no** |
//!
//! **Loopback privileges**. In `desktop` and `single`, a request from `127.0.0.1` comes from the
//! accountant's own computer: it may stop the program (`server.shutdown`), see the tokens of bug
//! reports without a login and change the network settings. In `server` the process runs behind a
//! reverse proxy (TLS, a load balancer), so every client would look local. There the loopback is
//! just an address, `server.shutdown` does not exist (the process stops on SIGTERM), and the client
//! address comes from `X-Forwarded-For` only if the connection comes from a proxy listed in
//! `--trusted-proxy` / `OBLIK_TRUSTED_PROXIES`.

use std::net::IpAddr;

/// The kind of installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServerProfile {
    /// `ledgerd app`: the accountant's computer (also inside the window virno).
    #[default]
    Desktop,
    /// `ledgerd serve --db FILE`: a single database (for development, the API tests or a script).
    Single,
    /// `ledgerd serve --data-dir DIR`: many databases and users on a server.
    Server,
}

impl ServerProfile {
    /// Whether a loopback request counts as «this computer» (the user who runs the program): only
    /// in `desktop` and `single`.
    pub fn loopback_is_privileged(self) -> bool {
        !matches!(self, ServerProfile::Server)
    }

    /// The value of `system.info.get.mode`: `"app"` (`ledgerd app`), `"single"` (`serve --db`),
    /// `"server"` (`serve --data-dir`). For example, the client hides «Зупинити програму» outside
    /// `"app"`.
    pub fn info_mode(self) -> &'static str {
        match self {
            ServerProfile::Desktop => "app",
            ServerProfile::Single => "single",
            ServerProfile::Server => "server",
        }
    }

    /// The profile's code in the log.
    pub fn code(self) -> &'static str {
        match self {
            ServerProfile::Desktop => "desktop",
            ServerProfile::Single => "single",
            ServerProfile::Server => "server",
        }
    }
}

/// One entry of `--trusted-proxy`: an address or a network (`10.0.0.0/8`, `fd00::/8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpNet {
    addr: IpAddr,
    prefix: u8,
}

impl IpNet {
    /// Parses `10.0.0.5`, `10.0.0.0/8`, `::1`, `fd00::/8`.
    pub fn parse(text: &str) -> Option<IpNet> {
        let text = text.trim();
        let (addr, prefix) = match text.split_once('/') {
            Some((a, p)) => (a.trim(), Some(p.trim().parse::<u8>().ok()?)),
            None => (text, None),
        };
        let addr: IpAddr = addr.parse().ok()?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        // saturate: an address without a prefix is a single address, the full prefix of its family
        let prefix = prefix.unwrap_or(max);
        (prefix <= max).then_some(IpNet { addr, prefix })
    }

    /// Whether `ip` is in the network (an IPv4-mapped IPv6 address counts as its IPv4 one).
    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, canonical(ip)) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                prefix_match(&net.octets(), &ip.octets(), self.prefix)
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                prefix_match(&net.octets(), &ip.octets(), self.prefix)
            }
            _ => false,
        }
    }
}

impl std::fmt::Display for IpNet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let max = if self.addr.is_ipv4() { 32 } else { 128 };
        if self.prefix == max {
            write!(f, "{}", self.addr)
        } else {
            write!(f, "{}/{}", self.addr, self.prefix)
        }
    }
}

fn prefix_match(net: &[u8], ip: &[u8], prefix: u8) -> bool {
    let full = usize::from(prefix / 8);
    let rest = prefix % 8;
    if net[..full] != ip[..full] {
        return false;
    }
    if rest == 0 {
        return true;
    }
    let mask = 0xffu8 << (8 - rest);
    (net[full] & mask) == (ip[full] & mask)
}

/// `::ffff:10.0.0.5` → `10.0.0.5`: a dual-stack listener reports IPv4 clients so.
pub(crate) fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        // saturate: an IPv6 address that is not IPv4-mapped stays IPv6
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    }
}

/// The proxies whose `X-Forwarded-For` the server trusts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies(Vec<IpNet>);

impl TrustedProxies {
    /// Parses the `--trusted-proxy` entries (each may hold several, separated by commas or spaces,
    /// like `OBLIK_TRUSTED_PROXIES`). An entry that is not an address or a network is an error
    /// naming it.
    pub fn parse<I, S>(entries: I) -> Result<TrustedProxies, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut nets = Vec::new();
        for entry in entries {
            for part in entry
                .as_ref()
                .split([',', ' ', ';'])
                .filter(|p| !p.trim().is_empty())
            {
                nets.push(IpNet::parse(part).ok_or_else(|| {
                    format!(
                        "«{part}» — не IP-адреса і не мережа (приклади: 10.0.0.5, 10.0.0.0/8, ::1)"
                    )
                })?);
            }
        }
        Ok(TrustedProxies(nets))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        self.0.iter().any(|n| n.contains(ip))
    }

    /// The entries, for the log.
    pub fn describe(&self) -> String {
        self.0
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The values of every `X-Forwarded-For` header, in order (for [`client_ip`]).
pub(crate) fn forwarded_for(headers: &axum::http::HeaderMap) -> impl Iterator<Item = &str> {
    headers
        .get_all("x-forwarded-for")
        .iter()
        // saturate: a header value that is not visible ASCII is skipped
        .filter_map(|v| v.to_str().ok())
}

/// A request's client address: the connection's address, unless it is a trusted proxy. Then it is
/// the last `X-Forwarded-For` address that is not itself a trusted proxy (the header is read from
/// the right: each proxy appends the address it saw, and only trusted proxies are believed). An
/// entry that is not an address stops the walk at the proxy that forwarded it. `forwarded` holds
/// the values of every `X-Forwarded-For` header, in order.
pub fn client_ip<'a>(
    connection: Option<IpAddr>,
    forwarded: impl IntoIterator<Item = &'a str>,
    trusted: &TrustedProxies,
) -> Option<IpAddr> {
    let conn = connection.map(canonical)?;
    if !trusted.contains(conn) {
        return Some(conn);
    }
    let hops: Vec<&str> = forwarded
        .into_iter()
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .collect();
    let mut client = conn;
    for hop in hops.iter().rev() {
        let Some(ip) = parse_hop(hop) else { break };
        client = canonical(ip);
        if !trusted.contains(client) {
            break;
        }
    }
    Some(client)
}

/// Whether to reject a request forwarded by a proxy the server does not trust. In a profile where
/// the loopback is «this computer» (`desktop`, `single`), a request with `X-Forwarded-For` came
/// through a reverse proxy; unless its connection is a `--trusted-proxy`, every client behind that
/// proxy (a local nginx) would be «this computer», able to set the first password of a user without
/// one or see bug report tokens. In `server` the loopback grants nothing, and the header from an
/// untrusted connection is ignored ([`client_ip`]). `connection` is the connection's address,
/// `None` when unknown.
pub fn refuses_untrusted_forwarding(
    profile: ServerProfile,
    connection: Option<IpAddr>,
    forwarded: bool,
    trusted: &TrustedProxies,
) -> bool {
    forwarded
        && profile.loopback_is_privileged()
        && !connection
            .map(canonical)
            .is_some_and(|c| trusted.contains(c))
}

/// `203.0.113.7`, `[2001:db8::1]`, `203.0.113.7:51234`, `[2001:db8::1]:443`.
fn parse_hop(hop: &str) -> Option<IpAddr> {
    if let Ok(ip) = hop.parse() {
        return Some(ip);
    }
    if let Some(rest) = hop.strip_prefix('[') {
        // saturate: a bracketed text that is not an address is no hop of the forwarded chain
        return rest.split_once(']')?.0.parse().ok();
    }
    // saturate: a text with a port that is not an address is no hop of the forwarded chain
    hop.rsplit_once(':')?.0.parse().ok()
}

/// How the login screen learns the database and the person.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LoginNames {
    /// It lists them, and the person picks: a server of the office network.
    #[default]
    Listed,
    /// The person types both, and the server names nobody before the login
    /// (`OBLIK_LOGIN_BY_NAME`): a server open to the internet.
    Typed,
}

impl LoginNames {
    /// The value of the switch `OBLIK_LOGIN_BY_NAME`.
    pub fn of_switch(on: bool) -> Self {
        if on { Self::Typed } else { Self::Listed }
    }
}

/// The log format (`--log-format`, `OBLIK_LOG_FORMAT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFormat {
    /// Human-readable lines: the console and, with a data directory, the daily files.
    #[default]
    Text,
    /// One JSON object a line on stdout, no files: a container or a log collector.
    Json,
}

impl LogFormat {
    pub fn parse(text: &str) -> Option<LogFormat> {
        match text.trim().to_ascii_lowercase().as_str() {
            "text" => Some(LogFormat::Text),
            "json" => Some(LogFormat::Json),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn trusted(list: &[&str]) -> TrustedProxies {
        TrustedProxies::parse(list).unwrap()
    }

    #[test]
    fn networks_are_parsed_and_matched() {
        let net = IpNet::parse("10.0.0.0/8").unwrap();
        assert!(net.contains(ip("10.200.1.2")));
        assert!(!net.contains(ip("11.0.0.1")));
        assert!(
            net.contains(ip("::ffff:10.1.2.3")),
            "an IPv4-mapped address"
        );
        let one = IpNet::parse(" 192.168.1.10 ").unwrap();
        assert!(one.contains(ip("192.168.1.10")));
        assert!(!one.contains(ip("192.168.1.11")));
        let odd = IpNet::parse("172.16.0.0/12").unwrap();
        assert!(odd.contains(ip("172.31.255.255")));
        assert!(!odd.contains(ip("172.32.0.0")));
        let v6 = IpNet::parse("fd00::/8").unwrap();
        assert!(v6.contains(ip("fd12::1")));
        assert!(!v6.contains(ip("fe80::1")));
        assert!(IpNet::parse("0.0.0.0/0").unwrap().contains(ip("8.8.8.8")));
        for bad in ["10.0.0.0/33", "proxy.local", "10.0.0/8", "", "::1/129"] {
            assert!(IpNet::parse(bad).is_none(), "{bad}");
        }
        assert_eq!(odd.to_string(), "172.16.0.0/12");
        assert_eq!(one.to_string(), "192.168.1.10");
    }

    #[test]
    fn the_list_of_proxies_takes_commas_and_reports_a_bad_entry() {
        let t = TrustedProxies::parse(["127.0.0.1, 10.0.0.0/8", "::1"]).unwrap();
        assert_eq!(t.describe(), "127.0.0.1, 10.0.0.0/8, ::1");
        let err = TrustedProxies::parse(["127.0.0.1,proxy"]).unwrap_err();
        assert!(err.contains("«proxy»"), "{err}");
        assert!(
            TrustedProxies::parse(Vec::<String>::new())
                .unwrap()
                .is_empty()
        );
    }

    /// In `desktop` or `single`, a request that comes through a proxy the server was not told about
    /// is rejected instead of counting as «this computer»; a trusted proxy, a request without the
    /// header and the `server` profile pass.
    #[test]
    fn a_forwarded_request_needs_a_trusted_proxy_where_the_loopback_is_privileged() {
        let none = TrustedProxies::default();
        let local = TrustedProxies::parse(["127.0.0.1"]).unwrap();
        let lo: Option<IpAddr> = Some("127.0.0.1".parse().unwrap());
        let mapped: Option<IpAddr> = Some("::ffff:127.0.0.1".parse().unwrap());
        for profile in [ServerProfile::Desktop, ServerProfile::Single] {
            assert!(refuses_untrusted_forwarding(profile, lo, true, &none));
            assert!(refuses_untrusted_forwarding(profile, None, true, &none));
            assert!(refuses_untrusted_forwarding(profile, mapped, true, &none));
            assert!(!refuses_untrusted_forwarding(profile, lo, false, &none));
            assert!(!refuses_untrusted_forwarding(profile, lo, true, &local));
            assert!(!refuses_untrusted_forwarding(profile, mapped, true, &local));
            // A proxy is trusted, the connection is not it.
            let other: Option<IpAddr> = Some("192.0.2.9".parse().unwrap());
            assert!(refuses_untrusted_forwarding(profile, other, true, &local));
        }
        assert!(!refuses_untrusted_forwarding(
            ServerProfile::Server,
            lo,
            true,
            &none
        ));
    }

    /// `X-Forwarded-For` is believed only from a trusted proxy.
    #[test]
    fn the_client_address_comes_from_a_trusted_proxy_only() {
        let t = trusted(&["10.0.0.5", "127.0.0.1"]);
        // A direct client gets its own address, whatever it claims.
        assert_eq!(
            client_ip(Some(ip("203.0.113.7")), ["1.2.3.4"], &t),
            Some(ip("203.0.113.7"))
        );
        // Through the trusted proxy: the address the proxy saw.
        assert_eq!(
            client_ip(Some(ip("10.0.0.5")), ["203.0.113.7"], &t),
            Some(ip("203.0.113.7"))
        );
        // A forged left part is not believed: the last untrusted hop is the client.
        assert_eq!(
            client_ip(Some(ip("10.0.0.5")), ["1.1.1.1, 203.0.113.7"], &t),
            Some(ip("203.0.113.7"))
        );
        // Two trusted proxies in a chain, two headers.
        assert_eq!(
            client_ip(Some(ip("127.0.0.1")), ["198.51.100.2", "10.0.0.5"], &t),
            Some(ip("198.51.100.2"))
        );
        // Ports and brackets of some proxies.
        assert_eq!(
            client_ip(Some(ip("10.0.0.5")), ["[2001:db8::1]:443"], &t),
            Some(ip("2001:db8::1"))
        );
        assert_eq!(
            client_ip(Some(ip("10.0.0.5")), ["198.51.100.2:5123"], &t),
            Some(ip("198.51.100.2"))
        );
        // Garbage stops at the proxy that forwarded it.
        assert_eq!(
            client_ip(Some(ip("10.0.0.5")), ["unknown"], &t),
            Some(ip("10.0.0.5"))
        );
        // A trusted proxy without the header: the proxy.
        assert_eq!(
            client_ip(Some(ip("10.0.0.5")), [], &t),
            Some(ip("10.0.0.5"))
        );
        // No proxies trusted: the connection, always.
        assert_eq!(
            client_ip(
                Some(ip("127.0.0.1")),
                ["203.0.113.7"],
                &TrustedProxies::default()
            ),
            Some(ip("127.0.0.1"))
        );
        assert_eq!(client_ip(None, ["203.0.113.7"], &t), None);
    }

    #[test]
    fn profiles_and_formats() {
        assert!(ServerProfile::Desktop.loopback_is_privileged());
        assert!(ServerProfile::Single.loopback_is_privileged());
        assert!(!ServerProfile::Server.loopback_is_privileged());
        assert_eq!(ServerProfile::Desktop.info_mode(), "app");
        assert_eq!(ServerProfile::Single.info_mode(), "single");
        assert_eq!(ServerProfile::Server.info_mode(), "server");
        assert_eq!(LogFormat::parse(" JSON "), Some(LogFormat::Json));
        assert_eq!(LogFormat::parse("text"), Some(LogFormat::Text));
        assert_eq!(LogFormat::parse("xml"), None);
    }
}
