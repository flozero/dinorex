//! HTTP and HTTPS.

use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::net::{TcpStream, lookup_host};

use super::{Stream, Way, open, tls};
use crate::address::{WebAddress, bracketed};
use crate::socket::Socket;
use crate::{Error, Result};

const HTTPS: u16 = 443;
const HTTP: u16 = 80;
/// The usual port of a Rex server.
const REX: u16 = 7297;

/// One server of the web.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Site {
    pub secure: bool,
    pub account: Option<String>,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Site {
    pub async fn connect(&self) -> Result<Box<dyn Stream>> {
        let stream = connect(&self.host, self.port).await?;
        stream.set_nodelay(true)?;
        match self.secure {
            true => Ok(Box::new(tls::connect(&self.host, stream).await?)),
            false => Ok(Box::new(stream)),
        }
    }

    /// The host for the request, with its port when it is not the usual one.
    pub fn authority(&self) -> String {
        let host = bracketed(&self.host);
        let usual = if self.secure { HTTPS } else { HTTP };
        match self.port == usual {
            true => host,
            false => format!("{host}:{}", self.port),
        }
    }
}

/// Finds which of the possible sites is the server.
pub(super) struct Finder {
    address: WebAddress,
    /// Once the server had HTTPS, it never goes back to HTTP without the user.
    was_secure: AtomicBool,
}

impl Finder {
    pub fn new(address: WebAddress) -> Self {
        Finder {
            address,
            was_secure: AtomicBool::new(false),
        }
    }

    pub async fn open(&self) -> Result<(Socket, Way)> {
        let mut last = Error::Unreachable("no address to try".into());
        for sites in self.attempts() {
            match first(sites).await {
                Ok((socket, way)) => {
                    let secure = matches!(&way, Way::Web(site) if site.secure);
                    self.was_secure.fetch_or(secure, Ordering::Relaxed);
                    return Ok((socket, way));
                }
                Err(error) if can_be_http(&error) => last = error,
                Err(error) => return Err(error),
            }
        }
        Err(last)
    }

    /// The sites to try: all of a group at the same time, then the next group.
    fn attempts(&self) -> Vec<Vec<Site>> {
        let secure = match self.was_secure.load(Ordering::Relaxed) {
            true => Some(true),
            false => self.address.secure,
        };
        let https = self.sites(true, &[HTTPS, REX]);
        match secure {
            Some(true) => vec![https],
            Some(false) => vec![self.sites(false, &[HTTP, REX])],
            None => vec![https, self.sites(false, &[REX])],
        }
    }

    fn sites(&self, secure: bool, usual: &[u16]) -> Vec<Site> {
        let given = self.address.port.as_ref().map(std::slice::from_ref);
        let site = |port: &u16| Site {
            secure,
            account: self.address.account.clone(),
            host: self.address.host.clone(),
            port: *port,
            path: self.address.path.clone(),
        };
        given.unwrap_or(usual).iter().map(site).collect()
    }
}

/// A server with a bad certificate, or one that refuses us, is there: trying it without HTTPS
/// would send what we say in the clear.
fn can_be_http(error: &Error) -> bool {
    error.is_connection() && !matches!(error, Error::Certificate(_) | Error::HttpStatus(_))
}

/// The first site that answers as a Rex server. Else the error that says the most.
async fn first(sites: Vec<Site>) -> Result<(Socket, Way)> {
    let attempts = sites.into_iter().map(|site| open(Way::Web(site)));
    let mut attempts: FuturesUnordered<_> = attempts.collect();
    let mut worst = Error::ServerNotRunning;
    while let Some(attempt) = attempts.next().await {
        match attempt {
            Ok(opened) => return Ok(opened),
            Err(error) if telling(&error) > telling(&worst) => worst = error,
            Err(_) => {}
        }
    }
    Err(worst)
}

fn telling(error: &Error) -> u8 {
    match error {
        Error::ServerNotRunning => 0,
        Error::Unreachable(_) => 1,
        Error::NotSecure => 2,
        Error::HttpStatus(_) => 3,
        _ => 4,
    }
}

/// Tries every address of the host at once: one that does not answer costs nothing.
async fn connect(host: &str, port: u16) -> Result<TcpStream> {
    let found = lookup_host((host, port)).await;
    let found = found.map_err(|_| Error::Unreachable("no computer has this name".into()))?;
    let mut attempts: FuturesUnordered<_> = found.map(TcpStream::connect).collect();
    let mut last = Error::Unreachable("no computer has this name".into());
    while let Some(attempt) = attempts.next().await {
        match attempt {
            Ok(stream) => return Ok(stream),
            Err(error) => last = error.into(),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests;
