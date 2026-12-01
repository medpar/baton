//! DDC/CI (VESA MCCS) packets used to read and switch a monitor's input.

use serde::{Deserialize, Serialize};

/// 7-bit I2C address of the DDC/CI endpoint.
pub const DDC_ADDR: u8 = 0x37;
/// "Register" (sub-address) the host writes to.
pub const DDC_SUBADDR: u8 = 0x51;
/// VCP code of the input source.
pub const VCP_INPUT_SOURCE: u8 = 0x60;
pub const VCP_BRIGHTNESS: u8 = 0x10;

fn checksum(initial: u8, bytes: &[u8]) -> u8 {
    bytes.iter().fold(initial, |acc, b| acc ^ b)
}

/// Bytes written to sub-address 0x51 to request a VCP value.
pub fn encode_get_vcp(vcp: u8) -> [u8; 4] {
    let mut b = [0x82, 0x01, vcp, 0];
    b[3] = checksum(0x6E ^ DDC_SUBADDR, &b[..3]);
    b
}

/// Bytes written to sub-address 0x51 to set a VCP value.
pub fn encode_set_vcp(vcp: u8, value: u16) -> [u8; 6] {
    let [hi, lo] = value.to_be_bytes();
    let mut b = [0x84, 0x03, vcp, hi, lo, 0];
    b[5] = checksum(0x6E ^ DDC_SUBADDR, &b[..5]);
    b
}

/// Parse a "Get VCP Feature Reply" read back from the monitor. Accepts the
/// reply with or without the leading source address byte (0x6E).
pub fn decode_get_vcp_reply(vcp: u8, buf: &[u8]) -> Option<(u16, u16)> {
    let b = if buf.first() == Some(&0x6E) {
        &buf[1..]
    } else {
        buf
    };
    // [0x88, 0x02, result, vcp, type, max_hi, max_lo, cur_hi, cur_lo, chk]
    if b.len() < 9 || b[1] != 0x02 || b[2] != 0x00 || b[3] != vcp {
        return None;
    }
    let max = u16::from_be_bytes([b[5], b[6]]);
    let cur = u16::from_be_bytes([b[7], b[8]]);
    Some((cur, max))
}

/// Some monitors (Dell) repeat the input code in both bytes (0x1111 for
/// HDMI-1); others put flags in the high byte. The input itself lives in the
/// low byte.
pub fn normalize_input(raw: u16) -> u16 {
    raw & 0x00FF
}

/// Well-known MCCS input source codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InputSource(pub u16);

impl InputSource {
    pub const VGA1: InputSource = InputSource(0x01);
    pub const DVI1: InputSource = InputSource(0x03);
    pub const DP1: InputSource = InputSource(0x0F);
    pub const DP2: InputSource = InputSource(0x10);
    pub const HDMI1: InputSource = InputSource(0x11);
    pub const HDMI2: InputSource = InputSource(0x12);
    pub const USB_C: InputSource = InputSource(0x1B);
    pub const USB_C2: InputSource = InputSource(0x1C);

    pub fn known() -> &'static [(u16, &'static str)] {
        &[
            (0x0F, "DisplayPort 1"),
            (0x10, "DisplayPort 2"),
            (0x11, "HDMI 1"),
            (0x12, "HDMI 2"),
            (0x1B, "USB-C"),
            (0x1C, "USB-C 2"),
            (0x03, "DVI 1"),
            (0x04, "DVI 2"),
            (0x01, "VGA 1"),
        ]
    }

    pub fn name(self) -> String {
        Self::known()
            .iter()
            .find(|(c, _)| *c == self.0)
            .map(|(_, n)| n.to_string())
            .unwrap_or_else(|| format!("Input 0x{:02X}", self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_packet_matches_known_bytes() {
        // Checksum verified against a Dell U2422H.
        assert_eq!(
            encode_get_vcp(0x60),
            [0x82, 0x01, 0x60, 0x6E ^ 0x51 ^ 0x82 ^ 0x01 ^ 0x60]
        );
    }

    #[test]
    fn set_packet() {
        let p = encode_set_vcp(0x60, 0x1B);
        assert_eq!(&p[..5], &[0x84, 0x03, 0x60, 0x00, 0x1B]);
        assert_eq!(p[5], 0x6E ^ 0x51 ^ 0x84 ^ 0x03 ^ 0x60 ^ 0x00 ^ 0x1B);
    }

    #[test]
    fn decode_dell_reply() {
        // Captured from a Dell U2422H on HDMI.
        let raw = [
            0x6e, 0x88, 0x02, 0x00, 0x60, 0x00, 0x12, 0x12, 0x11, 0x11, 0xd4, 0x6e,
        ];
        let (cur, max) = decode_get_vcp_reply(0x60, &raw).unwrap();
        assert_eq!(cur, 0x1111);
        assert_eq!(max, 0x1212);
        assert_eq!(normalize_input(cur), 0x11);
        assert_eq!(InputSource(0x11).name(), "HDMI 1");
        assert!(decode_get_vcp_reply(0x10, &raw).is_none());
    }
}
