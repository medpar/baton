//! Synthesizes keyboard and mouse events on macOS.
#![allow(non_upper_case_globals)]

use std::collections::HashSet;
use std::time::{Duration, Instant};

use baton_core::geometry::{Layout, Point};
use baton_core::keys::{self, Key, ModState, PAGE_CONSUMER, k};
use core_foundation_sys::base::CFRelease;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSPoint;

use super::INJECT_MAGIC;
use super::ffi::*;
use crate::SysError;

const DOUBLE_CLICK: Duration = Duration::from_millis(500);

pub struct Injector {
    src: CGEventSourceRef,
    held: ModState,
    keys_down: HashSet<Key>,
    buttons: u8,
    last_click: Option<(Instant, Point, u8, i64)>,
    click_count: i64,
    layout: Layout,
    layout_at: Instant,
    wheel_acc: (f64, f64),
}

// SAFETY: the event source is only used through &mut self; CoreGraphics event
// sources may be used from any thread.
unsafe impl Send for Injector {}

impl Injector {
    pub fn new() -> Result<Self, SysError> {
        // SAFETY: plain constructor; released in Drop.
        let src = unsafe { CGEventSourceCreate(kCGEventSourceStateHIDSystemState) };
        if src.is_null() {
            return Err(SysError::Other("CGEventSourceCreate failed".into()));
        }
        unsafe { CGEventSourceSetLocalEventsSuppressionInterval(src, 0.0) };
        Ok(Self {
            src,
            held: ModState::default(),
            keys_down: HashSet::new(),
            buttons: 0,
            last_click: None,
            click_count: 1,
            layout: Layout::new(super::displays()),
            layout_at: Instant::now(),
            wheel_acc: (0.0, 0.0),
        })
    }

    fn flags(&self) -> u64 {
        let b = self.held.0;
        let mut f = 0u64;
        let pairs: [(u8, u64, u64); 8] = [
            (0, kCGEventFlagMaskControl, NX_DEVICELCTLKEYMASK),
            (1, kCGEventFlagMaskShift, NX_DEVICELSHIFTKEYMASK),
            (2, kCGEventFlagMaskAlternate, NX_DEVICELALTKEYMASK),
            (3, kCGEventFlagMaskCommand, NX_DEVICELCMDKEYMASK),
            (4, kCGEventFlagMaskControl, NX_DEVICERCTLKEYMASK),
            (5, kCGEventFlagMaskShift, NX_DEVICERSHIFTKEYMASK),
            (6, kCGEventFlagMaskAlternate, NX_DEVICERALTKEYMASK),
            (7, kCGEventFlagMaskCommand, NX_DEVICERCMDKEYMASK),
        ];
        for (bit, generic, device) in pairs {
            if b & (1 << bit) != 0 {
                f |= generic | device;
            }
        }
        f | kCGEventFlagMaskNonCoalesced
    }

    fn post(&self, e: CGEventRef) {
        if e.is_null() {
            return;
        }
        // SAFETY: `e` is a freshly created event we own.
        unsafe {
            CGEventSetIntegerValueField(e, kCGEventSourceUserData, INJECT_MAGIC);
            CGEventPost(kCGHIDEventTap, e);
            CFRelease(e.cast());
        }
    }

    fn layout(&mut self) -> &Layout {
        if self.layout_at.elapsed() > Duration::from_secs(2) || self.layout.is_empty() {
            self.layout = Layout::new(super::displays());
            self.layout_at = Instant::now();
        }
        &self.layout
    }

    pub fn key(&mut self, key: Key, down: bool) {
        if key.page() == PAGE_CONSUMER {
            self.media_key(key, down);
            return;
        }
        let Some(code) = keys::to_mac(key) else {
            return;
        };
        self.held.update(key, down);
        if down {
            self.keys_down.insert(key);
        } else {
            self.keys_down.remove(&key);
        }
        // SAFETY: event created from our source and posted by `post`.
        unsafe {
            let e = CGEventCreateKeyboardEvent(self.src, code, down);
            if e.is_null() {
                return;
            }
            if key.is_modifier() || key == k::CAPS_LOCK {
                CGEventSetType(e, kCGEventFlagsChanged);
            }
            let mut flags = self.flags();
            if key == k::CAPS_LOCK && down {
                flags |= kCGEventFlagMaskAlphaShift;
            }
            CGEventSetFlags(e, flags);
            self.post(e);
        }
    }

    fn media_key(&mut self, key: Key, down: bool) {
        let Some(code) = keys::to_mac_media(key) else {
            return;
        };
        let data1: isize = ((code as isize) << 16) | (if down { 0x0A00 } else { 0x0B00 });
        let flags: usize = if down { 0x0A00 } else { 0x0B00 };
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: documented NSEvent factory; the CGEvent it returns is
            // owned by the autoreleased NSEvent and posted before the pool drains.
            unsafe {
                let ev: *mut AnyObject = msg_send![
                    class!(NSEvent),
                    otherEventWithType: 14usize,
                    location: NSPoint::new(0.0, 0.0),
                    modifierFlags: flags,
                    timestamp: 0.0f64,
                    windowNumber: 0isize,
                    context: std::ptr::null_mut::<AnyObject>(),
                    subtype: 8i16,
                    data1: data1,
                    data2: -1isize
                ];
                if ev.is_null() {
                    return;
                }
                let cg: CGEventRef = msg_send![ev, CGEvent];
                if !cg.is_null() {
                    CGEventSetIntegerValueField(cg, kCGEventSourceUserData, INJECT_MAGIC);
                    CGEventPost(kCGHIDEventTap, cg);
                }
            }
        });
    }

    pub fn move_rel(&mut self, dx: f64, dy: f64) {
        let cur = super::cursor_pos().unwrap_or_default();
        let target = self.layout().clamp(Point::new(cur.x + dx, cur.y + dy));
        let (etype, button) = if self.buttons & 1 != 0 {
            (kCGEventLeftMouseDragged, 0)
        } else if self.buttons & 2 != 0 {
            (kCGEventRightMouseDragged, 1)
        } else if self.buttons != 0 {
            (kCGEventOtherMouseDragged, 2)
        } else {
            (kCGEventMouseMoved, 0)
        };
        // SAFETY: event created from our source and posted by `post`.
        unsafe {
            let e = CGEventCreateMouseEvent(
                self.src,
                etype,
                CGPoint {
                    x: target.x,
                    y: target.y,
                },
                button,
            );
            if e.is_null() {
                return;
            }
            CGEventSetIntegerValueField(e, kCGMouseEventDeltaX, dx.round() as i64);
            CGEventSetIntegerValueField(e, kCGMouseEventDeltaY, dy.round() as i64);
            CGEventSetFlags(e, self.flags());
            self.post(e);
        }
    }

    pub fn button(&mut self, button: u8, down: bool) {
        let pos = super::cursor_pos().unwrap_or_default();
        let bit = 1u8 << button.min(7);
        if down {
            let now = Instant::now();
            self.click_count = match self.last_click {
                Some((t, p, b, n))
                    if b == button
                        && now.duration_since(t) < DOUBLE_CLICK
                        && (p.x - pos.x).abs() < 5.0
                        && (p.y - pos.y).abs() < 5.0 =>
                {
                    n + 1
                }
                _ => 1,
            };
            self.last_click = Some((now, pos, button, self.click_count));
            self.buttons |= bit;
        } else {
            self.buttons &= !bit;
        }
        let etype = match (button, down) {
            (0, true) => kCGEventLeftMouseDown,
            (0, false) => kCGEventLeftMouseUp,
            (1, true) => kCGEventRightMouseDown,
            (1, false) => kCGEventRightMouseUp,
            (_, true) => kCGEventOtherMouseDown,
            (_, false) => kCGEventOtherMouseUp,
        };
        // SAFETY: event created from our source and posted by `post`.
        unsafe {
            let e = CGEventCreateMouseEvent(
                self.src,
                etype,
                CGPoint { x: pos.x, y: pos.y },
                button as u32,
            );
            if e.is_null() {
                return;
            }
            CGEventSetIntegerValueField(e, kCGMouseEventClickState, self.click_count);
            if button >= 2 {
                CGEventSetIntegerValueField(e, kCGMouseEventButtonNumber, button as i64);
            }
            CGEventSetFlags(e, self.flags());
            self.post(e);
        }
    }

    /// Wheel movement in 1/120 notch units; positive `dy` scrolls up.
    pub fn wheel(&mut self, dx: f64, dy: f64) {
        self.wheel_acc.0 += dx / 120.0;
        self.wheel_acc.1 += dy / 120.0;
        let lx = self.wheel_acc.0.trunc();
        let ly = self.wheel_acc.1.trunc();
        if lx == 0.0 && ly == 0.0 {
            return;
        }
        self.wheel_acc.0 -= lx;
        self.wheel_acc.1 -= ly;
        // SAFETY: event created from our source and posted by `post`.
        unsafe {
            let e = CGEventCreateScrollWheelEvent2(
                self.src,
                kCGScrollEventUnitLine,
                2,
                ly as i32,
                lx as i32,
                0,
            );
            if e.is_null() {
                return;
            }
            CGEventSetFlags(e, self.flags());
            self.post(e);
        }
    }

    pub fn release_all(&mut self) {
        let keys: Vec<Key> = self.keys_down.iter().copied().collect();
        for key in keys {
            self.key(key, false);
        }
        for b in 0..8u8 {
            if self.buttons & (1 << b) != 0 {
                self.button(b, false);
            }
        }
        self.held = ModState::default();
    }

    pub fn warp(&mut self, p: Point) {
        super::warp_cursor(p);
    }
}

impl Drop for Injector {
    fn drop(&mut self) {
        // SAFETY: created in `new`, released once.
        unsafe { CFRelease(self.src.cast_const()) };
    }
}
