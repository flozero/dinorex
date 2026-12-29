//! WebSockets to the server.

use std::path::PathBuf;
use std::time::Duration;

use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::dial::{Stream, Way};
use crate::{Error, Result};

pub(crate) type Socket = WebSocketStream<Box<dyn Stream>>;

/// Before the name of an account, for a server that has several.
const AS_ACCOUNT: &str = "rex.as.";

/// How long the server may take to open a connection.
pub(crate) const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// A quiet connection gets a ping this often.
pub(crate) const PING_EVERY: Duration = Duration::from_secs(25);
/// After this many pings without any answer, the connection is lost.
pub(crate) const MAX_SILENCE: u32 = 3;

/// Opens a WebSocket on the server. Fails when a message is larger than `limits` allow.
pub(crate) async fn open(
    way: &Way,
    endpoint: &str,
    subprotocol: &'static str,
    limits: WebSocketConfig,
) -> Result<Socket> {
    let opening = async {
        let stream = way.connect().await?;
        let request = request(way, endpoint, subprotocol)?;
        let (socket, _) =
            tokio_tungstenite::client_async_with_config(request, stream, Some(limits))
                .await
                .map_err(handshake_error)?;
        Ok(socket)
    };
    match tokio::time::timeout(OPEN_TIMEOUT, opening).await {
        Ok(result) => result,
        Err(_) => Err(Error::Unreachable("no answer in time".into())),
    }
}

fn request(way: &Way, endpoint: &str, subprotocol: &str) -> Result<Request> {
    let (host, path, account) = match way {
        // The socket already leads to the server: the name does not count.
        Way::Socket(_) => ("rex".into(), "", None),
        Way::Web(site) => (site.authority(), &*site.path, site.account.as_ref()),
    };
    let url = format!("ws://{host}{path}{endpoint}");
    let mut request = url.into_client_request().map_err(handshake_error)?;
    let protocols = match account {
        Some(account) => format!("{subprotocol},{AS_ACCOUNT}{account}"),
        None => subprotocol.to_owned(),
    };
    let protocols = HeaderValue::from_str(&protocols);
    let protocols = protocols.map_err(|_| Error::Unreachable("the account is not valid".into()))?;
    request
        .headers_mut()
        .insert(SEC_WEBSOCKET_PROTOCOL, protocols);
    Ok(request)
}

fn handshake_error(error: tokio_tungstenite::tungstenite::Error) -> Error {
    use tokio_tungstenite::tungstenite::Error as WsError;
    match error {
        WsError::Io(error) => error.into(),
        WsError::Http(response) => Error::HttpStatus(response.status().as_u16()),
        _ => Error::Unreachable("the WebSocket handshake failed".into()),
    }
}

/// The socket of the user's server: `$REX_SOCK`, else the usual place.
pub fn default_socket() -> PathBuf {
    if let Some(socket) = std::env::var_os("REX_SOCK") {
        let socket = PathBuf::from(socket);
        return match socket
            .to_str()
            .and_then(|text| text.strip_prefix("unix://"))
        {
            Some(path) => path.into(),
            None => socket,
        };
    }
    let runtime = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(folder) => PathBuf::from(folder),
        None => format!("/run/user/{}", rustix::process::getuid().as_raw()).into(),
    };
    runtime.join("rex/server.sock")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dial::Site;

    #[test]
    fn a_request_names_the_site_and_the_account() {
        let site = Site {
            secure: true,
            account: Some("alice".into()),
            host: "studio.example".into(),
            port: 443,
            path: "/rex".into(),
        };
        let asked = request(&Way::Web(site.clone()), "/api/data", "p.v1").unwrap();
        assert_eq!(asked.uri().path(), "/rex/api/data");
        assert_eq!(asked.headers()["host"], "studio.example");
        assert_eq!(asked.headers()[SEC_WEBSOCKET_PROTOCOL], "p.v1,rex.as.alice");
        let other = Site {
            account: None,
            host: "fd7a::1".into(),
            port: 7297,
            ..site
        };
        let asked = request(&Way::Web(other), "/api/data", "p.v1").unwrap();
        assert_eq!(asked.headers()["host"], "[fd7a::1]:7297");
        assert_eq!(asked.headers()[SEC_WEBSOCKET_PROTOCOL], "p.v1");
    }
}
