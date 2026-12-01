//! DDC/CI through dxva2 (Monitor Configuration API) and monitor names
//! through the DisplayConfig API.

use std::collections::HashMap;
use std::ptr::null_mut;
use std::time::Duration;

use baton_core::ddc::{VCP_INPUT_SOURCE, normalize_input};
use parking_lot::Mutex;
use windows_sys::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
    DestroyPhysicalMonitors, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    GetVCPFeatureAndVCPFeatureReply, PHYSICAL_MONITOR, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    SetVCPFeature,
};
use windows_sys::Win32::Foundation::HANDLE;

use super::{DpiScope, from_wide, monitor_handles, monitor_info};
use crate::{MonitorInfo, SysError};

static DDC_LOCK: Mutex<()> = Mutex::new(());

/// GDI device name (`\\.\DISPLAY1`) -> (friendly monitor name, internal panel).
pub(crate) fn friendly_names() -> HashMap<String, (String, bool)> {
    let mut out = HashMap::new();
    let (mut np, mut nm) = (0u32, 0u32);
    // SAFETY: out-parameters are locals.
    if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) } != 0 {
        return out;
    }
    // SAFETY: plain data structures; all-zero values are valid.
    let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> =
        (0..np).map(|_| unsafe { std::mem::zeroed() }).collect();
    // SAFETY: as above.
    let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> =
        (0..nm).map(|_| unsafe { std::mem::zeroed() }).collect();
    // SAFETY: arrays sized as announced; counts updated in place.
    let rc = unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut np,
            paths.as_mut_ptr(),
            &mut nm,
            modes.as_mut_ptr(),
            null_mut(),
        )
    };
    if rc != 0 {
        return out;
    }
    paths.truncate(np as usize);
    for p in &paths {
        // SAFETY: plain data; header filled below.
        let mut src: DISPLAYCONFIG_SOURCE_DEVICE_NAME = unsafe { std::mem::zeroed() };
        src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        src.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
        src.header.adapterId = p.sourceInfo.adapterId;
        src.header.id = p.sourceInfo.id;
        // SAFETY: header describes a DISPLAYCONFIG_SOURCE_DEVICE_NAME of the announced size.
        if unsafe { DisplayConfigGetDeviceInfo(&mut src.header) } != 0 {
            continue;
        }
        // SAFETY: plain data; header filled below.
        let mut tgt: DISPLAYCONFIG_TARGET_DEVICE_NAME = unsafe { std::mem::zeroed() };
        tgt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        tgt.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
        tgt.header.adapterId = p.targetInfo.adapterId;
        tgt.header.id = p.targetInfo.id;
        // SAFETY: header describes a DISPLAYCONFIG_TARGET_DEVICE_NAME of the announced size.
        if unsafe { DisplayConfigGetDeviceInfo(&mut tgt.header) } != 0 {
            continue;
        }
        let tech = tgt.outputTechnology;
        let internal = tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
            || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
            || tech == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED;
        let friendly = from_wide(&tgt.monitorFriendlyDeviceName);
        let name = if friendly.is_empty() && internal {
            "Built-in Display".to_string()
        } else {
            friendly
        };
        out.entry(from_wide(&src.viewGdiDeviceName))
            .or_insert((name, internal));
    }
    out
}

struct Physical {
    handle: HANDLE,
    description: String,
    friendly: Option<String>,
    internal: bool,
}

impl Physical {
    fn name(&self) -> String {
        self.friendly
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.description.clone())
    }

    fn matches(&self, sel: &str) -> bool {
        self.name().eq_ignore_ascii_case(sel) || self.description.eq_ignore_ascii_case(sel)
    }
}

/// Physical monitor handles for every display; destroyed on drop.
#[derive(Default)]
struct PhysicalSet {
    groups: Vec<Vec<PHYSICAL_MONITOR>>,
    items: Vec<Physical>,
}

impl Drop for PhysicalSet {
    fn drop(&mut self) {
        for g in &self.groups {
            // SAFETY: arrays filled by GetPhysicalMonitorsFromHMONITOR, destroyed once.
            unsafe { DestroyPhysicalMonitors(g.len() as u32, g.as_ptr()) };
        }
    }
}

fn enumerate() -> PhysicalSet {
    let _dpi = DpiScope::enter();
    let names = friendly_names();
    let mut set = PhysicalSet::default();
    for h in monitor_handles() {
        let (friendly, internal) = monitor_info(h)
            .and_then(|m| names.get(&m.device).cloned())
            .map(|(n, i)| (Some(n), i))
            .unwrap_or((None, false));
        let mut n = 0u32;
        // SAFETY: out-parameter is a local.
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(h, &mut n) } == 0 || n == 0 {
            continue;
        }
        // SAFETY: PHYSICAL_MONITOR is plain data; all-zero is valid.
        let mut arr: Vec<PHYSICAL_MONITOR> =
            (0..n).map(|_| unsafe { std::mem::zeroed() }).collect();
        // SAFETY: `arr` holds `n` elements.
        if unsafe { GetPhysicalMonitorsFromHMONITOR(h, n, arr.as_mut_ptr()) } == 0 {
            continue;
        }
        for pm in &arr {
            // PHYSICAL_MONITOR is packed: copy the fields out by value.
            let handle = pm.hPhysicalMonitor;
            let desc = pm.szPhysicalMonitorDescription;
            set.items.push(Physical {
                handle,
                description: from_wide(&desc),
                friendly: friendly.clone(),
                internal,
            });
        }
        set.groups.push(arr);
    }
    set
}

fn read_input(handle: HANDLE) -> Option<u16> {
    for attempt in 0..2 {
        let (mut cur, mut max) = (0u32, 0u32);
        // SAFETY: valid physical monitor handle; the code-type pointer is optional.
        let ok = unsafe {
            GetVCPFeatureAndVCPFeatureReply(
                handle,
                VCP_INPUT_SOURCE,
                null_mut(),
                &mut cur,
                &mut max,
            )
        };
        if ok != 0 {
            return Some(normalize_input(cur as u16));
        }
        if attempt == 0 {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    None
}

/// The monitor to drive and, when already read, its current input.
fn select(set: &PhysicalSet, monitor: Option<&str>) -> Option<(usize, Option<u16>)> {
    if let Some(sel) = monitor
        && let Some(i) = set.items.iter().position(|p| p.matches(sel))
    {
        return Some((i, None));
    }
    set.items
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.internal)
        .find_map(|(i, p)| read_input(p.handle).map(|v| (i, Some(v))))
}

pub fn ddc_monitors() -> Vec<MonitorInfo> {
    let _g = DDC_LOCK.lock();
    let set = enumerate();
    set.items
        .iter()
        .filter(|p| !p.internal)
        .map(|p| MonitorInfo {
            name: p.name(),
            input: read_input(p.handle),
        })
        .collect()
}

pub fn ddc_get_input(monitor: Option<&str>) -> Result<u16, SysError> {
    let _g = DDC_LOCK.lock();
    let set = enumerate();
    let (i, input) = select(&set, monitor)
        .ok_or_else(|| SysError::NotFound("no monitor answers DDC/CI".into()))?;
    input
        .or_else(|| read_input(set.items[i].handle))
        .ok_or_else(|| SysError::Io("the monitor did not answer the DDC/CI request".into()))
}

pub fn ddc_set_input(monitor: Option<&str>, input: u16) -> Result<(), SysError> {
    let _g = DDC_LOCK.lock();
    let set = enumerate();
    // A monitor showing another computer may not answer reads but still
    // accept writes: fall back to the first external monitor.
    let index = select(&set, monitor)
        .map(|(i, _)| i)
        .or_else(|| set.items.iter().position(|p| !p.internal))
        .ok_or_else(|| SysError::NotFound("no external monitor found".into()))?;
    let handle = set.items[index].handle;
    for attempt in 0..2 {
        // SAFETY: valid physical monitor handle.
        if unsafe { SetVCPFeature(handle, VCP_INPUT_SOURCE, input as u32) } != 0 {
            return Ok(());
        }
        if attempt == 0 {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Err(SysError::Io("DDC/CI write failed".into()))
}
