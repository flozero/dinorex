use super::*;
use crate::address::Address;

fn finder(address: &str) -> Finder {
    match Address::read(address) {
        Ok(Address::Web(address)) => Finder::new(address),
        other => panic!("{other:?}"),
    }
}

fn attempts(finder: &Finder) -> Vec<Vec<(bool, u16)>> {
    let mut groups = Vec::new();
    for sites in finder.attempts() {
        groups.push(sites.iter().map(|site| (site.secure, site.port)).collect());
    }
    groups
}

#[test]
fn a_bare_name_tries_https_first_on_both_ports() {
    let finder = finder("studio.example");
    assert_eq!(
        attempts(&finder),
        [vec![(true, 443), (true, 7297)], vec![(false, 7297)]]
    );
    // Once it had HTTPS, HTTP is not tried any more.
    finder.was_secure.store(true, Ordering::Relaxed);
    assert_eq!(attempts(&finder), [vec![(true, 443), (true, 7297)]]);
}

#[test]
fn https_never_becomes_http() {
    assert_eq!(
        attempts(&finder("https://box")),
        [vec![(true, 443), (true, 7297)]]
    );
    assert_eq!(attempts(&finder("https://box:9000")), [vec![(true, 9000)]]);
    assert_eq!(
        attempts(&finder("box/rex")),
        [vec![(true, 443), (true, 7297)]]
    );
    assert_eq!(
        attempts(&finder("box:9000")),
        [vec![(true, 9000)], vec![(false, 9000)]]
    );
    assert_eq!(attempts(&finder("http://box:9000")), [vec![(false, 9000)]]);
}

#[test]
fn a_bad_certificate_stops_the_search() {
    assert!(!can_be_http(&Error::Certificate("it has expired".into())));
    assert!(!can_be_http(&Error::HttpStatus(403)));
    assert!(can_be_http(&Error::NotSecure));
    assert!(can_be_http(&Error::ServerNotRunning));
}

mod https {
    use std::sync::Arc;

    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};

    use super::super::tls;
    use super::*;

    /// Answers with the certificate of `name`. Returns its port and the certificate.
    async fn serve(name: &str) -> (u16, CertificateDer<'static>) {
        let made = rcgen::generate_simple_self_signed([name.to_owned()]).unwrap();
        let certificate = made.cert.der().clone();
        let key = PrivateKeyDer::try_from(made.signing_key.serialize_der()).unwrap();
        let provider = tokio_rustls::rustls::crypto::aws_lc_rs::default_provider();
        let config = ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate.clone()], key)
            .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let _ = acceptor.accept(stream).await;
            }
        });
        (port, certificate)
    }

    async fn reach(port: u16, name: &str, trusted: Vec<CertificateDer<'static>>) -> Result<()> {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let config = tls::config(trusted).unwrap();
        tls::connect_with(config, name, stream).await.map(|_| ())
    }

    #[tokio::test]
    async fn only_a_good_certificate_opens() {
        let (port, certificate) = serve("studio.example").await;
        let trusted = vec![certificate];
        assert_eq!(reach(port, "studio.example", trusted.clone()).await, Ok(()));
        let other = reach(port, "other.example", trusted).await;
        assert_eq!(
            other,
            Err(Error::Certificate("it is for another name".into()))
        );
        let unknown = reach(port, "studio.example", Vec::new()).await;
        assert!(matches!(unknown, Err(Error::Certificate(_))), "{unknown:?}");
    }

    #[tokio::test]
    async fn a_server_without_https_is_told_apart() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let answer = b"HTTP/1.1 400 Bad Request\r\n\r\n";
            tokio::io::AsyncWriteExt::write_all(&mut stream, answer)
                .await
                .unwrap();
        });
        assert_eq!(
            reach(port, "studio.example", Vec::new()).await,
            Err(Error::NotSecure)
        );
    }
}
