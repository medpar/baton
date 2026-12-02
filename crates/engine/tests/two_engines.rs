//! Two engines on loopback: pairing, connection, switching, reconnection.

use std::sync::Arc;
use std::time::Duration;

use baton_engine::{Command, EngineHandle, EngineOptions, Snapshot, Target};

fn engine(dir: &std::path::Path, name: &str) -> EngineHandle {
    std::fs::write(
        dir.join("config.toml"),
        format!("[general]\nname = \"{name}\"\n[network]\ndiscovery = false\n[clipboard]\nenabled = false\n"),
    )
    .unwrap();
    baton_engine::start(EngineOptions {
        data_dir: dir.to_path_buf(),
        hardware: false,
        port_override: Some(0),
    })
    .unwrap()
}

async fn wait(h: &EngineHandle, what: &str, f: impl Fn(&Snapshot) -> bool) -> Arc<Snapshot> {
    let mut rx = h.subscribe();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        {
            let s = rx.borrow_and_update().clone();
            if f(&s) {
                return s;
            }
        }
        if tokio::time::timeout_at(deadline, rx.changed())
            .await
            .is_err()
        {
            panic!(
                "timed out waiting for: {what}\nlast snapshot: {:#?}",
                rx.borrow().peers
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pair_switch_and_reconnect() {
    let da = tempfile::tempdir().unwrap();
    let db = tempfile::tempdir().unwrap();
    let a = engine(da.path(), "Mac");
    let b = engine(db.path(), "PC");
    let sa = wait(&a, "a started", |s| s.this.port != 0).await;
    let sb = wait(&b, "b started", |s| s.this.port != 0).await;
    let (ida, idb) = (sa.this.id.clone(), sb.this.id.clone());

    // Pair A -> B, both confirm the code.
    a.send(Command::Pair {
        address: format!("127.0.0.1:{}", sb.this.port),
    });
    let pa = wait(&a, "a pairing", |s| s.pairing.is_some()).await;
    let pb = wait(&b, "b pairing request", |s| {
        s.pairing.as_ref().is_some_and(|p| p.incoming)
    })
    .await;
    assert_eq!(
        pa.pairing.as_ref().unwrap().code,
        pb.pairing.as_ref().unwrap().code
    );
    b.send(Command::PairRespond { accept: true });
    a.send(Command::PairRespond { accept: true });
    wait(&a, "a paired+connected", |s| {
        s.peers.iter().any(|p| p.id == idb && p.connected)
    })
    .await;
    let sb = wait(&b, "b paired+connected", |s| {
        s.peers.iter().any(|p| p.id == ida && p.connected)
    })
    .await;
    // The initiator places the peer on its right; the responder mirrors it.
    let sa = wait(&a, "side set", |s| {
        s.peers[0].side == Some(baton_core::Side::Right)
    })
    .await;
    wait(&b, "side mirrored", |s| {
        s.peers[0].side == Some(baton_core::Side::Left)
    })
    .await;
    assert_eq!(sa.peers[0].name, "PC");
    assert_eq!(sb.peers[0].name, "Mac");
    assert!(sb.pairing.is_none());

    // Exactly one computer ends up active, and both agree which.
    let s = wait(&a, "a resolved active", |s| {
        s.active == ida || s.active == idb
    })
    .await;
    let active = s.active.clone();
    wait(&b, "b agrees", |s| s.active == active).await;
    let (on, off) = if active == ida { (&a, &b) } else { (&b, &a) };
    let other = if active == ida {
        idb.clone()
    } else {
        ida.clone()
    };

    // Switch to the other computer from the active one.
    on.send(Command::Switch {
        target: Target::Next,
    });
    wait(on, "switched away", |s| {
        s.active == other && s.forwarding_to.is_some()
    })
    .await;
    wait(off, "now active", |s| s.is_active).await;

    // Switch back, requested from the computer that is not active (pull).
    on.send(Command::Switch {
        target: Target::This,
    });
    wait(on, "pulled back", |s| s.is_active).await;
    wait(off, "released", |s| !s.is_active && s.active == active).await;

    // Restart B: A reconnects on its own using the stored address.
    b.send(Command::Shutdown);
    wait(&a, "a sees disconnect", |s| {
        s.peers.iter().all(|p| !p.connected)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Rearranged and reconfigured while B is away: B catches up on reconnect.
    a.send(Command::SetPeer {
        id: idb.clone(),
        patch: baton_engine::PeerPatch {
            side: Some(Some(baton_core::Side::Bottom)),
            ..Default::default()
        },
    });
    let s = wait(&a, "a rearranged", |s| {
        s.peers[0].side == Some(baton_core::Side::Bottom)
    })
    .await;
    let mut cfg = s.config.clone();
    cfg.monitor.enabled = false;
    a.send(Command::SetConfig {
        config: Box::new(cfg),
    });
    wait(&a, "a monitor off", |s| !s.config.monitor.enabled).await;
    // B comes back on a new ephemeral port; tell A the new address.
    let b2 = engine_keep(db.path());
    let sb2 = wait(&b2, "b2 started", |s| s.this.port != 0).await;
    assert_eq!(sb2.this.id, idb, "identity persists");
    a.send(Command::SetPeer {
        id: idb.clone(),
        patch: baton_engine::PeerPatch {
            addresses: Some(vec![format!("127.0.0.1:{}", sb2.this.port)]),
            ..Default::default()
        },
    });
    wait(&a, "a reconnected", |s| s.peers.iter().any(|p| p.connected)).await;
    wait(&b2, "b2 reconnected", |s| {
        s.peers.iter().any(|p| p.connected)
    })
    .await;
    wait(&b2, "layout synced", |s| {
        s.peers[0].side == Some(baton_core::Side::Top)
    })
    .await;
    wait(&b2, "shared settings synced", |s| !s.config.monitor.enabled).await;
    // A keeps its own arrangement (B's older one lost).
    let s = wait(&a, "a unchanged", |s| s.peers[0].connected).await;
    assert_eq!(s.peers[0].side, Some(baton_core::Side::Bottom));

    // A fetches B's log over the link (troubleshooting).
    std::fs::create_dir_all(db.path().join("logs")).unwrap();
    std::fs::write(
        db.path().join("logs").join("baton.2026-12-02.log"),
        "older line\nINFO the line A wants to see\n",
    )
    .unwrap();
    a.send(Command::FetchLogs {
        target: Target::Peer("PC".into()),
    });
    let saved = baton_engine::peer_log_path(da.path(), &idb, "PC");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let text = loop {
        if let Ok(t) = std::fs::read_to_string(&saved) {
            break t;
        }
        assert!(std::time::Instant::now() < deadline, "log not fetched");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(text.starts_with("== PC — Baton"), "{text}");
    assert!(text.contains("peer Mac: side Some(Top)"), "{text}");
    assert!(text.contains("the line A wants to see"), "{text}");

    // Unpair from A: B loses the link too.
    a.send(Command::Unpair { id: idb.clone() });
    wait(&a, "a unpaired", |s| s.peers.is_empty()).await;
    wait(&b2, "b2 disconnected", |s| {
        s.peers.iter().all(|p| !p.connected)
    })
    .await;
}

fn engine_keep(dir: &std::path::Path) -> EngineHandle {
    baton_engine::start(EngineOptions {
        data_dir: dir.to_path_buf(),
        hardware: false,
        port_override: Some(0),
    })
    .unwrap()
}
