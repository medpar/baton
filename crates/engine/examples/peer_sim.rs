//! A headless Baton peer for testing the real app on one machine.
//!
//! It runs an engine without hooks or hardware on its own port and data
//! folder, accepts pairing requests automatically, and prints what happens.
//!
//!     cargo run -p baton-engine --example peer_sim -- [port] [name]
//!
//! Pair it from Baton's settings (Computers → Add → 127.0.0.1:<port>).
//! Press Ctrl+C to stop; the real app takes control back immediately.

use std::time::Duration;

use baton_engine::{Command, EngineOptions};

fn main() {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(47900);
    let name = args.next().unwrap_or_else(|| "Simulated PC".into());
    let dir = std::env::temp_dir().join(format!("baton-peer-sim-{port}"));
    std::fs::create_dir_all(&dir).expect("data dir");
    std::fs::write(
        dir.join("config.toml"),
        format!("[general]\nname = \"{name}\"\n[network]\nport = {port}\ndiscovery = true\n[clipboard]\nenabled = false\n"),
    )
    .expect("config");
    let engine = baton_engine::start(EngineOptions {
        data_dir: dir.clone(),
        hardware: false,
        port_override: Some(port),
    })
    .expect("engine");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async move {
        let mut rx = engine.subscribe();
        let mut notices = engine.notices();
        println!("Simulated peer \"{name}\" on 127.0.0.1:{port} (data: {})", dir.display());
        let mut last = String::new();
        loop {
            tokio::select! {
                changed = rx.changed() => {
                    if changed.is_err() { break; }
                    let s = rx.borrow_and_update().clone();
                    if s.pairing.as_ref().is_some_and(|p| p.incoming && !p.local_confirmed) {
                        println!("pairing request, code {} — accepting", s.pairing.as_ref().map(|p| p.code.clone()).unwrap_or_default());
                        engine.send(Command::PairRespond { accept: true });
                    }
                    let line = format!(
                        "active: {}{} | peers: {}",
                        s.active_name,
                        if s.is_active { " (me)" } else { "" },
                        s.peers.iter().map(|p| format!("{}{}", p.name, if p.connected { "✓" } else { "✗" })).collect::<Vec<_>>().join(", ")
                    );
                    if line != last {
                        println!("{line}");
                        last = line;
                    }
                }
                n = notices.recv() => {
                    if let Ok(n) = n { println!("notice: {n:?}"); }
                }
                _ = tokio::time::sleep(Duration::from_secs(3600)) => {}
            }
        }
    });
}
