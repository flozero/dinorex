//! HTTPS, with the certificates that this computer trusts.

use std::sync::Arc;

use tokio::net::TcpStream;
use tokio::sync::OnceCell;
use tokio::task::spawn_blocking;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{self, ClientConfig, RootCertStore};

use crate::{Error, Result};

pub(super) async fn connect(host: &str, stream: TcpStream) -> Result<TlsStream<TcpStream>> {
    // Reading the certificates of the system takes a moment: once, and only when they are needed.
    static CONFIG: OnceCell<Arc<ClientConfig>> = OnceCell::const_new();
    let config = CONFIG.get_or_try_init(async || {
        let load = spawn_blocking(|| config(rustls_native_certs::load_native_certs().certs));
        load.await.map_err(|_| Error::Closed)?
    });
    connect_with(config.await?.clone(), host, stream).await
}

pub(super) fn config(trusted: Vec<CertificateDer<'static>>) -> Result<Arc<ClientConfig>> {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(trusted);
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder =
        ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions();
    let builder = builder.map_err(|error| Error::Unreachable(error.to_string()))?;
    let mut config = builder.with_root_certificates(roots).with_no_client_auth();
    // A proxy that picks HTTP/2 could not open a WebSocket.
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

pub(super) async fn connect_with(
    config: Arc<ClientConfig>,
    host: &str,
    stream: TcpStream,
) -> Result<TlsStream<TcpStream>> {
    let name = ServerName::try_from(host.to_owned());
    let name = name.map_err(|_| Error::Unreachable("no certificate has such a name".into()))?;
    let connected = TlsConnector::from(config).connect(name, stream).await;
    connected.map_err(|error| failure(&error))
}

fn failure(error: &std::io::Error) -> Error {
    let inner = error.get_ref().and_then(|inner| inner.downcast_ref());
    match inner {
        Some(rustls::Error::InvalidCertificate(why)) => Error::Certificate(reason(why)),
        // Such as a server that only speaks HTTP.
        _ => Error::NotSecure,
    }
}

fn reason(why: &rustls::CertificateError) -> String {
    use rustls::CertificateError::*;
    match why {
        Expired | ExpiredContext { .. } => "it has expired",
        NotValidYet | NotValidYetContext { .. } => "it is not valid yet",
        NotValidForName | NotValidForNameContext { .. } => "it is for another name",
        UnknownIssuer => "this computer does not trust who signed it",
        Revoked => "it was revoked",
        _ => "it is not valid",
    }
    .into()
}
