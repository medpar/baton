//! UI ↔ engine contract. Serializes a fully populated snapshot, every command
//! and every notice exactly as the app sends them, into
//! `ui/src/lib/contract.generated.ts`, which `pnpm check` type-checks against
//! the UI's TypeScript types. This test fails when the file is stale:
//!
//!     BATON_UPDATE_CONTRACT=1 cargo test -p baton-engine --test ui_contract && pnpm check

use std::path::Path;

use baton_core::config::{
    Config, HotkeyAction, HotkeyBinding, MonitorSwitchOn, MouseMode, PeerCfg, Trigger,
};
use baton_core::geometry::Side;
use baton_core::keys::{KeyRemap, RemapPreset, k};
use baton_core::protocol::Os;
use baton_engine::{
    Command, DiscoveredView, MonitorView, MouseView, Notice, PairingView, PeerPatch, PeerView,
    PermissionsView, Snapshot, Target, ThisView,
};

fn config() -> Config {
    let mut c = Config::default();
    c.general.name = "MacBook Pro".into();
    c.switching.trigger = Trigger::Modifier;
    c.mouse.mode = MouseMode::EasySwitch;
    c.mouse.device = Some("A1B2C3D4".into());
    c.mouse.this_channel = Some(0);
    c.monitor.switch_on = MonitorSwitchOn::ShortcutsOnly;
    c.monitor.monitor = Some("DELL U2422H".into());
    c.monitor.input = Some(0x11);
    c.hotkeys.push(HotkeyBinding {
        action: HotkeyAction::SwitchTo {
            peer: "4f2a".into(),
        },
        shortcut: "Ctrl+Alt+Super+2".into(),
        enabled: false,
    });
    c.hotkeys.push(HotkeyBinding {
        action: HotkeyAction::TogglePause,
        shortcut: "Ctrl+Alt+Super+P".into(),
        enabled: true,
    });
    c.peers.push(PeerCfg {
        id: "4f2a".into(),
        name: "HP EliteBook".into(),
        os: Os::Windows,
        fingerprint: "ab".repeat(32),
        addresses: vec!["192.168.1.20:47833".into()],
        side: Some(Side::Right),
        side_stamp: 1_764_000_000_000,
        mouse_channel: Some(1),
        monitor_input: Some(0x1B),
        key_remap: KeyRemap {
            preset: RemapPreset::Custom,
            custom: vec![(k::CAPS_LOCK, k::ESCAPE)],
        },
        enabled: true,
    });
    c
}

fn snapshot() -> Snapshot {
    Snapshot {
        this: ThisView {
            id: "9c1d".into(),
            name: "MacBook Pro".into(),
            os: Os::Macos,
            version: "0.1.1".into(),
            fingerprint: "3f2a 9c1d 77e0 12ab".into(),
            port: 47833,
            addresses: vec!["192.168.1.10".into()],
        },
        active: "4f2a".into(),
        active_name: "HP EliteBook".into(),
        is_active: false,
        forwarding_to: Some("HP EliteBook".into()),
        switching: true,
        peers: vec![PeerView {
            id: "4f2a".into(),
            name: "HP EliteBook".into(),
            os: Os::Windows,
            version: "0.1.1".into(),
            enabled: true,
            connected: true,
            rtt_ms: Some(3.4),
            address: Some("192.168.1.20:47833".into()),
            side: Some(Side::Right),
            mouse_channel: Some(1),
            monitor_input: Some(0x1B),
            key_remap: KeyRemap::swap_super_ctrl(),
            active: true,
            paused: false,
            screen_locked: true,
        }],
        discovered: vec![DiscoveredView {
            id: "77e0".into(),
            name: "Studio PC".into(),
            os: Os::Linux,
            address: "192.168.1.30:47833".into(),
            paired: false,
        }],
        mice: vec![MouseView {
            unit_id: "A1B2C3D4".into(),
            name: "MX Anywhere 3".into(),
            channel: 0,
            channels: 3,
            battery: Some(65),
            managed: true,
        }],
        monitor: MonitorView {
            available: true,
            name: Some("DELL U2422H".into()),
            current_input: Some(0x11),
            my_input: Some(0x11),
            detected_input: Some(0x11),
            error: Some("example".into()),
            inputs: vec![(0x11, "HDMI 1".into()), (0x1B, "USB-C".into())],
        },
        permissions: PermissionsView {
            accessibility: true,
            input_monitoring: false,
            all_granted: false,
        },
        hook_running: true,
        secure_input: true,
        pairing: Some(PairingView {
            peer_name: "Studio PC".into(),
            peer_os: Os::Other,
            code: "076 807".into(),
            incoming: true,
            local_confirmed: false,
            remote_confirmed: true,
            status: "Confirm only if the other computer shows the same code".into(),
        }),
        config: config(),
        last_error: Some("HP EliteBook did not answer".into()),
        hints: vec!["Press Detect".into()],
    }
}

fn commands() -> Vec<Command> {
    vec![
        Command::Switch {
            target: Target::Next,
        },
        Command::Switch {
            target: Target::Previous,
        },
        Command::Switch {
            target: Target::This,
        },
        Command::Switch {
            target: Target::Peer("HP EliteBook".into()),
        },
        Command::Monitor {
            target: Target::Next,
        },
        Command::MonitorInput { input: 0x1B },
        Command::SetLocked { locked: true },
        Command::ToggleLock,
        Command::SetPaused { paused: false },
        Command::TogglePause,
        Command::TakeBack,
        Command::SetConfig {
            config: Box::new(config()),
        },
        Command::SetPeer {
            id: "4f2a".into(),
            patch: PeerPatch {
                name: Some("HP".into()),
                side: Some(Some(Side::Left)),
                mouse_channel: Some(Some(2)),
                monitor_input: Some(Some(0x0F)),
                key_remap: Some(KeyRemap::default()),
                enabled: Some(true),
                addresses: Some(vec!["10.0.0.2".into()]),
            },
        },
        Command::Pair {
            address: "192.168.1.20".into(),
        },
        Command::PairRespond { accept: true },
        Command::PairCancel,
        Command::Unpair { id: "4f2a".into() },
        Command::DetectMonitorInput,
        Command::RefreshDevices,
        Command::RequestPermissions,
        Command::OpenPermissionSettings {
            kind: "accessibility".into(),
        },
        Command::SuspendHotkeys { suspend: true },
        Command::FetchLogs {
            target: Target::Peer("HP EliteBook".into()),
        },
        Command::Shutdown,
    ]
}

fn notices() -> Vec<Notice> {
    vec![
        Notice::Switched {
            to: "HP EliteBook".into(),
            to_self: false,
            os: Os::Windows,
        },
        Notice::Error {
            message: "x".into(),
        },
        Notice::Info {
            message: "y".into(),
        },
        Notice::PairingRequest {
            name: "HP".into(),
            code: "076 807".into(),
        },
        Notice::Paired { name: "HP".into() },
    ]
}

fn render() -> String {
    let json = |v: &serde_json::Value| serde_json::to_string_pretty(v).expect("json");
    let snap = json(&serde_json::to_value(snapshot()).expect("snapshot"));
    let cmds = json(&serde_json::to_value(commands()).expect("commands"));
    let notes = json(&serde_json::to_value(notices()).expect("notices"));
    // Commands must also survive the trip back into Rust.
    for c in commands() {
        let back: Command =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).expect("command roundtrip");
        assert_eq!(back, c);
    }
    format!(
        "// Generated by `BATON_UPDATE_CONTRACT=1 cargo test -p baton-engine --test ui_contract`. Do not edit.\n\
         // Type-checking this file (pnpm check) proves the engine's JSON matches the UI types.\n\
         import type {{ Command, Notice, Snapshot }} from \"./types\";\n\n\
         export const snapshot: Snapshot = {snap};\n\n\
         export const commands: Command[] = {cmds};\n\n\
         export const notices: Notice[] = {notes};\n"
    )
}

#[test]
fn ui_types_match_engine_json() {
    let generated = render();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/contract.generated.ts");
    if std::env::var_os("BATON_UPDATE_CONTRACT").is_some() {
        std::fs::write(&path, &generated).expect("write contract");
        return;
    }
    let current = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        current == generated,
        "ui/src/lib/contract.generated.ts is stale: run `BATON_UPDATE_CONTRACT=1 cargo test -p baton-engine --test ui_contract` and then `pnpm check`"
    );
}
