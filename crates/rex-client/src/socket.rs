//! WebSockets over the server's Unix socket.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::net::UnixStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::{Error, Result};

pub(crate) type Socket = WebSocketStream<UnixStream>;

/// How long the server may take to open a connection.
pub(crate) const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// A quiet connection gets a ping this often.
pub(crate) const PING_EVERY: Duration = Duration::from_secs(25);
/// After this many pings without any answer, the connection is lost.
pub(crate) const MAX_SILENCE: u32 = 3;

/// Opens a WebSocket on the server and checks that the server runs as the same user.
/// Fails when a message is larger than `limits` allow.
pub(crate) async fn open(
    path: &Path,
    endpoint: &str,
    subprotocol: &'static str,
    limits: WebSocketConfig,
) -> Result<Socket> {
    let opening = async {
        let stream = UnixStream::connect(path).await?;
        if stream.peer_cred()?.uid() != rustix::process::getuid().as_raw() {
            return Err(Error::WrongUser);
        }
        // Only the path is used: the socket already leads to the server.
        let url = format!("ws://rex{endpoint}");
        let mut request = url.into_client_request().map_err(handshake_error)?;
        request.headers_mut().insert(
            SEC_WEBSOCKET_PROTOCOL,
            HeaderValue::from_static(subprotocol),
        );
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

fn handshake_error(error: tokio_tungstenite::tungstenite::Error) -> Error {
    use tokio_tungstenite::tungstenite::Error as WsError;
    match error {
        WsError::Io(error) => error.into(),
        WsError::Http(response) => {
            Error::Unreachable(format!("HTTP status {}", response.status().as_u16()))
        }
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
