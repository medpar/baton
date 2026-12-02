//! Messages exchanged between Baton instances.
//!
//! Every connection carries one bidirectional control stream (opened by the
//! dialing side) plus unidirectional streams tagged by their first byte:
//! [`STREAM_INPUT`] for forwarded keyboard/mouse events and
//! [`STREAM_CLIPBOARD`] for clipboard contents. Frames are a little-endian
//! `u32` length followed by a postcard-encoded message.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::geometry::{Display, Side};
use crate::keys::{Key, Mods};

pub const PROTOCOL_VERSION: u32 = 1;
pub const ALPN: &[u8] = b"baton/1";
pub const STREAM_INPUT: u8 = b'I';
pub const STREAM_CLIPBOARD: u8 = b'C';
pub const MAX_CONTROL_FRAME: usize = 1 << 20;
pub const MAX_INPUT_FRAME: usize = 4 << 10;
pub const MAX_CLIPBOARD_FRAME: usize = 130 << 20;
pub const MDNS_SERVICE: &str = "_baton._udp.local.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Macos,
    Windows,
    Linux,
    #[default]
    Other,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Macos
        } else if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "linux") {
            Os::Linux
        } else {
            Os::Other
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Os::Macos => "macos",
            Os::Windows => "windows",
            Os::Linux => "linux",
            Os::Other => "other",
        }
    }
    pub fn parse(s: &str) -> Os {
        match s {
            "macos" => Os::Macos,
            "windows" => Os::Windows,
            "linux" => Os::Linux,
            _ => Os::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub device_id: String,
    pub name: String,
    pub os: Os,
    pub app_version: String,
}

/// A Logitech mouse connected to the sender right now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MouseInfo {
    pub unit_id: String,
    pub name: String,
    /// Zero-based Easy-Switch channel it is connected through.
    pub channel: u8,
    pub channels: u8,
    pub battery: Option<u8>,
}

/// Everything a peer needs to know about the sender's current state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub displays: Vec<Display>,
    /// The sender believes it is the computer in use.
    pub active: bool,
    pub mice: Vec<MouseInfo>,
    /// The sender's input code on the shared monitor.
    pub monitor_input: Option<u16>,
    pub paused: bool,
    pub screen_locked: bool,
    /// Milliseconds since the sender last saw physical input.
    pub input_age_ms: u64,
}

/// Where the pointer should appear on the computer that becomes active.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Entry {
    /// Through `side` of the receiver at fraction `t` along it.
    Edge { side: Side, t: f64 },
    /// Center of the receiver's main display.
    Center,
    /// Wherever the pointer was last.
    Keep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwitchReason {
    Edge,
    Shortcut,
    Menu,
    Cli,
    /// The mouse was switched with its own Easy-Switch button.
    Device,
}

impl SwitchReason {
    pub fn is_explicit(self) -> bool {
        !matches!(self, SwitchReason::Edge)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Control {
    Hello(Hello),
    Status(Status),
    /// The sender (currently active) asks the receiver to become active.
    SwitchRequest {
        id: u64,
        entry: Entry,
        reason: SwitchReason,
        /// The sender will move the Logitech mouse to the receiver's channel.
        mouse_moving: bool,
        /// The sender will switch the shared monitor.
        monitor: bool,
    },
    SwitchAccept {
        id: u64,
    },
    SwitchReject {
        id: u64,
        reason: String,
    },
    /// The receiver saw the mouse arrive.
    SwitchArrived {
        id: u64,
    },
    /// Ask the active computer to hand over to `target` (a device id).
    ActivateRequest {
        target: String,
        entry: Entry,
        reason: SwitchReason,
    },
    /// Ask the receiver to switch the shared monitor to `input` over its DDC link.
    MonitorSet {
        input: u16,
    },
    /// "You are on my `side`" (None = not placed). The receiver mirrors it.
    SideSync {
        side: Option<Side>,
    },
    Ping {
        nonce: u64,
    },
    Pong {
        nonce: u64,
    },
    PairRequest {
        device_id: String,
        name: String,
        os: Os,
    },
    /// Sent by each side once its user confirmed (or declined) the code.
    PairResponse {
        accepted: bool,
        device_id: String,
        name: String,
        os: Os,
    },
    Bye,
    /// The sender (the active computer) saw the user working recently. The
    /// computer forwarding its keyboard keeps itself awake and unlocked.
    Activity,
    /// The sender took control back unilaterally (emergency shortcut). If the
    /// receiver holds the Logitech mouse it should send it to `mouse_channel`.
    TakeOver {
        mouse_channel: Option<u8>,
    },
    /// Settings shared by all paired computers; the newest `stamp` wins.
    Shared(crate::config::SharedSettings),
    /// "You are on my `side`", as arranged at `stamp` (unix ms). Sent on
    /// every connection and change; the newest arrangement wins on both.
    Layout {
        side: Option<Side>,
        stamp: u64,
    },
    /// Troubleshooting: ask for the end of the other computer's log.
    LogRequest {
        id: u64,
    },
    /// A summary of the sender's state and the end of its log files.
    LogReply {
        id: u64,
        text: String,
    },
}

/// Forwarded input, in the order it happened.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Input {
    Key {
        key: Key,
        down: bool,
    },
    /// 0 left, 1 right, 2 middle, 3 back, 4 forward.
    Button {
        button: u8,
        down: bool,
    },
    Move {
        dx: f32,
        dy: f32,
    },
    /// Wheel movement in 1/120 notch units (Windows `WHEEL_DELTA`).
    Wheel {
        dx: f32,
        dy: f32,
    },
    /// Release every key and button the sender pressed on the receiver.
    ReleaseAll,
    KeepAlive,
    /// Modifiers physically held on the sender's keyboard, before any
    /// remapping (sent when they change). Lets "hold Ctrl and move to the
    /// edge" work on the receiver even when Ctrl arrives as another key.
    HeldMods(Mods),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardItem {
    pub text: Option<String>,
    pub html: Option<String>,
    pub png: Option<Vec<u8>>,
}

impl ClipboardItem {
    pub fn is_empty(&self) -> bool {
        self.text.is_none() && self.html.is_none() && self.png.is_none()
    }
    pub fn size(&self) -> usize {
        self.text.as_ref().map_or(0, String::len)
            + self.html.as_ref().map_or(0, String::len)
            + self.png.as_ref().map_or(0, Vec::len)
    }
    pub fn digest(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        for part in [
            self.text.as_deref().map(str::as_bytes),
            self.html.as_deref().map(str::as_bytes),
            self.png.as_deref(),
        ] {
            match part {
                Some(b) => {
                    h.update((b.len() as u64).to_le_bytes());
                    h.update(b);
                }
                None => h.update(u64::MAX.to_le_bytes()),
            }
        }
        h.finalize().into()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    #[error("frame too large ({0} bytes)")]
    TooLarge(usize),
    #[error("decode: {0}")]
    Decode(#[from] postcard::Error),
}

pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    postcard::to_stdvec(msg).expect("postcard serialization of protocol types cannot fail")
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, WireError> {
    Ok(postcard::from_bytes(bytes)?)
}

/// Length-prefixed frame.
pub fn frame<T: Serialize>(msg: &T) -> Vec<u8> {
    let body = encode(msg);
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// SHA-256 fingerprint of a DER certificate, lowercase hex.
pub fn fingerprint(cert_der: &[u8]) -> String {
    hex::encode(Sha256::digest(cert_der))
}

/// Six-digit code both computers show while pairing. Derived from both
/// certificate fingerprints, so a man in the middle shows different codes.
pub fn pairing_code(fp_a: &str, fp_b: &str) -> String {
    let (x, y) = if fp_a <= fp_b {
        (fp_a, fp_b)
    } else {
        (fp_b, fp_a)
    };
    let mut h = Sha256::new();
    h.update(b"baton-pair-v1");
    h.update(x.as_bytes());
    h.update(b"|");
    h.update(y.as_bytes());
    let d = h.finalize();
    let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

/// Random 128-bit device id, hex.
pub fn new_device_id() -> String {
    let bytes: [u8; 16] = rand::random();
    hex::encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;
    use crate::keys::k;

    #[test]
    fn control_roundtrip() {
        let msgs = vec![
            Control::Hello(Hello {
                protocol: 1,
                device_id: "abc".into(),
                name: "Mac".into(),
                os: Os::Macos,
                app_version: "0.1.0".into(),
            }),
            Control::Status(Status {
                displays: vec![Display {
                    id: 2,
                    rect: Rect::new(0.0, 0.0, 1920.0, 1080.0),
                    scale: 1.0,
                    primary: true,
                    builtin: false,
                    name: "DELL".into(),
                }],
                active: true,
                mice: vec![MouseInfo {
                    unit_id: "DEAD".into(),
                    name: "MX Anywhere 3".into(),
                    channel: 0,
                    channels: 3,
                    battery: Some(80),
                }],
                monitor_input: Some(0x11),
                paused: false,
                screen_locked: false,
                input_age_ms: 0,
            }),
            Control::SwitchRequest {
                id: 7,
                entry: Entry::Edge {
                    side: Side::Left,
                    t: 0.25,
                },
                reason: SwitchReason::Edge,
                mouse_moving: true,
                monitor: true,
            },
            Control::ActivateRequest {
                target: "x".into(),
                entry: Entry::Center,
                reason: SwitchReason::Shortcut,
            },
            Control::Bye,
        ];
        for m in msgs {
            let bytes = encode(&m);
            let back: Control = decode(&bytes).unwrap();
            assert_eq!(m, back);
        }
    }

    #[test]
    fn input_frames_are_small() {
        let m = Input::Key {
            key: k::A,
            down: true,
        };
        assert!(encode(&m).len() <= 8);
        let f = frame(&m);
        assert_eq!(
            u32::from_le_bytes(f[..4].try_into().unwrap()) as usize,
            f.len() - 4
        );
    }

    #[test]
    fn pairing_code_is_symmetric_and_stable() {
        let a = fingerprint(b"cert-a");
        let b = fingerprint(b"cert-b");
        let c1 = pairing_code(&a, &b);
        assert_eq!(c1, pairing_code(&b, &a));
        assert_eq!(c1.len(), 7);
        assert_ne!(c1, pairing_code(&a, &fingerprint(b"cert-c")));
    }

    #[test]
    fn clipboard_digest_differs() {
        let a = ClipboardItem {
            text: Some("hi".into()),
            ..Default::default()
        };
        let b = ClipboardItem {
            html: Some("hi".into()),
            ..Default::default()
        };
        assert_ne!(a.digest(), b.digest());
        assert_eq!(a.digest(), a.clone().digest());
    }
}
