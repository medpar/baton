//! HID++ 2.0 message encoding for Logitech devices.
//!
//! Only the long report (ID 0x11, 20 bytes) is used: it is the only report
//! Bluetooth LE devices accept, and USB devices accept it too.

pub const VENDOR_LOGITECH: u16 = 0x046D;
pub const REPORT_ID_SHORT: u8 = 0x10;
pub const REPORT_ID_LONG: u8 = 0x11;
pub const LONG_LEN: usize = 20;
/// Device index for a device connected directly (Bluetooth or USB cable).
pub const DEVICE_DIRECT: u8 = 0xFF;
/// HID usage page of the HID++ collection on Bluetooth LE devices.
pub const USAGE_PAGE_BLE: u16 = 0xFF43;
/// HID usage page of the HID++ collection on USB receivers and wired devices.
pub const USAGE_PAGE_USB: u16 = 0xFF00;
/// Software id stamped on our requests (distinguishes us from Logi Options+
/// or OpenLogi running at the same time). Range 1..=15.
pub const SW_ID: u8 = 0x0B;

/// HID++ 2.0 feature identifiers used by Baton.
pub mod feature {
    pub const ROOT: u16 = 0x0000;
    pub const FEATURE_SET: u16 = 0x0001;
    pub const DEVICE_INFO: u16 = 0x0003;
    pub const DEVICE_NAME: u16 = 0x0005;
    pub const BATTERY_STATUS: u16 = 0x1000;
    pub const UNIFIED_BATTERY: u16 = 0x1004;
    pub const CHANGE_HOST: u16 = 0x1814;
    pub const HOSTS_INFO: u16 = 0x1815;
}

/// A HID++ 2.0 request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub device: u8,
    pub feature_index: u8,
    pub function: u8,
    pub sw_id: u8,
    pub params: Vec<u8>,
}

impl Request {
    pub fn new(device: u8, feature_index: u8, function: u8, params: &[u8]) -> Self {
        Self {
            device,
            feature_index,
            function,
            sw_id: SW_ID,
            params: params.to_vec(),
        }
    }

    pub fn encode(&self) -> [u8; LONG_LEN] {
        let mut b = [0u8; LONG_LEN];
        b[0] = REPORT_ID_LONG;
        b[1] = self.device;
        b[2] = self.feature_index;
        b[3] = ((self.function & 0x0F) << 4) | (self.sw_id & 0x0F);
        let n = self.params.len().min(LONG_LEN - 4);
        b[4..4 + n].copy_from_slice(&self.params[..n]);
        b
    }

    /// Root.getFeature(featureId) — resolves a feature id to its index.
    pub fn get_feature(device: u8, feature_id: u16) -> Self {
        Self::new(device, 0x00, 0, &feature_id.to_be_bytes())
    }
}

/// A HID++ 2.0 response or error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub device: u8,
    pub feature_index: u8,
    pub function: u8,
    pub sw_id: u8,
    pub params: Vec<u8>,
    /// HID++ 2.0 error code when the device rejected the request.
    pub error: Option<u8>,
}

impl Response {
    /// Parse a short or long input report.
    pub fn parse(report: &[u8]) -> Option<Response> {
        if report.len() < 4 {
            return None;
        }
        match report[0] {
            REPORT_ID_LONG | REPORT_ID_SHORT => {}
            _ => return None,
        }
        let device = report[1];
        if report[2] == 0xFF && report.len() >= 6 {
            // Error: [id, dev, 0xFF, feature_index, fn|sw, code]
            return Some(Response {
                device,
                feature_index: report[3],
                function: report[4] >> 4,
                sw_id: report[4] & 0x0F,
                params: vec![],
                error: Some(report[5]),
            });
        }
        Some(Response {
            device,
            feature_index: report[2],
            function: report[3] >> 4,
            sw_id: report[3] & 0x0F,
            params: report[4..].to_vec(),
            error: None,
        })
    }

    /// Whether this response answers `req`.
    pub fn answers(&self, req: &Request) -> bool {
        self.device == req.device
            && self.feature_index == req.feature_index
            && self.function == req.function
            && self.sw_id == req.sw_id
    }
}

/// Decoded `ChangeHost.getHostInfo` (0x1814 fn 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostInfo {
    pub host_count: u8,
    /// Zero-based index of the channel the device is connected to now.
    pub current: u8,
}

pub fn parse_host_info(params: &[u8]) -> Option<HostInfo> {
    if params.len() < 2 || params[0] == 0 {
        return None;
    }
    Some(HostInfo {
        host_count: params[0],
        current: params[1],
    })
}

/// Battery percentage from UNIFIED_BATTERY.getStatus (fn 1) or BATTERY_STATUS fn 0.
pub fn parse_battery(feature: u16, params: &[u8]) -> Option<u8> {
    match feature {
        feature::UNIFIED_BATTERY => params.first().copied().filter(|p| *p <= 100),
        feature::BATTERY_STATUS => params.first().copied().filter(|p| *p > 0 && *p <= 100),
        _ => None,
    }
}

/// Unit id from DEVICE_INFO.getDeviceInfo (fn 0): bytes 1..5.
pub fn parse_unit_id(params: &[u8]) -> Option<String> {
    if params.len() < 5 {
        return None;
    }
    let id = &params[1..5];
    if id.iter().all(|b| *b == 0) {
        return None;
    }
    Some(hex::encode_upper(id))
}

pub fn error_name(code: u8) -> &'static str {
    match code {
        0 => "no error",
        1 => "unknown",
        2 => "invalid argument",
        3 => "out of range",
        4 => "hardware error",
        5 => "logitech internal",
        6 => "invalid feature index",
        7 => "invalid function",
        8 => "busy",
        9 => "unsupported",
        _ => "unexpected error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_get_feature() {
        let r = Request::get_feature(DEVICE_DIRECT, feature::CHANGE_HOST);
        let b = r.encode();
        assert_eq!(&b[..6], &[0x11, 0xFF, 0x00, 0x0B, 0x18, 0x14]);
        assert_eq!(b.len(), 20);
    }

    #[test]
    fn set_current_host_encoding() {
        let r = Request::new(DEVICE_DIRECT, 0x0A, 1, &[1]);
        assert_eq!(&r.encode()[..5], &[0x11, 0xFF, 0x0A, 0x1B, 0x01]);
    }

    #[test]
    fn parse_response_and_match() {
        let req = Request::new(DEVICE_DIRECT, 0x0A, 0, &[]);
        let mut rep = [0u8; 20];
        rep[..6].copy_from_slice(&[0x11, 0xFF, 0x0A, 0x0B, 0x03, 0x01]);
        let resp = Response::parse(&rep).unwrap();
        assert!(resp.answers(&req));
        assert_eq!(
            parse_host_info(&resp.params),
            Some(HostInfo {
                host_count: 3,
                current: 1
            })
        );
    }

    #[test]
    fn parse_error() {
        let rep = [0x11, 0xFF, 0xFF, 0x0A, 0x1B, 0x07, 0, 0];
        let resp = Response::parse(&rep).unwrap();
        assert_eq!(resp.error, Some(7));
        assert_eq!(resp.feature_index, 0x0A);
        assert_eq!(resp.function, 1);
        assert_eq!(error_name(7), "invalid function");
    }

    #[test]
    fn unit_id() {
        assert_eq!(
            parse_unit_id(&[2, 0xDE, 0xAD, 0xBE, 0xEF, 0]),
            Some("DEADBEEF".into())
        );
        assert_eq!(parse_unit_id(&[2, 0, 0, 0, 0]), None);
    }
}
