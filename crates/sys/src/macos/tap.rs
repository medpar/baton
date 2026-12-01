//! CoreGraphics event tap: sees every keyboard and mouse event before
//! applications do, so Baton can swallow and forward them.
#![allow(non_upper_case_globals)]

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;

use baton_core::geometry::Point;
use baton_core::keys::{self, Key, k};
use core_foundation_sys::base::CFRelease;
use core_foundation_sys::mach_port::{
    CFMachPortCreateRunLoopSource, CFMachPortInvalidate, CFMachPortRef,
};
use core_foundation_sys::runloop::{
    CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRef, CFRunLoopRemoveSource, CFRunLoopRun,
    CFRunLoopStop, kCFRunLoopCommonModes,
};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use super::INJECT_MAGIC;
use super::ffi::*;
use crate::SysError;
use crate::hook::{EventTx, HookCore, HookEvent, HookShared};

struct TapCtx {
    core: HookCore,
    tap: CFMachPortRef,
}

/// Running event tap. Dropping it stops the tap thread.
pub struct HookHandle {
    run_loop: Arc<AtomicUsize>,
    alive: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl HookHandle {
    pub fn is_running(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub fn stop(&mut self) {
        let rl = self.run_loop.swap(0, Ordering::AcqRel);
        if rl != 0 {
            // SAFETY: the pointer is the tap thread's run loop, which stays
            // alive until CFRunLoopRun returns; CFRunLoopStop is thread-safe.
            unsafe { CFRunLoopStop(rl as CFRunLoopRef) };
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for HookHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

const EVENT_MASK: u64 = (1 << kCGEventLeftMouseDown)
    | (1 << kCGEventLeftMouseUp)
    | (1 << kCGEventRightMouseDown)
    | (1 << kCGEventRightMouseUp)
    | (1 << kCGEventMouseMoved)
    | (1 << kCGEventLeftMouseDragged)
    | (1 << kCGEventRightMouseDragged)
    | (1 << kCGEventKeyDown)
    | (1 << kCGEventKeyUp)
    | (1 << kCGEventFlagsChanged)
    | (1 << NX_SYSDEFINED)
    | (1 << kCGEventScrollWheel)
    | (1 << kCGEventOtherMouseDown)
    | (1 << kCGEventOtherMouseUp)
    | (1 << kCGEventOtherMouseDragged);

pub fn start_hook(shared: Arc<HookShared>, tx: EventTx) -> Result<HookHandle, SysError> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<usize, String>>();
    let alive = Arc::new(AtomicBool::new(true));
    let alive_t = alive.clone();
    let stop_tx = tx.clone();
    let thread = std::thread::Builder::new()
        .name("baton-tap".into())
        .spawn(move || {
            // SAFETY: all CoreFoundation objects created here are owned by this
            // thread and released before it exits; `ctx` outlives the run loop.
            unsafe {
                let ctx = Box::into_raw(Box::new(TapCtx { core: HookCore::new(shared, tx), tap: null_mut() }));
                let mut tap = CGEventTapCreate(
                    kCGHIDEventTap,
                    kCGHeadInsertEventTap,
                    kCGEventTapOptionDefault,
                    EVENT_MASK,
                    tap_callback,
                    ctx.cast(),
                );
                if tap.is_null() {
                    tap = CGEventTapCreate(
                        kCGSessionEventTap,
                        kCGHeadInsertEventTap,
                        kCGEventTapOptionDefault,
                        EVENT_MASK,
                        tap_callback,
                        ctx.cast(),
                    );
                }
                if tap.is_null() {
                    drop(Box::from_raw(ctx));
                    alive_t.store(false, Ordering::Release);
                    let _ = ready_tx.send(Err(
                        "cannot create the event tap: grant Accessibility and Input Monitoring to Baton".into(),
                    ));
                    return;
                }
                (*ctx).tap = tap;
                let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
                let rl = CFRunLoopGetCurrent();
                CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
                CGEventTapEnable(tap, true);
                let _ = ready_tx.send(Ok(rl as usize));
                CFRunLoopRun();
                CGEventTapEnable(tap, false);
                CFRunLoopRemoveSource(rl, source, kCFRunLoopCommonModes);
                CFMachPortInvalidate(tap);
                CFRelease(source.cast());
                CFRelease(tap.cast());
                drop(Box::from_raw(ctx));
                alive_t.store(false, Ordering::Release);
                let _ = stop_tx.send(HookEvent::Stopped("event tap stopped".into()));
            }
        })
        .map_err(|e| SysError::Other(e.to_string()))?;
    match ready_rx.recv() {
        Ok(Ok(rl)) => Ok(HookHandle {
            run_loop: Arc::new(AtomicUsize::new(rl)),
            alive,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(SysError::Permission(e))
        }
        Err(_) => Err(SysError::Other("event tap thread exited".into())),
    }
}

unsafe extern "C" fn tap_callback(
    _proxy: CGEventTapProxy,
    etype: u32,
    event: CGEventRef,
    user: *mut c_void,
) -> CGEventRef {
    // SAFETY: `user` is the TapCtx owned by the tap thread, and callbacks run
    // on that thread only.
    let ctx = unsafe { &mut *(user as *mut TapCtx) };
    if etype == kCGEventTapDisabledByTimeout || etype == kCGEventTapDisabledByUserInput {
        if !ctx.tap.is_null() {
            unsafe { CGEventTapEnable(ctx.tap, true) };
        }
        return event;
    }
    if event.is_null() {
        return event;
    }
    let swallow = unsafe { handle(ctx, etype, event) };
    if swallow { null_mut() } else { event }
}

unsafe fn handle(ctx: &mut TapCtx, etype: u32, event: CGEventRef) -> bool {
    unsafe {
        let injected = CGEventGetIntegerValueField(event, kCGEventSourceUserData) == INJECT_MAGIC;
        match etype {
            kCGEventKeyDown | kCGEventKeyUp => {
                let code = CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode) as u16;
                let repeat = CGEventGetIntegerValueField(event, kCGKeyboardEventAutorepeat) != 0;
                match keys::from_mac(code) {
                    Some(key) => ctx
                        .core
                        .on_key(key, etype == kCGEventKeyDown, repeat, injected),
                    None => false,
                }
            }
            kCGEventFlagsChanged => {
                let code = CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode) as u16;
                let flags = CGEventGetFlags(event);
                handle_flags(ctx, code, flags, injected)
            }
            NX_SYSDEFINED => {
                if injected {
                    return false;
                }
                match media_key(event) {
                    Some((key, down, repeat)) => ctx.core.on_key(key, down, repeat, false),
                    None => false,
                }
            }
            kCGEventMouseMoved
            | kCGEventLeftMouseDragged
            | kCGEventRightMouseDragged
            | kCGEventOtherMouseDragged => {
                let p = CGEventGetLocation(event);
                let dx = CGEventGetIntegerValueField(event, kCGMouseEventDeltaX) as f64;
                let dy = CGEventGetIntegerValueField(event, kCGMouseEventDeltaY) as f64;
                ctx.core
                    .on_mouse_move(Point::new(p.x, p.y), (dx, dy), injected)
            }
            kCGEventLeftMouseDown | kCGEventLeftMouseUp => {
                ctx.core
                    .on_button(0, etype == kCGEventLeftMouseDown, injected)
            }
            kCGEventRightMouseDown | kCGEventRightMouseUp => {
                ctx.core
                    .on_button(1, etype == kCGEventRightMouseDown, injected)
            }
            kCGEventOtherMouseDown | kCGEventOtherMouseUp => {
                let b =
                    CGEventGetIntegerValueField(event, kCGMouseEventButtonNumber).clamp(2, 7) as u8;
                ctx.core
                    .on_button(b, etype == kCGEventOtherMouseDown, injected)
            }
            kCGEventScrollWheel => {
                let continuous =
                    CGEventGetIntegerValueField(event, kCGScrollWheelEventIsContinuous) != 0;
                let (dx, dy) = if continuous {
                    (
                        CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis2)
                            as f64
                            * 4.0,
                        CGEventGetIntegerValueField(event, kCGScrollWheelEventPointDeltaAxis1)
                            as f64
                            * 4.0,
                    )
                } else {
                    (
                        CGEventGetDoubleValueField(event, kCGScrollWheelEventFixedPtDeltaAxis2)
                            * 120.0,
                        CGEventGetDoubleValueField(event, kCGScrollWheelEventFixedPtDeltaAxis1)
                            * 120.0,
                    )
                };
                ctx.core.on_wheel(dx, dy, injected)
            }
            _ => false,
        }
    }
}

/// Modifier keys arrive as flags-changed events; the device-dependent bits
/// tell left from right and whether the key went down or up.
fn handle_flags(ctx: &mut TapCtx, code: u16, flags: u64, injected: bool) -> bool {
    let (key, device_bit, both_bits, generic): (Key, u64, u64, u64) = match code {
        0x37 => (
            k::LGUI,
            NX_DEVICELCMDKEYMASK,
            NX_DEVICELCMDKEYMASK | NX_DEVICERCMDKEYMASK,
            kCGEventFlagMaskCommand,
        ),
        0x36 => (
            k::RGUI,
            NX_DEVICERCMDKEYMASK,
            NX_DEVICELCMDKEYMASK | NX_DEVICERCMDKEYMASK,
            kCGEventFlagMaskCommand,
        ),
        0x38 => (
            k::LSHIFT,
            NX_DEVICELSHIFTKEYMASK,
            NX_DEVICELSHIFTKEYMASK | NX_DEVICERSHIFTKEYMASK,
            kCGEventFlagMaskShift,
        ),
        0x3C => (
            k::RSHIFT,
            NX_DEVICERSHIFTKEYMASK,
            NX_DEVICELSHIFTKEYMASK | NX_DEVICERSHIFTKEYMASK,
            kCGEventFlagMaskShift,
        ),
        0x3A => (
            k::LALT,
            NX_DEVICELALTKEYMASK,
            NX_DEVICELALTKEYMASK | NX_DEVICERALTKEYMASK,
            kCGEventFlagMaskAlternate,
        ),
        0x3D => (
            k::RALT,
            NX_DEVICERALTKEYMASK,
            NX_DEVICELALTKEYMASK | NX_DEVICERALTKEYMASK,
            kCGEventFlagMaskAlternate,
        ),
        0x3B => (
            k::LCTRL,
            NX_DEVICELCTLKEYMASK,
            NX_DEVICELCTLKEYMASK | NX_DEVICERCTLKEYMASK,
            kCGEventFlagMaskControl,
        ),
        0x3E => (
            k::RCTRL,
            NX_DEVICERCTLKEYMASK,
            NX_DEVICELCTLKEYMASK | NX_DEVICERCTLKEYMASK,
            kCGEventFlagMaskControl,
        ),
        0x39 => {
            // Caps Lock reports one flags-changed event per press.
            if injected {
                return false;
            }
            let a = ctx.core.on_key(k::CAPS_LOCK, true, false, false);
            let b = ctx.core.on_key(k::CAPS_LOCK, false, false, false);
            return a || b;
        }
        _ => return false,
    };
    let down = if flags & both_bits != 0 {
        flags & device_bit != 0
    } else {
        flags & generic != 0
    };
    ctx.core.on_key(key, down, false, injected)
}

/// Decode an NX_SYSDEFINED media key event.
unsafe fn media_key(event: CGEventRef) -> Option<(Key, bool, bool)> {
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: NSEvent copies the CGEvent; the result is autoreleased.
        let ns: *mut AnyObject = unsafe { msg_send![class!(NSEvent), eventWithCGEvent: event] };
        if ns.is_null() {
            return None;
        }
        let subtype: i16 = unsafe { msg_send![ns, subtype] };
        if subtype != 8 {
            return None;
        }
        let data1: isize = unsafe { msg_send![ns, data1] };
        let code = ((data1 as u64 & 0xFFFF_0000) >> 16) as u16;
        let state = ((data1 as u64 & 0xFF00) >> 8) as u8;
        let repeat = data1 & 1 != 0;
        let key = keys::from_mac_media(code)?;
        Some((key, state == 0x0A, repeat))
    })
}
