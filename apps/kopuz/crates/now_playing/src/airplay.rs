//! The system AirPlay picker bound to the daemon's AirPlay output context; its `setOutputContextID:` is private.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use gpui_kit::{App, Window};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, sel};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[link(name = "AVKit", kind = "framework")]
unsafe extern "C" {}

thread_local! {
    static PICKER: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static PICK: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn cancel_pending() {
    PICK.set(PICK.get().wrapping_add(1));
}

/// Open the speaker list for `context` at the pointer, then run `opened`; when it cannot open, say so and run nothing.
pub(crate) fn show(
    context: &str,
    window: &mut Window,
    cx: &mut App,
    opened: impl FnOnce(&mut App) + 'static,
) {
    cancel_pending();
    let pick = PICK.get();
    let Some(picker) = place(context, window) else {
        tracing::warn!("this macOS has no AirPlay picker that takes an output context");
        super::devices::picker_failed(cx);
        return;
    };
    // The picker answers a press only once it is in a window and laid out.
    let settle = cx.background_executor().timer(Duration::from_millis(300));
    window
        .spawn(cx, async move |cx| {
            settle.await;
            if PICK.get() != pick {
                return;
            }
            // SAFETY: an NSView, which takes accessibility presses on the main thread this runs on.
            let pressed: bool = unsafe { msg_send![&*picker, accessibilityPerformPress] };
            cx.update(|_, cx| {
                if PICK.get() != pick {
                    return;
                }
                if pressed {
                    opened(cx);
                } else {
                    tracing::warn!("the AirPlay picker did not open");
                    super::devices::picker_failed(cx);
                }
            })
            .ok();
        })
        .detach();
}

fn place(context: &str, window: &Window) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"AVRoutePickerView")?;
    class.instance_method(sel!(setOutputContextID:))?;
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    // SAFETY: the handle's NSView lives as long as the window, which outlives this call.
    let view: &AnyObject = unsafe { appkit.ns_view.cast::<AnyObject>().as_ref() };

    let mouse = window.mouse_position();
    // SAFETY: NSView's own getter.
    let flipped: bool = unsafe { msg_send![view, isFlipped] };
    let y = match flipped {
        true => f64::from(mouse.y),
        false => f64::from(window.viewport_size().height - mouse.y),
    };
    // One point, so the list anchors at the pointer while the view itself takes no clicks worth noting.
    let frame = NSRect::new(NSPoint::new(f64::from(mouse.x), y), NSSize::new(1.0, 1.0));

    // SAFETY: AVRoutePickerView is an NSView subclass; `initWithFrame:` is its initializer.
    let picker: Retained<AnyObject> = unsafe {
        let allocated: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![allocated, initWithFrame: frame]
    };
    let context = NSString::from_str(context);
    // SAFETY: checked above; the setter takes the context's id string.
    unsafe {
        let _: () = msg_send![&*picker, setOutputContextID: &*context];
        let _: () = msg_send![&*picker, setAlphaValue: 0.0f64];
        let _: () = msg_send![view, addSubview: &*picker];
    }
    PICKER.with_borrow_mut(|last| {
        if let Some(last) = last.replace(picker.clone()) {
            // SAFETY: an NSView detaching from its superview on the main thread.
            let _: () = unsafe { msg_send![&*last, removeFromSuperview] };
        }
    });
    Some(picker)
}
