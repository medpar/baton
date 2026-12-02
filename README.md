<p align="center">
  <img src="assets/icon-1024.png" width="112" alt="Baton icon">
</p>

<h1 align="center">Baton</h1>

<p align="center"><b>Pass your mouse, keyboard and monitor between a Mac and a Windows PC.</b><br>
Push the pointer past the screen edge, hold <kbd>Ctrl</kbd> and do it, press a shortcut, or run a Raycast command — everything follows.</p>

---

Baton is a small, native, local-first alternative to Logitech Flow, written in Rust. It runs in the menu bar (macOS) or notification area (Windows), idles at ~0.1% CPU and a few tens of MB of memory (the settings window only exists while open), and has no account, no cloud and no telemetry.

## What happens when you switch

| | How | Speed |
|---|---|---|
| **Mouse** (Logitech Easy-Switch, e.g. MX Anywhere 3) | Baton tells the mouse over **HID++** to hop to the other computer's Easy-Switch channel, exactly like Logitech Flow. The pointer appears where it left the edge. | ~1–2 s Bluetooth reconnect |
| **Mouse** (network mode, any mouse) | The mouse stays where it is; its movement is forwarded over the LAN. | instant (a few ms) |
| **Keyboard** (any keyboard, e.g. NuPhy Air65 V3) | Keys are forwarded over the LAN to the computer in use, with optional ⌘↔Ctrl remapping. A laptop's own keyboard and trackpad keep working on that laptop unless you include them (Settings → Devices). | instant |
| **Monitor** (DDC/CI, e.g. Dell U2422H) | Baton switches the monitor's input (HDMI / DisplayPort / USB-C) over DDC/CI. Can be turned off, or limited to shortcuts. | monitor dependent (~1–2 s) |
| **Clipboard** | Text and images you copied travel with you. | instant |

NuPhy Air V3 keyboards run proprietary firmware without a host-switching command (over Bluetooth they only expose a plain keyboard), so Baton forwards their keys instead of moving them. The computer the keyboard is paired with must stay awake; Baton keeps it awake and unlocked while you work on the other one.

## Features

- **Flow-style edge switching** with a visual layout editor (left / right / above / below), corner dead zones, optional delay, "flick to switch", no switching while dragging, and a **hold-a-modifier mode** (e.g. <kbd>Ctrl</kbd> + move to the edge) like OpenLogi Flow.
- **Shortcuts** that work everywhere, even while your keyboard is being forwarded: next/previous computer, a specific computer, monitor only, lock pointer, pause, emergency take-back.
- **Raycast commands** (Switch to Next Computer, Switch to HP…, Switch Monitor Input, Lock Pointer, Pause, Take Control Back, Status) and a **CLI**.
- **Easy-Switch learning**: Baton learns which channel the mouse uses on each computer the first time it sees it there. Pressing the mouse's own Easy-Switch button also makes that computer active, so the keyboard and monitor follow.
- **Monitor input switching** over DDC/CI on Apple silicon (IOAVService) and Windows (dxva2), with input auto-detection.
- **Safe forwarding**: keys pressed before a switch are released where they were pressed, a lost connection hands control back instantly, and <kbd>Ctrl</kbd><kbd>⌥/Alt</kbd><kbd>⌘/Win</kbd><kbd>Esc</kbd> always takes control back.
- **Secure by default**: computers pair with a matching 6-digit code; every connection is mutual TLS 1.3 over QUIC with pinned Ed25519 keys. Nothing leaves your network.
- **Low latency**: QUIC streams with priorities, a dedicated injection thread, and an optional Wi-Fi keep-awake while forwarding.
- **Automatic updates** from GitHub Releases on both platforms (signed), installed while you're away from the computer.
- **One setup for both computers**: the screen arrangement and the monitor and clipboard switches sync between them; change them on either one.
- Menu-bar/tray menu, a switch indicator (macOS), launch at login, per-computer modifier remapping, pointer/scroll speed, and more.

## Install

Download the latest release from the [Releases page](https://github.com/medpar/baton/releases/latest).

**macOS 12+ (Apple silicon)** — open `Baton_x.y.z_aarch64.dmg` and drag Baton to Applications. Baton is signed with its own certificate (not an Apple Developer ID), so the first time right-click Baton → **Open** (or System Settings → Privacy & Security → **Open Anyway**). Then grant **Accessibility** and **Input Monitoring** when asked (Settings → Overview has buttons for both). Updates keep these permissions.

**Windows 10/11** — run `Baton_x.y.z_x64-setup.exe` (per-user, no admin needed). If SmartScreen warns, choose **More info → Run anyway**. Allow Baton through the Windows Firewall on private networks when prompted.

## Set up (five minutes)

1. **Install Baton on both computers.** They find each other on the local network.
2. **Pair them.** On either computer open Settings → **Computers → Add**, pick the other computer (or type its IP address) and confirm that both show the **same 6-digit code**.
3. **Arrange them.** Drag the other computer to the side where it physically sits.
4. **Mouse channels.** Pair your Logitech mouse with both computers on different Easy-Switch channels (e.g. 1 = Mac, 2 = PC). Switch the mouse to the PC once with its button so Baton learns the channel, or pick it in **Devices**.
5. **Monitor inputs.** In **Monitor**, press **Detect** on each computer while the monitor shows it (e.g. Mac = HDMI 1, PC = USB-C). Turn monitor switching off, or limit it to shortcuts, if you prefer.

Now push the pointer past the edge (or hold Ctrl while doing it, if you chose that mode), or press <kbd>Ctrl</kbd><kbd>⌥</kbd><kbd>⌘</kbd><kbd>→</kbd>.

### Default shortcuts

| Shortcut (Mac / Windows) | Action |
|---|---|
| ⌃⌥⌘→ / Ctrl+Alt+Win+→ | Switch to the next computer |
| ⌃⌥⌘← / Ctrl+Alt+Win+← | Switch to the previous computer |
| ⌃⌥⌘M / Ctrl+Alt+Win+M | Switch only the monitor input |
| ⌃⌥⌘L / Ctrl+Alt+Win+L | Lock the pointer to the current computer |
| ⌃⌥⌘⎋ / Ctrl+Alt+Win+Esc | Take control back here (emergency) |

All of them can be changed, disabled, or extended (e.g. "Switch to HP") in Settings → Shortcuts.

## Raycast

Settings → Shortcuts → **Install Raycast commands** writes ready-made script commands (one per computer, plus monitor, lock, pause, take-back and status) and reveals their folder. In Raycast: **Settings → Extensions → + → Add Script Directory** and choose that folder (⌘⇧G and paste the path, which Baton shows). Assign hotkeys to them in Raycast like any other command.

## Command line

```bash
baton switch next            # or: previous, this, "HP EliteBook"
baton monitor usbc           # hdmi1, hdmi2, dp1, dp2, usbc, 0x11 … or a computer name
baton lock                   # toggle; lock on / lock off
baton pause                  # toggle; pause on / resume
baton take-back
baton status --json
baton logs "HP EliteBook"    # fetch another computer's recent log
baton quit
```

On macOS the binary is `/Applications/Baton.app/Contents/MacOS/baton`; on Windows `%LOCALAPPDATA%\Baton\baton.exe`.

## Troubleshooting

- **The mouse did not move to the other computer.** Check that it is paired with that computer on the channel shown in Settings → Devices, and that Baton runs there. Quit Logi Options+ and turn off OpenLogi's own Flow (only one app should drive the mouse).
- **The monitor did not switch.** Some monitors only accept DDC/CI from the input they are showing; Baton therefore switches from the computer currently on screen and asks the other one if that fails. Make sure DDC/CI is enabled in the monitor's menu.
- **Keys are not forwarded on macOS.** Grant Accessibility and Input Monitoring; and note that while an app uses *Secure Keyboard Entry* (password fields, some terminals) macOS hides keystrokes from all apps — Baton shows a warning.
- **The computers don't find each other.** Both must be on the same network; corporate VPNs often block local traffic. Add the other computer by IP address, and allow Baton in the firewall.
- **Switching back from the other computer does nothing.** Check the arrangement in Settings → Computers on either computer (both show the same layout) and push the pointer toward the side where the other computer sits.
- Logs: Settings → General → Open logs. If Baton quit unexpectedly, `crash.log` in the same folder says why. On Windows Baton starts itself again after a crash (a small watchdog process, `baton --watchdog`, waits for it).

## Development

```bash
pnpm install
pnpm tauri dev                 # run the app with hot-reloading UI
cargo test --workspace         # unit + loopback integration tests
cargo run -p baton-engine --example peer_sim   # a headless fake peer to pair with
scripts/release.sh 0.2.0       # bump, tag and push; CI builds and publishes
```

| Crate | Purpose |
|---|---|
| `crates/core` | Pure logic: geometry and edge detection, HID++ and DDC/CI codecs, key tables, config, wire protocol |
| `crates/sys` | OS integration: event tap / low-level hooks, input injection, displays, HID++ over hidapi, DDC/CI, clipboard, power |
| `crates/net` | Identity, pinned mutual-TLS QUIC links, mDNS discovery |
| `crates/engine` | The state machine: pairing, switching, Easy-Switch handoff, forwarding, monitor, clipboard |
| `src-tauri` | The app: tray, settings window, CLI/IPC, updater, HUD |
| `ui` | Settings UI (Svelte 5) |

Releases are built by GitHub Actions (`.github/workflows/release.yml`) on every `v*` tag. The updater reads `latest.json` from the latest release; installers and the manifest are signed.

Signing material lives outside the repo in `~/.baton-signing/` (the updater's minisign key and a self-signed code-signing certificate) and in the repository's Actions secrets (`TAURI_SIGNING_PRIVATE_KEY[_PASSWORD]`, `APPLE_CERTIFICATE[_PASSWORD]`, `APPLE_SIGNING_IDENTITY`). `scripts/build-mac.sh --install` builds and signs a local copy with the same certificate, so macOS permissions carry over between local and released builds. `cargo run -p baton-sys --example hook_selftest` checks the macOS event tap (hotkeys, edges, forwarding) with synthetic events.

## License

MIT
