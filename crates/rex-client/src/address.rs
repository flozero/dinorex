//! Where a server is, as people write it.
//!
//! An address can come from anywhere, such as a file or a pasted text. Everything here is checked
//! once, in `Address::read`, so that no part of it can be an option of `ssh`, a command of a shell
//! or a line of a request.

use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Address {
    /// A Unix socket of this computer.
    Socket(PathBuf),
    Web(WebAddress),
    Ssh(SshAddress),
    /// An address of a network plugin of Rex, such as `foo://studio`. The `rex` command knows
    /// what to do with it.
    Plugin(PluginAddress),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WebAddress {
    /// `None`: HTTPS, then HTTP when nothing at the address speaks HTTPS.
    pub(crate) secure: Option<bool>,
    /// The account of a server that has several.
    pub(crate) account: Option<String>,
    pub(crate) host: String,
    pub(crate) port: Option<u16>,
    /// Empty, or starts with `/` and does not end with it.
    pub(crate) path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SshAddress {
    pub(crate) user: Option<String>,
    /// Can be a name of the user's ssh configuration.
    pub(crate) host: String,
    pub(crate) port: Option<u16>,
    /// The socket of the server over there. `None`: ask `rex` where it is.
    pub(crate) socket: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PluginAddress(String);

/// Why a text is not an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("type an address")]
    Empty,
    #[error("the host name is missing or has characters that no host name has")]
    Host,
    #[error("the port must be a number from 1 to 65535")]
    Port,
    #[error("the account has characters that no account has")]
    Account,
    #[error("the path has characters that no path has")]
    Path,
    #[error("ssh cannot carry a path with signs such as : ~ or %")]
    SshPath,
    #[error("a password does not belong in an address")]
    Password,
}

type Result<T> = std::result::Result<T, AddressError>;

impl Address {
    pub fn read(text: &str) -> Result<Address> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        if text.starts_with('/') {
            return socket(text);
        }
        let Some((scheme, rest)) = text.split_once("://") else {
            return Ok(Address::Web(web(None, text)?));
        };
        match scheme.to_ascii_lowercase().as_str() {
            "unix" => socket(rest),
            "https" => Ok(Address::Web(web(Some(true), rest)?)),
            "http" => Ok(Address::Web(web(Some(false), rest)?)),
            "ssh" => Ok(Address::Ssh(ssh(rest)?)),
            scheme if is_scheme(scheme) => plugin(scheme, rest),
            _ => Err(AddressError::Host),
        }
    }

    /// This address once its server has answered with HTTPS: the next client must not speak to it
    /// in the clear. `None` when it says already what to use.
    pub fn with_https(&self) -> Option<Address> {
        match self {
            Address::Web(web) if web.secure.is_none() => Some(Address::Web(WebAddress {
                secure: Some(true),
                ..web.clone()
            })),
            _ => None,
        }
    }

    /// The name of the other computer, to show before the user gives one.
    pub fn name(&self) -> String {
        match self {
            Address::Socket(path) => path.display().to_string(),
            Address::Web(web) => web.host.clone(),
            Address::Ssh(ssh) => ssh.host.clone(),
            Address::Plugin(plugin) => {
                let (_, rest) = plugin.0.split_once("://").unwrap_or_default();
                rest.to_owned()
            }
        }
    }
}

impl From<&Path> for Address {
    fn from(path: &Path) -> Self {
        Address::Socket(path.to_owned())
    }
}

impl From<PathBuf> for Address {
    fn from(path: PathBuf) -> Self {
        Address::Socket(path)
    }
}

impl PluginAddress {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl SshAddress {
    /// The computer alone, as `rex server install` wants it.
    pub fn without_socket(&self) -> String {
        let computer = Self {
            socket: None,
            ..self.clone()
        };
        Address::Ssh(computer).to_string()
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Address::Socket(path) => write!(f, "unix://{}", path.display()),
            Address::Web(web) => {
                match web.secure {
                    Some(true) => f.write_str("https://")?,
                    Some(false) => f.write_str("http://")?,
                    None => {}
                }
                write_place(f, &web.account, &web.host, web.port)?;
                f.write_str(&web.path)
            }
            Address::Ssh(ssh) => {
                f.write_str("ssh://")?;
                write_place(f, &ssh.user, &ssh.host, ssh.port)?;
                f.write_str(ssh.socket.as_deref().unwrap_or_default())
            }
            Address::Plugin(plugin) => f.write_str(&plugin.0),
        }
    }
}

fn write_place(
    f: &mut fmt::Formatter<'_>,
    account: &Option<String>,
    host: &str,
    port: Option<u16>,
) -> fmt::Result {
    if let Some(account) = account {
        write!(f, "{account}@")?;
    }
    f.write_str(&bracketed(host))?;
    match port {
        Some(port) => write!(f, ":{port}"),
        None => Ok(()),
    }
}

/// The host as it stands before a port.
pub(crate) fn bracketed(host: &str) -> String {
    match host.contains(':') {
        true => format!("[{host}]"),
        false => host.to_owned(),
    }
}

fn socket(path: &str) -> Result<Address> {
    if !path.starts_with('/') || path.chars().any(char::is_control) {
        return Err(AddressError::Path);
    }
    Ok(Address::Socket(path.into()))
}

fn web(secure: Option<bool>, text: &str) -> Result<WebAddress> {
    let (place, path) = split_path(text);
    let path = path.trim_end_matches('/');
    let is_plain = |c: char| c.is_ascii_graphic() && !"?#\"<>\\^`{|}".contains(c);
    if !path.chars().all(is_plain) {
        return Err(AddressError::Path);
    }
    let (account, host, port) = place_of(place)?;
    // It travels as a word of a header.
    let is_word = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
    if account
        .as_ref()
        .is_some_and(|name| !name.chars().all(is_word))
    {
        return Err(AddressError::Account);
    }
    // An address with a path is one of a proxy, and those have HTTPS.
    let secure = secure.or((!path.is_empty()).then_some(true));
    Ok(WebAddress {
        secure,
        account,
        host,
        port,
        path: path.to_owned(),
    })
}

fn ssh(text: &str) -> Result<SshAddress> {
    let (place, path) = split_path(text);
    if !path.is_empty() && !is_plain_path(path) {
        return Err(AddressError::SshPath);
    }
    let (user, host, port) = place_of(place)?;
    let is_user = |c: char| c.is_ascii_alphanumeric() || "._-+@".contains(c);
    let is_good = |user: &String| !user.starts_with('-') && user.chars().all(is_user);
    if !user.as_ref().is_none_or(is_good) {
        return Err(AddressError::Account);
    }
    Ok(SshAddress {
        user,
        host,
        port,
        socket: (path.len() > 1).then(|| path.to_owned()),
    })
}

/// Whether `ssh` carries this path as it is. It puts variables and names of this computer in place
/// of `${A}` and `%d`, even when the path comes from another one.
pub(crate) fn is_plain_path(path: &str) -> bool {
    let is_plain = |c: char| c.is_alphanumeric() || "/._-+=@, ".contains(c);
    path.starts_with('/') && path.chars().all(is_plain)
}

fn plugin(scheme: &str, rest: &str) -> Result<Address> {
    let is_plain = |c: char| c.is_ascii_graphic() && !"\"'`\\$;|<>(){}".contains(c);
    if rest.is_empty() || rest.starts_with('-') || !rest.chars().all(is_plain) {
        return Err(AddressError::Host);
    }
    Ok(Address::Plugin(PluginAddress(format!("{scheme}://{rest}"))))
}

fn is_scheme(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
}

/// What is before the first slash, and the rest with it.
fn split_path(text: &str) -> (&str, &str) {
    text.split_at(text.find('/').unwrap_or(text.len()))
}

/// `[ACCOUNT@]HOST[:PORT]`
fn place_of(text: &str) -> Result<(Option<String>, String, Option<u16>)> {
    // The last one: the account of a Windows domain can have its own.
    let (account, place) = match text.rsplit_once('@') {
        Some((account, place)) => (Some(account), place),
        None => (None, text),
    };
    match account {
        Some("") => return Err(AddressError::Account),
        Some(account) if account.contains(':') => return Err(AddressError::Password),
        _ => {}
    }
    let (host, port) = split_port(place)?;
    if !is_host(host) {
        return Err(AddressError::Host);
    }
    Ok((account.map(str::to_owned), host.to_owned(), port))
}

fn split_port(place: &str) -> Result<(&str, Option<u16>)> {
    let (host, port) = if let Some(inside) = place.strip_prefix('[') {
        let (host, rest) = inside.split_once(']').ok_or(AddressError::Host)?;
        if !host.contains(':') || !(rest.is_empty() || rest.starts_with(':')) {
            return Err(AddressError::Host);
        }
        (host, rest.strip_prefix(':'))
    } else if place.matches(':').count() > 1 {
        // An IPv6 address without its brackets has no port.
        (place, None)
    } else {
        match place.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (place, None),
        }
    };
    let port = match port {
        Some(port) => match port.parse::<u16>() {
            Ok(port @ 1..) => Some(port),
            _ => return Err(AddressError::Port),
        },
        None => None,
    };
    Ok((host, port))
}

fn is_host(host: &str) -> bool {
    if host.contains(':') {
        return host.parse::<std::net::Ipv6Addr>().is_ok();
    }
    let is_part = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    !host.is_empty()
        && !host.starts_with(['-', '.'])
        && host.len() < 254
        && host.chars().all(is_part)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Address {
        Address::read(text).unwrap_or_else(|error| panic!("{text}: {error}"))
    }

    #[test]
    fn an_address_is_written_as_it_was_read() {
        for text in [
            "studio.example",
            "studio.example:7300",
            "alice@studio.example",
            "https://studio.example",
            "https://root@studio.example:8443/rex",
            "http://[fd7a::1]:7297",
            "ssh://my_box",
            "ssh://alice@studio.example:2222",
            "ssh://studio.example/run/rex/a socket.sock",
            "unix:///tmp/my folder/rex.sock",
            "foo://studio",
        ] {
            assert_eq!(read(text).to_string(), text);
        }
        assert_eq!(read(" /tmp/rex.sock ").to_string(), "unix:///tmp/rex.sock");
        assert_eq!(read("SSH://box/").to_string(), "ssh://box");
        assert_eq!(read("fd7a::1").to_string(), "[fd7a::1]");
    }

    #[test]
    fn an_address_with_a_path_has_https() {
        let secure = |text| match read(text) {
            Address::Web(web) => web.secure,
            other => panic!("{other}"),
        };
        assert_eq!(secure("studio.example"), None);
        assert_eq!(secure("studio.example/"), None);
        assert_eq!(secure("studio.example/rex"), Some(true));
        assert_eq!(secure("http://studio.example/rex"), Some(false));
    }

    #[test]
    fn nothing_can_be_an_option_or_a_command() {
        for text in [
            "ssh://-oProxyCommand=touch",
            "ssh://-oProxyCommand=touch@box",
            "ssh://box;id",
            "ssh://$(id)",
            "ssh://a b",
            "ssh://`id`@box",
            "ssh://box%h",
            "ssh://box\n",
            "ssh://box/a\nb",
            "ssh://box/run/${HOME}.sock",
            "ssh://box/run/%d.sock",
            "ssh://box/run/a:b.sock",
            "ssh://",
            "ssh://@box",
            "-S",
            "--help",
            "foo://-x",
            "foo://$(id)",
            "foo://a b",
            "f o://a",
            "https://box/a b",
            "https://box/\r\nHost: other",
            "https://a,rex.as.root@box",
            "https://[::1",
            "https://[box]",
            "unix://rex.sock",
        ] {
            // The spaces at the ends are only trimmed.
            if text.trim() == text {
                assert!(Address::read(text).is_err(), "{text}");
            }
        }
        assert_eq!(read("ssh://box\n").to_string(), "ssh://box");
    }

    #[test]
    fn says_what_is_wrong() {
        let error = |text| Address::read(text).unwrap_err();
        assert_eq!(error("  "), AddressError::Empty);
        assert_eq!(error("box:0"), AddressError::Port);
        assert_eq!(error("box:99999"), AddressError::Port);
        assert_eq!(error("ssh://alice:secret@box"), AddressError::Password);
    }

    #[test]
    fn the_name_is_the_one_of_the_computer() {
        assert_eq!(read("ssh://alice@studio:22/run/a.sock").name(), "studio");
        assert_eq!(
            read("https://root@studio.example/x").name(),
            "studio.example"
        );
        assert_eq!(read("foo://studio").name(), "studio");
    }

    #[test]
    fn https_is_kept_for_the_next_client() {
        for (address, kept) in [
            ("box", "https://box"),
            ("box:9000", "https://box:9000"),
            ("[::1]:9000", "https://[::1]:9000"),
        ] {
            let kept_now = read(address).with_https().unwrap();
            assert_eq!(kept_now, read(kept));
            assert_eq!(kept_now.to_string(), kept);
            assert_eq!(kept_now.with_https(), None);
        }
        for address in ["http://box", "box/rex", "ssh://box", "/run/rex.sock"] {
            assert_eq!(read(address).with_https(), None, "{address}");
        }
    }
}
