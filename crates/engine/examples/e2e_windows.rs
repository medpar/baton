//! End-to-end check on a real Windows desktop (run by CI): a real engine with
//! its input hooks, paired over loopback with a simulated Mac, walks through
//! the user's setup and the path that matters most — leaving Windows through
//! the edge where the Mac sits.
//!
//!     cargo run -p baton-engine --example e2e_windows

#[cfg(not(windows))]
fn main() {
    println!("Windows only");
}

#[cfg(windows)]
fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let ok = rt.block_on(win::run());
    println!("{}", if ok { "E2E PASSED" } else { "E2E FAILED" });
    std::process::exit(if ok { 0 } else { 1 });
}

#[cfg(windows)]
mod win {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use baton_core::geometry::{Layout, Side};
    use baton_engine::{Command, EngineHandle, EngineOptions, PeerPatch, Snapshot, Target};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE,
        MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, SendInput,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    fn engine(dir: &std::path::Path, name: &str, hardware: bool, extra: &str) -> EngineHandle {
        std::fs::write(
            dir.join("config.toml"),
            format!(
                "[general]\nname = \"{name}\"\n[network]\ndiscovery = false\n[clipboard]\nenabled = false\n{extra}"
            ),
        )
        .expect("config");
        baton_engine::start(EngineOptions {
            data_dir: dir.to_path_buf(),
            hardware,
            port_override: Some(0),
        })
        .expect("engine")
    }

    async fn wait(
        h: &EngineHandle,
        what: &str,
        secs: u64,
        f: impl Fn(&Snapshot) -> bool,
    ) -> Option<Arc<Snapshot>> {
        let mut rx = h.subscribe();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        loop {
            {
                let s = rx.borrow_and_update().clone();
                if f(&s) {
                    return Some(s);
                }
            }
            if tokio::time::timeout_at(deadline, rx.changed())
                .await
                .is_err()
            {
                let s = rx.borrow().clone();
                println!(
                    "FAILED waiting for: {what}\n  active={} is_active={} forwarding_to={:?} last_error={:?}\n  peers={:?}",
                    s.active_name, s.is_active, s.forwarding_to, s.last_error, s.peers
                );
                return None;
            }
        }
    }

    /// A synthetic "physical" absolute move (dwExtraInfo 0).
    fn move_to(x: f64, y: f64) {
        // SAFETY: plain metric queries.
        let (vx, vy, vw, vh) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        let nx = (((x - vx as f64) * 65535.0) / (vw - 1).max(1) as f64).round() as i32;
        let ny = (((y - vy as f64) * 65535.0) / (vh - 1).max(1) as f64).round() as i32;
        let i = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: nx,
                    dy: ny,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        // SAFETY: one valid INPUT.
        unsafe { SendInput(1, &i, size_of::<INPUT>() as i32) };
        std::thread::sleep(Duration::from_millis(12));
    }

    macro_rules! step {
        ($e:expr) => {
            match $e {
                Some(v) => v,
                None => return false,
            }
        };
    }

    pub async fn run() -> bool {
        let dpc = tempfile::tempdir().expect("tmp");
        let dmac = tempfile::tempdir().expect("tmp");
        // CI has no external keyboard or mouse: count the machine's own.
        let pc = engine(
            dpc.path(),
            "PC",
            true,
            "[keyboard]\nbuiltin = true\n[mouse]\nforward_trackpad = true\n[monitor]\nenabled = false\n",
        );
        let mac = engine(dmac.path(), "Mac", false, "");
        let spc = step!(wait(&pc, "PC started", 10, |s| s.this.port != 0).await);
        let smac = step!(wait(&mac, "Mac started", 10, |s| s.this.port != 0).await);
        let (pc_id, mac_id) = (spc.this.id.clone(), smac.this.id.clone());
        println!("PC hook running: {}", spc.hook_running);

        // 1. Pair from the Mac; both confirm the code.
        mac.send(Command::Pair {
            address: format!("127.0.0.1:{}", spc.this.port),
        });
        step!(
            wait(&pc, "pairing request on the PC", 10, |s| {
                s.pairing.as_ref().is_some_and(|p| p.incoming)
            })
            .await
        );
        pc.send(Command::PairRespond { accept: true });
        mac.send(Command::PairRespond { accept: true });
        step!(
            wait(&pc, "PC connected", 10, |s| s
                .peers
                .iter()
                .any(|p| p.connected))
            .await
        );
        step!(
            wait(&mac, "Mac connected", 10, |s| s
                .peers
                .iter()
                .any(|p| p.connected))
            .await
        );

        // 2. On the Mac, put the PC below it (the user's desk): Windows
        //    learns that the Mac is above.
        mac.send(Command::SetPeer {
            id: pc_id.clone(),
            patch: PeerPatch {
                side: Some(Some(Side::Bottom)),
                ..Default::default()
            },
        });
        step!(
            wait(&pc, "layout synced: Mac above the PC", 10, |s| {
                s.peers[0].side == Some(Side::Top)
            })
            .await
        );
        println!("layout synced to Windows: Mac is above");

        // 3. Use the PC.
        pc.send(Command::Switch {
            target: Target::This,
        });
        step!(wait(&pc, "PC in use", 10, |s| s.is_active).await);
        step!(
            wait(&mac, "Mac agrees the PC is in use", 10, |s| s.active
                == pc_id)
            .await
        );

        // 4. Push the pointer through the PC's top edge, toward the Mac.
        let displays = baton_sys::platform::displays();
        println!(
            "PC displays: {:?}",
            displays
                .iter()
                .map(|d| (d.rect, d.scale))
                .collect::<Vec<_>>()
        );
        let b = Layout::new(displays).bounds();
        let x = b.x + b.w / 2.0;
        for y in [300.0, 200.0, 120.0, 60.0, 30.0] {
            move_to(x, b.y + y);
        }
        let t0 = Instant::now();
        move_to(x, b.y);
        move_to(x, b.y);
        let s = step!(
            wait(&pc, "Windows → Mac at the top edge", 5, |s| {
                s.active == mac_id && s.forwarding_to.is_some()
            })
            .await
        );
        println!(
            "Windows → Mac through the top edge: {} ms (forwarding to {:?})",
            t0.elapsed().as_millis(),
            s.forwarding_to
        );
        step!(wait(&mac, "Mac in use", 5, |s| s.is_active).await);

        // 5. And back, from the Mac (its shortcut, menu or Raycast).
        let t1 = Instant::now();
        mac.send(Command::Switch {
            target: Target::Next,
        });
        step!(wait(&pc, "Mac → Windows", 5, |s| s.is_active).await);
        println!("Mac → Windows: {} ms", t1.elapsed().as_millis());

        // 6. The Mac fetches Windows' log over the link.
        mac.send(Command::FetchLogs {
            target: Target::Peer("PC".into()),
        });
        let path = baton_engine::peer_log_path(dmac.path(), &pc_id, "PC");
        let deadline = Instant::now() + Duration::from_secs(5);
        let text = loop {
            if let Ok(t) = std::fs::read_to_string(&path) {
                break t;
            }
            if Instant::now() > deadline {
                println!("FAILED: Windows' log did not arrive");
                return false;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        println!("--- Windows' state, as the Mac received it ---");
        for line in text.lines().take(9) {
            println!("  {line}");
        }

        pc.send(Command::Shutdown);
        mac.send(Command::Shutdown);
        tokio::time::sleep(Duration::from_millis(300)).await;
        text.contains("peer Mac: side Some(Top)")
    }
}
