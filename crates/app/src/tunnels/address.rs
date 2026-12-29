//! What a user types to name a port: `5173`, `db.local:5432` or a whole web address.

use std::net::{IpAddr, Ipv4Addr};

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    /// As the server knows it.
    pub host: String,
    pub port: u16,
    /// `http` or `https`.
    scheme: &'static str,
    /// The name for the browser: a server can look at it.
    name: String,
    /// The path and the rest, with its first slash.
    path: String,
}

impl Address {
    pub fn of_port(host: &str, port: u16) -> Self {
        Self {
            host: host.to_owned(),
            port,
            scheme: "http",
            name: "localhost".into(),
            path: String::new(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Ok(port) = text.parse() {
            return (port > 0).then(|| Self::of_port("localhost", port));
        }
        let lower = text.to_ascii_lowercase();
        let (scheme, usual, rest) = if lower.starts_with("http://") {
            ("http", Some(80), &text[7..])
        } else if lower.starts_with("https://") {
            ("https", Some(443), &text[8..])
        } else {
            ("http", None, text)
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (host, path) = rest.split_at(end);
        // A name and a password come before the host.
        let host = host.rsplit('@').next()?;
        let (host, port) = match host.strip_prefix('[') {
            Some(host) => {
                let (host, port) = host.split_once(']')?;
                (host, port.strip_prefix(':'))
            }
            None => match host.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (host, None),
            },
        };
        let port = match port {
            Some(port) => port.parse().ok()?,
            None => usual?,
        };
        let is_name = |letter: char| letter.is_ascii_alphanumeric() || "-_.:".contains(letter);
        if host.is_empty() || port == 0 || !host.chars().all(is_name) {
            return None;
        }
        let host = host.to_ascii_lowercase();
        let name = match host.ends_with(".localhost") {
            true => host.clone(),
            false => "localhost".into(),
        };
        let path = match path.starts_with('/') || path.is_empty() {
            true => path.to_owned(),
            false => format!("/{path}"),
        };
        Some(Self {
            host: match is_loopback(&host) {
                true => "localhost".into(),
                false => host,
            },
            port,
            scheme,
            name,
            path,
        })
    }

    /// A web address of the computer that shows it.
    pub fn of_loopback(address: &str) -> Option<Self> {
        let is_web = address.to_ascii_lowercase().starts_with("http");
        Self::parse(address).filter(|address| is_web && address.host == "localhost")
    }

    /// Where the browser goes, once the port is open here with this number.
    pub fn link(&self, port: u16) -> String {
        format!("{}://{}:{port}{}", self.scheme, self.name, self.path)
    }
}

fn is_loopback(host: &str) -> bool {
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    // Programs that listen for everyone show `0.0.0.0`.
    host.parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
        || host.parse() == Ok(Ipv4Addr::UNSPECIFIED)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<(String, u16, String)> {
        let address = Address::parse(text)?;
        Some((address.host.clone(), address.port, address.link(9000)))
    }

    #[test]
    fn a_port_is_enough() {
        let read = |text| read(text).unwrap();
        let link = "http://localhost:9000";
        assert_eq!(read("5173"), ("localhost".into(), 5173, link.into()));
        assert_eq!(read(" db.lan:5432 "), ("db.lan".into(), 5432, link.into()));
        assert_eq!(
            read("https://127.0.0.1:8443/a?b=c#d"),
            (
                "localhost".into(),
                8443,
                "https://localhost:9000/a?b=c#d".into()
            )
        );
        assert_eq!(read("http://[::1]:3000").0, "localhost");
        assert_eq!(read("http://0.0.0.0:80?a").2, "http://localhost:9000/?a");
        let own_name = "http://shop.localhost:9000/";
        assert_eq!(read("http://shop.localhost:3000/").2, own_name);
        assert_eq!(read("http://localhost").1, 80);
    }

    #[test]
    fn anything_else_is_not_an_address() {
        for text in [
            "", "0", "70000", "db.lan", "a b:80", ":80", "ssh://a", "a:b",
        ] {
            assert_eq!(read(text), None, "{text:?}");
        }
    }

    #[test]
    fn only_addresses_of_the_server_itself_need_a_tunnel() {
        let is_own = |address: &str| Address::of_loopback(address).is_some();
        assert!(is_own("http://localhost:3000/"));
        assert!(is_own("https://127.0.0.2:3000/"));
        assert!(!is_own("https://example.com/"));
        assert!(!is_own("http://localhost.example.com:3000/"));
        assert!(!is_own("http://localhost@example.com/"));
        assert!(!is_own("mailto:me@localhost"));
    }
}
