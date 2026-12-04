//! Logitech HID++ 2.0 device access through hidapi (macOS and Windows).
//!
//! Only devices connected directly (Bluetooth LE or cable, device index 0xFF)
//! are handled; that covers Bluetooth Easy-Switch mice like the MX Anywhere 3.

use std::collections::HashMap;
use std::ffi::CString;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use baton_core::hidpp::{
    self, DEVICE_DIRECT, HostInfo, Request, Response, USAGE_PAGE_BLE, USAGE_PAGE_USB,
    VENDOR_LOGITECH, feature,
};
use hidapi::{BusType, HidApi, HidDevice};
use parking_lot::Mutex;

#[derive(Debug, thiserror::Error)]
pub enum HidError {
    #[error("HID backend unavailable: {0}")]
    Unavailable(String),
    #[error("HID I/O: {0}")]
    Io(#[from] hidapi::HidError),
    #[error("no answer from the device")]
    Timeout,
    #[error("device error: {0}")]
    Device(&'static str),
    #[error("feature {0:#06x} not supported")]
    Unsupported(u16),
}

/// A HID++ capable interface found during a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub path: CString,
    pub product_id: u16,
    pub product: String,
    pub bluetooth: bool,
}

fn api() -> Result<&'static Mutex<HidApi>, HidError> {
    static API: OnceLock<Result<Mutex<HidApi>, String>> = OnceLock::new();
    API.get_or_init(|| {
        #[allow(unused_mut)]
        let mut api = HidApi::new().map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        api.set_open_exclusive(false);
        Ok(Mutex::new(api))
    })
    .as_ref()
    .map_err(|e| HidError::Unavailable(e.clone()))
}

/// Enumerate Logitech HID++ interfaces.
pub fn scan() -> Result<Vec<Candidate>, HidError> {
    let api = api()?;
    let mut api = api.lock();
    api.reset_devices()?;
    api.add_devices(VENDOR_LOGITECH, 0)?;
    let mut out: Vec<Candidate> = Vec::new();
    for d in api.device_list() {
        let page = d.usage_page();
        let usage = d.usage();
        let hidpp_iface = (page == USAGE_PAGE_BLE && usage == 0x0202)
            || (page == USAGE_PAGE_USB && usage == 0x0002);
        if !hidpp_iface {
            continue;
        }
        let path = d.path().to_owned();
        if out.iter().any(|c| c.path == path) {
            continue;
        }
        out.push(Candidate {
            path,
            product_id: d.product_id(),
            product: d.product_string().unwrap_or("Logitech device").to_string(),
            bluetooth: matches!(d.bus_type(), BusType::Bluetooth) || page == USAGE_PAGE_BLE,
        });
    }
    Ok(out)
}

/// External input devices connected right now (USB or Bluetooth), as opposed
/// to a laptop's built-in keyboard and trackpad.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExternalInput {
    pub keyboard: bool,
    pub pointer: bool,
}

/// An external pointing device moved within the last `ms` milliseconds.
/// Known on Windows only (from raw input); elsewhere always `false`.
pub fn external_pointer_active_within(ms: u64) -> bool {
    #[cfg(windows)]
    {
        crate::platform::recent_external_input(ms).1
    }
    #[cfg(not(windows))]
    {
        let _ = ms;
        false
    }
}

/// `external_input` is free to call here (no device enumeration).
pub const EXTERNAL_INPUT_IS_CHEAP: bool = cfg!(windows);

/// Windows keeps listing a paired Bluetooth mouse while it is connected to
/// another computer, so a changed device list does not show it coming or
/// going: ask the mouse instead ([`host_info_at`]), and look for it when
/// a Logitech mouse moves ([`logitech_pointer_active_within`]).
pub const LISTS_ABSENT_DEVICES: bool = cfg!(windows);

/// A Logitech mouse moved within the last `ms` milliseconds (Windows, from
/// raw input); elsewhere always `false`.
pub fn logitech_pointer_active_within(ms: u64) -> bool {
    #[cfg(windows)]
    {
        crate::platform::recent_logitech_pointer(ms)
    }
    #[cfg(not(windows))]
    {
        let _ = ms;
        false
    }
}

/// macOS: connected USB/Bluetooth keyboards and pointers (IOKit drops
/// Bluetooth devices when they disconnect). Windows lists paired Bluetooth
/// devices even while they are connected to another computer, so there it
/// means "sent input in the last 30 minutes".
#[cfg(windows)]
pub fn external_input() -> ExternalInput {
    let (keyboard, pointer) = crate::platform::recent_external_input(30 * 60 * 1000);
    ExternalInput { keyboard, pointer }
}

#[cfg(not(windows))]
pub fn external_input() -> ExternalInput {
    // Lid closed: the built-in keyboard and trackpad can't be used, so all
    // input here comes from external devices (even if one is dozing).
    if crate::platform::lid_closed() {
        return ExternalInput {
            keyboard: true,
            pointer: true,
        };
    }
    let mut out = ExternalInput::default();
    let Ok(api) = api() else { return out };
    let mut api = api.lock();
    if api.reset_devices().is_err() || api.add_devices(0, 0).is_err() {
        return out;
    }
    for d in api.device_list() {
        let external =
            matches!(d.bus_type(), BusType::Usb | BusType::Bluetooth) && d.vendor_id() != 0;
        if !external || d.usage_page() != 0x01 {
            continue;
        }
        match d.usage() {
            0x06 => out.keyboard = true,
            0x02 => out.pointer = true,
            _ => {}
        }
    }
    out
}

/// An open HID++ device.
pub struct Hidpp {
    dev: HidDevice,
    index: u8,
    features: HashMap<u16, Option<u8>>,
    pub candidate: Candidate,
}

impl Hidpp {
    pub fn open(c: &Candidate) -> Result<Self, HidError> {
        let api = api()?;
        let dev = api.lock().open_path(&c.path)?;
        Ok(Self {
            dev,
            index: DEVICE_DIRECT,
            features: HashMap::new(),
            candidate: c.clone(),
        })
    }

    fn request(&mut self, req: Request, timeout: Duration) -> Result<Response, HidError> {
        self.dev.write(&req.encode())?;
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 64];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(HidError::Timeout);
            }
            let n = self
                .dev
                .read_timeout(&mut buf, left.as_millis().clamp(1, 1000) as i32)?;
            if n == 0 {
                continue;
            }
            let Some(r) = Response::parse(&buf[..n]) else {
                continue;
            };
            if r.device != req.device || r.sw_id != req.sw_id {
                continue;
            }
            if let Some(code) = r.error {
                if r.feature_index == req.feature_index && r.function == req.function {
                    return Err(HidError::Device(hidpp::error_name(code)));
                }
                continue;
            }
            if r.answers(&req) {
                return Ok(r);
            }
        }
    }

    /// Feature index for `id`, cached. `None` when unsupported.
    pub fn feature(&mut self, id: u16) -> Result<Option<u8>, HidError> {
        if let Some(v) = self.features.get(&id) {
            return Ok(*v);
        }
        let r = self.request(
            Request::get_feature(self.index, id),
            Duration::from_millis(600),
        )?;
        let idx = r
            .params
            .first()
            .copied()
            .filter(|i| *i != 0 || id == feature::ROOT);
        self.features.insert(id, idx);
        Ok(idx)
    }

    fn call(&mut self, id: u16, function: u8, params: &[u8]) -> Result<Vec<u8>, HidError> {
        let idx = self.feature(id)?.ok_or(HidError::Unsupported(id))?;
        let r = self.request(
            Request::new(self.index, idx, function, params),
            Duration::from_millis(600),
        )?;
        Ok(r.params)
    }

    /// Easy-Switch channel count and current channel.
    pub fn host_info(&mut self) -> Result<Option<HostInfo>, HidError> {
        match self.call(feature::CHANGE_HOST, 0, &[]) {
            Ok(p) => Ok(hidpp::parse_host_info(&p)),
            Err(HidError::Unsupported(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Move the device to Easy-Switch channel `channel` (zero-based). The
    /// device drops this connection immediately, so no reply is awaited.
    pub fn set_host(&mut self, channel: u8) -> Result<(), HidError> {
        let idx = self
            .feature(feature::CHANGE_HOST)?
            .ok_or(HidError::Unsupported(feature::CHANGE_HOST))?;
        let req = Request::new(self.index, idx, 1, &[channel]);
        self.dev.write(&req.encode())?;
        Ok(())
    }

    /// Host names stored for each Easy-Switch channel (HOSTS_INFO 0x1815),
    /// e.g. the Bluetooth names of the paired computers. `None` for empty
    /// channels or when the device does not report names.
    pub fn host_names(&mut self, count: u8) -> Vec<Option<String>> {
        let mut out = Vec::with_capacity(count as usize);
        for host in 0..count {
            let name = (|| {
                let info = self.call(feature::HOSTS_INFO, 1, &[host]).ok()?;
                // [host, status, bus, pages, name_len, name_max_len]
                if info.len() < 5 || info[1] == 0 {
                    return None;
                }
                let len = info[4] as usize;
                let mut name = Vec::with_capacity(len);
                while name.len() < len {
                    let chunk = self
                        .call(feature::HOSTS_INFO, 3, &[host, name.len() as u8])
                        .ok()?;
                    // [host, offset, chars...]
                    let take = (len - name.len()).min(chunk.len().saturating_sub(2));
                    if take == 0 {
                        break;
                    }
                    name.extend_from_slice(&chunk[2..2 + take]);
                }
                let s = String::from_utf8_lossy(&name)
                    .trim_matches(char::from(0))
                    .trim()
                    .to_string();
                (!s.is_empty()).then_some(s)
            })();
            out.push(name);
        }
        out
    }

    pub fn battery(&mut self) -> Option<u8> {
        if let Ok(p) = self.call(feature::UNIFIED_BATTERY, 1, &[]) {
            return hidpp::parse_battery(feature::UNIFIED_BATTERY, &p);
        }
        self.call(feature::BATTERY_STATUS, 0, &[])
            .ok()
            .and_then(|p| hidpp::parse_battery(feature::BATTERY_STATUS, &p))
    }

    pub fn unit_id(&mut self) -> Option<String> {
        self.call(feature::DEVICE_INFO, 0, &[])
            .ok()
            .and_then(|p| hidpp::parse_unit_id(&p))
    }

    pub fn name(&mut self) -> Option<String> {
        let len = *self.call(feature::DEVICE_NAME, 0, &[]).ok()?.first()? as usize;
        let mut name = Vec::with_capacity(len);
        while name.len() < len {
            let chunk = self
                .call(feature::DEVICE_NAME, 1, &[name.len() as u8])
                .ok()?;
            let take = (len - name.len()).min(chunk.len());
            if take == 0 {
                break;
            }
            name.extend_from_slice(&chunk[..take]);
        }
        let s = String::from_utf8_lossy(&name)
            .trim_matches(char::from(0))
            .trim()
            .to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

/// Summary of a Logitech device that supports Easy-Switch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogiDevice {
    pub candidate: Candidate,
    pub unit_id: String,
    pub name: String,
    pub host: HostInfo,
    pub battery: Option<u8>,
    /// Name of the computer paired on each channel, when known.
    pub hosts: Vec<Option<String>>,
}

/// Scan and probe every Easy-Switch capable Logitech device.
pub fn probe_all() -> Vec<LogiDevice> {
    let Ok(cands) = scan() else { return Vec::new() };
    let mut out = Vec::new();
    for c in cands {
        let Ok(mut dev) = Hidpp::open(&c) else {
            continue;
        };
        let Ok(Some(host)) = dev.host_info() else {
            continue;
        };
        let unit_id = dev
            .unit_id()
            .unwrap_or_else(|| format!("PID{:04X}", c.product_id));
        let name = dev.name().unwrap_or_else(|| c.product.clone());
        let battery = dev.battery();
        let hosts = dev.host_names(host.host_count);
        out.push(LogiDevice {
            candidate: c,
            unit_id,
            name,
            host,
            battery,
            hosts,
        });
    }
    out
}

/// The Easy-Switch state of a device already found by a scan: two short
/// requests instead of a full probe. `None` when it does not answer (it is
/// connected to another computer).
pub fn host_info_at(c: &Candidate) -> Option<HostInfo> {
    Hidpp::open(c).ok()?.host_info().ok().flatten()
}

/// Send a device already found by a scan to `channel`, without probing
/// every device first.
pub fn switch_device_at(c: &Candidate, channel: u8) -> Result<(), HidError> {
    Hidpp::open(c)?.set_host(channel)
}

/// Send the device with `unit_id` (or the first Easy-Switch device) to
/// `channel`. Returns the device that was switched.
pub fn switch_device(unit_id: Option<&str>, channel: u8) -> Result<LogiDevice, HidError> {
    let devices = probe_all();
    let dev = devices
        .into_iter()
        .find(|d| unit_id.is_none_or(|u| d.unit_id == u))
        .ok_or(HidError::Unavailable(
            "no Easy-Switch device connected".into(),
        ))?;
    if channel >= dev.host.host_count {
        return Err(HidError::Device("channel out of range"));
    }
    let mut h = Hidpp::open(&dev.candidate)?;
    h.set_host(channel)?;
    Ok(dev)
}
