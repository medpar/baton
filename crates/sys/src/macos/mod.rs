//! macOS backend.

mod ffi;
mod inject;
mod tap;

use std::ffi::c_void;
use std::time::Duration;

use baton_core::ddc;
use baton_core::geometry::{Display, Point, Rect};
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use core_foundation_sys::base::{CFRelease, CFTypeRef, kCFAllocatorDefault};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use parking_lot::Mutex;

use self::ffi::*;
use crate::{MonitorInfo, PermissionKind, Permissions, SysError};

pub use inject::Injector;
pub use tap::{HookHandle, start_hook};

/// Marks events Baton posts so its own tap can recognise them.
pub(crate) const INJECT_MAGIC: i64 = 0x4241_544F; // "BATO"

pub fn displays() -> Vec<Display> {
    let mut ids = [0u32; 16];
    let mut n = 0u32;
    // SAFETY: buffer of 16 ids, count written by CoreGraphics.
    unsafe {
        if CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut n) != 0 {
            return Vec::new();
        }
        let main = CGMainDisplayID();
        ids[..n as usize]
            .iter()
            .map(|&id| {
                let b = CGDisplayBounds(id);
                let mode = CGDisplayCopyDisplayMode(id);
                let scale = if mode.is_null() {
                    1.0
                } else {
                    let w = CGDisplayModeGetWidth(mode).max(1) as f64;
                    let pw = CGDisplayModeGetPixelWidth(mode) as f64;
                    CGDisplayModeRelease(mode);
                    (pw / w).max(1.0)
                };
                let builtin = CGDisplayIsBuiltin(id) != 0;
                Display {
                    id,
                    rect: Rect::new(b.origin.x, b.origin.y, b.size.width, b.size.height),
                    scale,
                    primary: id == main,
                    builtin,
                    name: if builtin {
                        "Built-in Display".into()
                    } else {
                        format!("Display {id}")
                    },
                }
            })
            .collect()
    }
}

pub fn cursor_pos() -> Option<Point> {
    // SAFETY: a null-source event reports the current cursor location.
    unsafe {
        let e = CGEventCreate(std::ptr::null_mut());
        if e.is_null() {
            return None;
        }
        let p = CGEventGetLocation(e);
        CFRelease(e.cast());
        Some(Point::new(p.x, p.y))
    }
}

pub fn warp_cursor(p: Point) {
    // SAFETY: plain CoreGraphics calls.
    unsafe {
        CGWarpMouseCursorPosition(CGPoint { x: p.x, y: p.y });
        CGAssociateMouseAndMouseCursorPosition(1);
    }
}

/// Freeze the local cursor while mouse movement is forwarded elsewhere.
pub fn set_cursor_frozen(frozen: bool) {
    // SAFETY: plain CoreGraphics call.
    unsafe {
        CGAssociateMouseAndMouseCursorPosition(if frozen { 0 } else { 1 });
    }
}

// ---------------------------------------------------------------------------
// DDC/CI through IOAVService (Apple silicon)
// ---------------------------------------------------------------------------

struct AvService {
    name: String,
    service: CFTypeRef,
}

impl Drop for AvService {
    fn drop(&mut self) {
        // SAFETY: retained by IOAVServiceCreateWithService.
        unsafe { CFRelease(self.service) };
    }
}

fn cfstr(s: &str) -> CFString {
    CFString::new(s)
}

fn display_name_for(entry: u32) -> Option<String> {
    // SAFETY: registry search returns a retained CFType or null.
    unsafe {
        let key = cfstr("DisplayAttributes");
        let v = IORegistryEntrySearchCFProperty(
            entry,
            c"IOService".as_ptr(),
            key.as_concrete_TypeRef(),
            kCFAllocatorDefault,
            kIORegistryIterateRecursively | kIORegistryIterateParents,
        );
        if v.is_null() {
            return None;
        }
        let attrs = CFType::wrap_under_create_rule(v);
        let dict = attrs.downcast::<CFDictionary>()?;
        let pa = dict.find(cfstr("ProductAttributes").as_CFTypeRef().cast())?;
        let pa = CFType::wrap_under_get_rule(*pa as CFTypeRef).downcast::<CFDictionary>()?;
        let name = pa.find(cfstr("ProductName").as_CFTypeRef().cast())?;
        let name = CFType::wrap_under_get_rule(*name as CFTypeRef).downcast::<CFString>()?;
        Some(name.to_string())
    }
}

fn registry_string(f: impl FnOnce(*mut std::ffi::c_char) -> i32, len: usize) -> Option<String> {
    let mut buf = vec![0 as std::ffi::c_char; len];
    if f(buf.as_mut_ptr()) != 0 {
        return None;
    }
    // SAFETY: IOKit wrote a NUL-terminated string into `buf`.
    Some(
        unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// Index N of the `dcpextN` coprocessor an IOAVService hangs off.
fn av_ext_index(service: u32) -> Option<String> {
    let mut cur = service;
    let mut found = None;
    // SAFETY: walking parents; every parent returned is released once.
    unsafe {
        for _ in 0..12 {
            let mut parent = 0u32;
            if IORegistryEntryGetParentEntry(cur, c"IOService".as_ptr(), &mut parent) != 0 {
                break;
            }
            if cur != service {
                IOObjectRelease(cur);
            }
            cur = parent;
            let name = registry_string(|b| IORegistryEntryGetName(cur, b), 128)
                .unwrap_or_default()
                .to_lowercase();
            if let Some(pos) = name.find("dcpext") {
                found = Some(
                    name[pos + 6..]
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect::<String>(),
                );
                break;
            }
        }
        if cur != service {
            IOObjectRelease(cur);
        }
    }
    found
}

/// Product names of external displays keyed by their `dispextN` index.
fn external_display_names() -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    // SAFETY: standard IOKit iteration; every object is released.
    unsafe {
        let mut iter = 0u32;
        if IOServiceGetMatchingServices(
            kIOMainPortDefault,
            IOServiceMatching(c"IOMobileFramebufferShim".as_ptr()),
            &mut iter,
        ) != 0
        {
            return out;
        }
        loop {
            let s = IOIteratorNext(iter);
            if s == 0 {
                break;
            }
            let path =
                registry_string(|b| IORegistryEntryGetPath(s, c"IOService".as_ptr(), b), 512)
                    .unwrap_or_default();
            if let Some(pos) = path.find("dispext") {
                let idx: String = path[pos + 7..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                let key = cfstr("DisplayAttributes");
                let v = IORegistryEntrySearchCFProperty(
                    s,
                    c"IOService".as_ptr(),
                    key.as_concrete_TypeRef(),
                    kCFAllocatorDefault,
                    kIORegistryIterateRecursively,
                );
                if !v.is_null() {
                    let attrs = CFType::wrap_under_create_rule(v);
                    let name = attrs.downcast::<CFDictionary>().and_then(|d| {
                        let pa = d.find(cfstr("ProductAttributes").as_CFTypeRef().cast())?;
                        let pa = CFType::wrap_under_get_rule(*pa as CFTypeRef)
                            .downcast::<CFDictionary>()?;
                        let n = pa.find(cfstr("ProductName").as_CFTypeRef().cast())?;
                        CFType::wrap_under_get_rule(*n as CFTypeRef)
                            .downcast::<CFString>()
                            .map(|s| s.to_string())
                    });
                    if let Some(n) = name {
                        out.insert(idx, n);
                    }
                }
            }
            IOObjectRelease(s);
        }
        IOObjectRelease(iter);
    }
    out
}

fn av_services() -> Vec<AvService> {
    let names = external_display_names();
    let mut out = Vec::new();
    // SAFETY: standard IOKit iteration; every object is released.
    unsafe {
        let mut iter = 0u32;
        if IOServiceGetMatchingServices(
            kIOMainPortDefault,
            IOServiceMatching(c"DCPAVServiceProxy".as_ptr()),
            &mut iter,
        ) != 0
        {
            return out;
        }
        let loc_key = cfstr("Location");
        let mut idx = 0;
        loop {
            let s = IOIteratorNext(iter);
            if s == 0 {
                break;
            }
            let loc = IORegistryEntryCreateCFProperty(
                s,
                loc_key.as_concrete_TypeRef(),
                kCFAllocatorDefault,
                0,
            );
            let external = if loc.is_null() {
                false
            } else {
                let v = CFType::wrap_under_create_rule(loc);
                v.downcast::<CFString>()
                    .map(|s| s.to_string() == "External")
                    .unwrap_or(false)
            };
            if external {
                let av = IOAVServiceCreateWithService(kCFAllocatorDefault, s);
                if !av.is_null() {
                    idx += 1;
                    let name = av_ext_index(s)
                        .and_then(|i| names.get(&i).cloned())
                        .or_else(|| display_name_for(s))
                        .unwrap_or_else(|| format!("External Display {idx}"));
                    out.push(AvService { name, service: av });
                }
            }
            IOObjectRelease(s);
        }
        IOObjectRelease(iter);
    }
    out
}

static DDC_LOCK: Mutex<()> = Mutex::new(());

fn select(services: Vec<AvService>, monitor: Option<&str>) -> Result<AvService, SysError> {
    let mut services = services;
    if services.is_empty() {
        return Err(SysError::NotFound(
            "no external display that supports DDC/CI".into(),
        ));
    }
    if let Some(name) = monitor {
        if let Some(i) = services
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
        {
            return Ok(services.swap_remove(i));
        }
    }
    Ok(services.swap_remove(0))
}

fn ddc_read(av: &AvService, vcp: u8) -> Result<(u16, u16), SysError> {
    let mut pkt = ddc::encode_get_vcp(vcp);
    for _ in 0..4 {
        // SAFETY: buffers sized as passed.
        let (w, r, reply) = unsafe {
            let w = IOAVServiceWriteI2C(
                av.service,
                ddc::DDC_ADDR as u32,
                ddc::DDC_SUBADDR as u32,
                pkt.as_mut_ptr().cast::<c_void>(),
                pkt.len() as u32,
            );
            std::thread::sleep(Duration::from_millis(45));
            let mut reply = [0u8; 12];
            let r = IOAVServiceReadI2C(
                av.service,
                ddc::DDC_ADDR as u32,
                ddc::DDC_SUBADDR as u32,
                reply.as_mut_ptr().cast::<c_void>(),
                reply.len() as u32,
            );
            (w, r, reply)
        };
        if w == 0 && r == 0 {
            if let Some(v) = ddc::decode_get_vcp_reply(vcp, &reply) {
                return Ok(v);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(SysError::Io(
        "the monitor did not answer the DDC/CI request".into(),
    ))
}

pub fn ddc_monitors() -> Vec<MonitorInfo> {
    let _g = DDC_LOCK.lock();
    av_services()
        .into_iter()
        .map(|s| {
            let input = ddc_read(&s, ddc::VCP_INPUT_SOURCE)
                .ok()
                .map(|(cur, _)| ddc::normalize_input(cur));
            MonitorInfo {
                name: s.name.clone(),
                input,
            }
        })
        .collect()
}

pub fn ddc_get_input(monitor: Option<&str>) -> Result<u16, SysError> {
    let _g = DDC_LOCK.lock();
    let av = select(av_services(), monitor)?;
    ddc_read(&av, ddc::VCP_INPUT_SOURCE).map(|(cur, _)| ddc::normalize_input(cur))
}

pub fn ddc_set_input(monitor: Option<&str>, input: u16) -> Result<(), SysError> {
    let _g = DDC_LOCK.lock();
    let av = select(av_services(), monitor)?;
    let mut pkt = ddc::encode_set_vcp(ddc::VCP_INPUT_SOURCE, input);
    let mut ok = false;
    for _ in 0..2 {
        // SAFETY: buffer sized as passed.
        let w = unsafe {
            IOAVServiceWriteI2C(
                av.service,
                ddc::DDC_ADDR as u32,
                ddc::DDC_SUBADDR as u32,
                pkt.as_mut_ptr().cast::<c_void>(),
                pkt.len() as u32,
            )
        };
        ok |= w == 0;
        std::thread::sleep(Duration::from_millis(25));
    }
    if ok {
        Ok(())
    } else {
        Err(SysError::Io("DDC/CI write failed".into()))
    }
}

// ---------------------------------------------------------------------------
// Permissions
// ---------------------------------------------------------------------------

pub fn permissions() -> Permissions {
    // SAFETY: preflight calls have no side effects.
    unsafe {
        Permissions {
            accessibility: AXIsProcessTrusted(),
            input_monitoring: CGPreflightListenEventAccess(),
            post_events: CGPreflightPostEventAccess(),
        }
    }
}

/// Show the system prompts for every missing permission.
pub fn request_permissions() {
    // SAFETY: standard permission requests.
    unsafe {
        if !AXIsProcessTrusted() {
            let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
            let opts = CFDictionary::from_CFType_pairs(&[(
                key.as_CFType(),
                CFBoolean::true_value().as_CFType(),
            )]);
            AXIsProcessTrustedWithOptions(opts.as_concrete_TypeRef() as CFDictionaryRef);
        }
        if !CGPreflightListenEventAccess() {
            CGRequestListenEventAccess();
        }
        if !CGPreflightPostEventAccess() {
            CGRequestPostEventAccess();
        }
    }
}

pub fn open_permission_settings(kind: PermissionKind) {
    let pane = match kind {
        PermissionKind::Accessibility => "Privacy_Accessibility",
        PermissionKind::InputMonitoring => "Privacy_ListenEvent",
        PermissionKind::LocalNetwork => "Privacy_LocalNetwork",
    };
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    let _ = std::process::Command::new("open").arg(url).spawn();
}

// ---------------------------------------------------------------------------
// Power and session
// ---------------------------------------------------------------------------

static AWAKE: Mutex<Option<u32>> = Mutex::new(None);
static ACTIVITY: Mutex<u32> = Mutex::new(0);

/// Keep the system from idle-sleeping (the display may still sleep).
pub fn set_keep_awake(on: bool) {
    let mut g = AWAKE.lock();
    // SAFETY: IOPM assertions are created and released in pairs.
    unsafe {
        match (on, *g) {
            (true, None) => {
                let mut id = 0u32;
                let t = cfstr("PreventUserIdleSystemSleep");
                let n = cfstr("Baton: another computer is in use");
                if IOPMAssertionCreateWithName(
                    t.as_concrete_TypeRef(),
                    255,
                    n.as_concrete_TypeRef(),
                    &mut id,
                ) == 0
                {
                    *g = Some(id);
                }
            }
            (false, Some(id)) => {
                IOPMAssertionRelease(id);
                *g = None;
            }
            _ => {}
        }
    }
}

/// Tell macOS the user is active, which resets the idle timers that start
/// the screen saver, display sleep and the screen lock.
pub fn declare_user_activity() {
    let mut id = ACTIVITY.lock();
    let n = cfstr("Baton: input forwarded to another computer");
    // SAFETY: reuses the same assertion id on every call.
    unsafe {
        IOPMAssertionDeclareUserActivity(n.as_concrete_TypeRef(), 0, &mut *id);
    }
}

pub fn screen_locked() -> bool {
    // SAFETY: copy rule; wrapped for release.
    unsafe {
        let d = CGSessionCopyCurrentDictionary();
        if d.is_null() {
            return false;
        }
        let dict = CFDictionary::<CFString, CFType>::wrap_under_create_rule(d);
        dict.find(cfstr("CGSSessionScreenIsLocked"))
            .and_then(|v| v.downcast::<CFBoolean>())
            .map(bool::from)
            .unwrap_or(false)
    }
}

/// Another app enabled Secure Keyboard Entry: the event tap cannot see keys.
pub fn secure_input_active() -> bool {
    // SAFETY: read-only query.
    unsafe { IsSecureEventInputEnabled() }
}

pub fn computer_name() -> String {
    // SAFETY: copy rule; wrapped for release.
    unsafe {
        let s = SCDynamicStoreCopyComputerName(std::ptr::null(), std::ptr::null_mut());
        if s.is_null() {
            return "Mac".into();
        }
        CFString::wrap_under_create_rule(s as CFStringRef).to_string()
    }
}

/// Seconds since the last physical keyboard or mouse input on this computer.
/// The MacBook's lid is closed (clamshell mode): its own keyboard and
/// trackpad can't be in use.
pub fn lid_closed() -> bool {
    // SAFETY: standard IOKit iteration; every object is released and the
    // property follows the create rule.
    unsafe {
        let mut iter = 0u32;
        if IOServiceGetMatchingServices(
            kIOMainPortDefault,
            IOServiceMatching(c"IOPMrootDomain".as_ptr()),
            &mut iter,
        ) != 0
        {
            return false;
        }
        let key = cfstr("AppleClamshellState");
        let mut closed = false;
        loop {
            let s = IOIteratorNext(iter);
            if s == 0 {
                break;
            }
            let v = IORegistryEntryCreateCFProperty(
                s,
                key.as_concrete_TypeRef(),
                kCFAllocatorDefault,
                0,
            );
            if !v.is_null() {
                closed |= CFType::wrap_under_create_rule(v)
                    .downcast::<CFBoolean>()
                    .is_some_and(bool::from);
            }
            IOObjectRelease(s);
        }
        IOObjectRelease(iter);
        closed
    }
}

pub fn idle_seconds() -> f64 {
    // SAFETY: read-only query; u32::MAX is kCGAnyInputEventType.
    unsafe { CGEventSourceSecondsSinceLastEventType(kCGEventSourceStateHIDSystemState, u32::MAX) }
}

pub fn clipboard_change_count() -> u64 {
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: documented NSPasteboard API.
        unsafe {
            let pb: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
            if pb.is_null() {
                return 0;
            }
            let n: isize = msg_send![pb, changeCount];
            n as u64
        }
    })
}
