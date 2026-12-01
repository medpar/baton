//! Networking for Baton.
//!
//! - [`Identity`]: a device id plus an Ed25519 key and self-signed certificate,
//!   created on first run. Peers pin each other's certificate fingerprint
//!   when they pair.
//! - [`Net`]: one QUIC endpoint that both listens and dials. TLS 1.3 accepts
//!   any certificate during the handshake (signatures are still verified);
//!   the engine then admits a link only if its fingerprint belongs to a paired
//!   computer, or runs the pairing ceremony with it.
//! - [`LinkHandle`]: the streams of one connection (control, input, clipboard).
//! - [`Discovery`]: mDNS advertisement and browsing on the local network.

mod discovery;
mod identity;
mod link;
mod tls;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use baton_core::protocol;
use tokio::sync::mpsc;

pub use discovery::{Discovery, DiscoveryEvent, Found};
pub use identity::Identity;
pub use link::{InputSink, LinkEvent, LinkHandle, spawn_link};

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("TLS: {0}")]
    Tls(String),
    #[error("certificate: {0}")]
    Cert(String),
    #[error("connect: {0}")]
    Connect(String),
    #[error("connection: {0}")]
    Connection(#[from] quinn::ConnectionError),
    #[error("timed out")]
    Timeout,
    #[error("discovery: {0}")]
    Discovery(String),
    #[error("protocol: {0}")]
    Protocol(String),
}

/// A freshly established connection, before the engine decides what it is.
pub struct Link {
    pub id: u64,
    pub conn: quinn::Connection,
    /// SHA-256 fingerprint of the peer certificate.
    pub fingerprint: String,
    pub remote: SocketAddr,
    /// `true` when this side dialed.
    pub outbound: bool,
}

/// QUIC endpoint shared by listening and dialing.
pub struct Net {
    endpoint: quinn::Endpoint,
    next_id: Arc<AtomicU64>,
    port: u16,
}

fn transport() -> Arc<quinn::TransportConfig> {
    let mut t = quinn::TransportConfig::default();
    t.keep_alive_interval(Some(Duration::from_millis(1000)));
    t.max_idle_timeout(Some(
        Duration::from_secs(6)
            .try_into()
            .expect("valid idle timeout"),
    ));
    t.initial_rtt(Duration::from_millis(20));
    t.max_concurrent_uni_streams(64u32.into());
    t.max_concurrent_bidi_streams(4u32.into());
    Arc::new(t)
}

impl Net {
    /// Bind on `port` (falling back to an ephemeral port when it is taken)
    /// and start accepting. Accepted links arrive on the returned channel.
    pub fn bind(
        identity: &Identity,
        port: u16,
    ) -> Result<(Arc<Net>, mpsc::UnboundedReceiver<Link>), NetError> {
        let (mut server, mut client) = tls::configs(identity)?;
        server.transport_config(transport());
        client.transport_config(transport());
        let mut endpoint = match quinn::Endpoint::server(
            server.clone(),
            SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
        ) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("port {port} unavailable ({e}); using an ephemeral port");
                quinn::Endpoint::server(server, SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)))?
            }
        };
        endpoint.set_default_client_config(client);
        let port = endpoint.local_addr()?.port();
        let next_id = Arc::new(AtomicU64::new(1));
        let (tx, rx) = mpsc::unbounded_channel();
        let ep = endpoint.clone();
        let ids = next_id.clone();
        tokio::spawn(async move {
            while let Some(incoming) = ep.accept().await {
                let tx = tx.clone();
                let ids = ids.clone();
                tokio::spawn(async move {
                    let remote = incoming.remote_address();
                    match tokio::time::timeout(Duration::from_secs(5), incoming).await {
                        Ok(Ok(conn)) => match tls::peer_fingerprint(&conn) {
                            Some(fp) => {
                                let id = ids.fetch_add(1, Ordering::Relaxed);
                                let _ = tx.send(Link {
                                    id,
                                    conn,
                                    fingerprint: fp,
                                    remote,
                                    outbound: false,
                                });
                            }
                            None => conn.close(1u32.into(), b"no certificate"),
                        },
                        Ok(Err(e)) => tracing::debug!("incoming from {remote} failed: {e}"),
                        Err(_) => tracing::debug!("incoming from {remote} timed out"),
                    }
                });
            }
        });
        Ok((
            Arc::new(Net {
                endpoint,
                next_id,
                port,
            }),
            rx,
        ))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Dial `addr`. The returned link is not trusted yet: check its fingerprint.
    pub async fn connect(&self, addr: SocketAddr) -> Result<Link, NetError> {
        let connecting = self
            .endpoint
            .connect(addr, "baton")
            .map_err(|e| NetError::Connect(e.to_string()))?;
        let conn = tokio::time::timeout(Duration::from_secs(4), connecting)
            .await
            .map_err(|_| NetError::Timeout)??;
        let fingerprint = tls::peer_fingerprint(&conn)
            .ok_or_else(|| NetError::Cert("peer sent no certificate".into()))?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        Ok(Link {
            id,
            conn,
            fingerprint,
            remote: addr,
            outbound: true,
        })
    }

    pub fn close(&self) {
        self.endpoint.close(0u32.into(), b"bye");
    }
}

/// Parse "host:port" or "host" (default port) into socket addresses.
pub async fn resolve(addr: &str, default_port: u16) -> Vec<SocketAddr> {
    let s = addr.trim();
    if s.is_empty() {
        return Vec::new();
    }
    if let Ok(sa) = s.parse::<SocketAddr>() {
        return vec![sa];
    }
    if let Ok(ip) = s.parse::<std::net::IpAddr>() {
        return vec![SocketAddr::new(ip, default_port)];
    }
    let with_port = if s
        .rsplit_once(':')
        .is_some_and(|(_, p)| p.parse::<u16>().is_ok())
    {
        s.to_string()
    } else {
        format!("{s}:{default_port}")
    };
    match tokio::net::lookup_host(with_port).await {
        Ok(it) => it.filter(|a| a.is_ipv4()).collect(),
        Err(_) => Vec::new(),
    }
}

pub use protocol::ALPN;

#[cfg(test)]
mod tests {
    use super::*;
    use baton_core::keys::k;
    use baton_core::protocol::{Control, Hello, Input, Os};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn two_endpoints_exchange_control_input_and_clipboard() {
        let da = tempfile::tempdir().unwrap();
        let db = tempfile::tempdir().unwrap();
        let ia = Identity::load_or_create(da.path()).unwrap();
        let ib = Identity::load_or_create(db.path()).unwrap();
        assert_ne!(ia.fingerprint, ib.fingerprint);
        // Same identity reloads.
        assert_eq!(
            Identity::load_or_create(da.path()).unwrap().fingerprint,
            ia.fingerprint
        );

        let (na, _ra) = Net::bind(&ia, 0).unwrap();
        let (nb, mut rb) = Net::bind(&ib, 0).unwrap();
        let addr: SocketAddr = format!("127.0.0.1:{}", nb.port()).parse().unwrap();
        let la = na.connect(addr).await.unwrap();
        assert_eq!(la.fingerprint, ib.fingerprint);

        let (eva_tx, mut eva) = mpsc::unbounded_channel();
        let ha = spawn_link(la, eva_tx, None);
        ha.send(Control::Hello(Hello {
            protocol: 1,
            device_id: ia.device_id.clone(),
            name: "A".into(),
            os: Os::Macos,
            app_version: "t".into(),
        }));

        let lb = tokio::time::timeout(Duration::from_secs(5), rb.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lb.fingerprint, ia.fingerprint);
        assert!(!lb.outbound);
        let (evb_tx, mut evb) = mpsc::unbounded_channel();
        let (sink_tx, sink_rx) = std::sync::mpsc::channel();
        let hb = spawn_link(lb, evb_tx, Some(sink_tx));

        let (_, ev) = tokio::time::timeout(Duration::from_secs(5), evb.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(ev, LinkEvent::Control(Control::Hello(h)) if h.name == "A"));

        hb.send(Control::Ping { nonce: 9 });
        let (_, ev) = tokio::time::timeout(Duration::from_secs(5), eva.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(ev, LinkEvent::Control(Control::Ping { nonce: 9 })));

        ha.send_input(Input::Key {
            key: k::A,
            down: true,
        });
        ha.send_input(Input::Key {
            key: k::A,
            down: false,
        });
        let first = tokio::task::spawn_blocking(move || {
            let a = sink_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let b = sink_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            (a, b)
        })
        .await
        .unwrap();
        assert_eq!(
            first,
            (
                Input::Key {
                    key: k::A,
                    down: true
                },
                Input::Key {
                    key: k::A,
                    down: false
                }
            )
        );

        ha.send_clipboard(baton_core::protocol::ClipboardItem {
            text: Some("hola".into()),
            ..Default::default()
        });
        loop {
            let (_, ev) = tokio::time::timeout(Duration::from_secs(5), evb.recv())
                .await
                .unwrap()
                .unwrap();
            if let LinkEvent::Clipboard(c) = ev {
                assert_eq!(c.text.as_deref(), Some("hola"));
                break;
            }
        }

        ha.close("test done");
        loop {
            let (_, ev) = tokio::time::timeout(Duration::from_secs(8), evb.recv())
                .await
                .unwrap()
                .unwrap();
            if matches!(ev, LinkEvent::Closed(_)) {
                break;
            }
        }
        assert!(ha.is_closed());
    }

    #[tokio::test]
    async fn resolve_forms() {
        assert_eq!(
            resolve("10.0.0.2", 47833).await,
            vec!["10.0.0.2:47833".parse().unwrap()]
        );
        assert_eq!(
            resolve("10.0.0.2:9", 47833).await,
            vec!["10.0.0.2:9".parse().unwrap()]
        );
        assert!(resolve("", 1).await.is_empty());
        assert!(!resolve("localhost", 5).await.is_empty());
    }
}
