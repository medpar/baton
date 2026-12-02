//! A small native overlay naming the computer you just switched to (also
//! used for lock/pause feedback and errors from shortcuts). macOS only; on
//! Windows the tray icon shows the switch.

#[cfg(target_os = "macos")]
use std::time::Duration;

use tauri::AppHandle;

#[cfg(target_os = "macos")]
const VISIBLE: Duration = Duration::from_millis(1100);

pub fn show(app: &AppHandle, text: String) {
    if crate::diag::off("hud") {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            let generation = mac::show(&text);
            std::thread::spawn(move || {
                std::thread::sleep(VISIBLE);
                let _ = h.run_on_main_thread(move || mac::hide(generation));
            });
        });
    }
    // Windows: no pop-up. The native one crashed the app (an access
    // violation inside user32 during its window callback, reproduced in CI
    // on every switch), so Windows shows the switch through the tray icon.
    #[cfg(windows)]
    {
        let _ = (app, text);
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (app, text);
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::{Cell, RefCell};

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSBackingStoreType, NSColor, NSEvent, NSFont, NSFontWeightSemibold, NSPanel, NSScreen,
        NSStatusWindowLevel, NSTextAlignment, NSTextField, NSVisualEffectBlendingMode,
        NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
        NSWindowCollectionBehavior, NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    const HEIGHT: f64 = 54.0;

    struct Hud {
        panel: Retained<NSPanel>,
        effect: Retained<NSVisualEffectView>,
        label: Retained<NSTextField>,
    }

    thread_local! {
        static HUD: RefCell<Option<Hud>> = const { RefCell::new(None) };
        static GENERATION: Cell<u64> = const { Cell::new(0) };
    }

    fn create(mtm: MainThreadMarker) -> Hud {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(240.0, HEIGHT));
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setIgnoresMouseEvents(true);
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        // SAFETY: the panel is kept alive by our Retained handle.
        unsafe { panel.setReleasedWhenClosed(false) };

        let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), rect);
        effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
        effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect.setState(NSVisualEffectState::Active);
        effect.setWantsLayer(true);
        if let Some(layer) = effect.layer() {
            layer.setCornerRadius(16.0);
            layer.setMasksToBounds(true);
        }
        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        // SAFETY: reading an AppKit constant.
        let weight = unsafe { NSFontWeightSemibold };
        label.setFont(Some(&NSFont::systemFontOfSize_weight(17.0, weight)));
        label.setTextColor(Some(&NSColor::labelColor()));
        label.setAlignment(NSTextAlignment::Center);
        effect.addSubview(&label);
        panel.setContentView(Some(&effect));
        Hud {
            panel,
            effect,
            label,
        }
    }

    pub fn show(text: &str) -> u64 {
        let Some(mtm) = MainThreadMarker::new() else {
            return 0;
        };
        HUD.with(|cell| {
            let mut slot = cell.borrow_mut();
            let hud = slot.get_or_insert_with(|| create(mtm));
            hud.label.setStringValue(&NSString::from_str(text));
            let fit = hud.label.fittingSize();
            let w = (fit.width + 56.0).clamp(180.0, 640.0);
            let mouse = NSEvent::mouseLocation();
            let screen = NSScreen::screens(mtm)
                .iter()
                .find(|s| {
                    let f = s.frame();
                    mouse.x >= f.origin.x
                        && mouse.x < f.origin.x + f.size.width
                        && mouse.y >= f.origin.y
                        && mouse.y < f.origin.y + f.size.height
                })
                .or_else(|| NSScreen::mainScreen(mtm));
            let Some(screen) = screen else { return };
            let f = screen.visibleFrame();
            let frame = NSRect::new(
                NSPoint::new(
                    f.origin.x + (f.size.width - w) / 2.0,
                    f.origin.y + f.size.height * 0.16,
                ),
                NSSize::new(w, HEIGHT),
            );
            hud.panel.setFrame_display(frame, true);
            hud.effect
                .setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, HEIGHT)));
            hud.label.setFrame(NSRect::new(
                NSPoint::new(12.0, (HEIGHT - fit.height) / 2.0),
                NSSize::new(w - 24.0, fit.height),
            ));
            hud.panel.setAlphaValue(1.0);
            hud.panel.orderFrontRegardless();
        });
        GENERATION.with(|g| {
            let n = g.get() + 1;
            g.set(n);
            n
        })
    }

    pub fn hide(generation: u64) {
        if MainThreadMarker::new().is_none() || GENERATION.with(|g| g.get()) != generation {
            return;
        }
        HUD.with(|cell| {
            if let Some(h) = cell.borrow().as_ref() {
                h.panel.orderOut(None);
            }
        });
    }
}
