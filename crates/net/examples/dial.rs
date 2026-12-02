//! Connectivity check: handshake with a Baton instance and wait for its
//! first control message (a paired peer greets with Hello).
//!     cargo run -p baton-net --example dial -- 192.168.1.130:47833 [identity-dir]
use std::time::{Duration, Instant};
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let addr: std::net::SocketAddr = std::env::args()
        .nth(1)
        .expect("address")
        .parse()
        .expect("ip:port");
    let dir = std::env::args()
        .nth(2)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("baton-dial-test"));
    let id = baton_net::Identity::load_or_create(&dir).expect("identity");
    let (net, _rx) = baton_net::Net::bind(&id, 0).expect("bind");
    let t = Instant::now();
    let link = match net.connect(addr).await {
        Ok(l) => l,
        Err(e) => return println!("handshake failed after {:?}: {e}", t.elapsed()),
    };
    println!(
        "handshake OK in {:?} (peer fp {}…)",
        t.elapsed(),
        &link.fingerprint[..12]
    );
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let h = baton_net::spawn_link(link, tx, None);
    // Say nothing: a paired peer opens with Hello on its own only if we dialed
    // it... it waits for our control stream, so open it with a Ping.
    h.send(baton_core::protocol::Control::Ping { nonce: 1 });
    match tokio::time::timeout(Duration::from_secs(4), rx.recv()).await {
        Ok(Some((_, ev))) => println!("first event from peer: {ev:?}"),
        Ok(None) => println!("link ended"),
        Err(_) => println!("no message within 4 s (peer does not treat us as paired)"),
    }
    h.close("dial test");
}
