//! Command-key shortcuts reach the page first, as they do in Safari.
//!
//! Tauri's `unstable` feature (child webviews, which extension screens need)
//! builds every window's webview as a child, and wry's child webview answers
//! `performKeyEquivalent:` with NO without asking WebKit (tauri#9426): a
//! Command key then goes straight to the menu bar, and the page never hears
//! it. ⌘C in the file tree ran the Edit menu's Copy, which copied the page's
//! text selection, not the files.
//!
//! A local event monitor gives each Command key-down to WKWebView's own
//! `performKeyEquivalent:` first, when keyboard focus is in a web view. The
//! page gets the key; whatever it leaves alone WebKit sends again, and then
//! it reaches the menu bar as before (WebKit does not take a key it is
//! re-sending).
//!
//! Editing keys the focused place leaves to the system skip the page
//! (`edit_keys.rs`): WebKit copies and pastes only through the Edit menu.
//!
//! Only Ovra's own windows (the main window and remote machines' windows,
//! which load Ovra's page) get this: a preview window shows a page an agent
//! wrote, which must not be able to hold back ⌘Q or ⌘W.
#![allow(unsafe_code)]

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, NSObjectProtocol};
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSView, NSWindow};
use tauri::Manager;

/// Whether the window labelled `label` shows Ovra's own page.
fn own_page(label: &str) -> bool {
    label == "main" || ovra_ssh::window::machine(label).is_some()
}

/// The label of `window` if it is one of the app's windows that show Ovra's own page.
fn own_window(app: &tauri::AppHandle, window: &NSWindow) -> Option<String> {
    let wanted = std::ptr::from_ref(window).cast::<std::ffi::c_void>();
    app.webview_windows().into_iter().find_map(|(label, w)| {
        (own_page(&label)
            && w.ns_window()
                .is_ok_and(|p| std::ptr::eq(p.cast_const(), wanted)))
        .then_some(label)
    })
}

/// Whether the page in the window labelled `label` leaves the editing key `event` to the system.
fn left_to_system(app: &tauri::AppHandle, label: &str, event: &NSEvent) -> bool {
    let flags = event.modifierFlags();
    let other = flags.intersects(NSEventModifierFlags::Control | NSEventModifierFlags::Option);
    let shift = flags.contains(NSEventModifierFlags::Shift);
    let chars = event
        .charactersIgnoringModifiers()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let Some(letter) = crate::edit_keys::letter(event.keyCode(), &chars, shift, other) else {
        return false;
    };
    app.try_state::<crate::edit_keys::EditKeys>()
        .is_some_and(|keys| keys.left(label, letter))
}

/// Starts watching for Command keys. Call once, on the main thread.
pub(crate) fn install(app: tauri::AppHandle) {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let Some(web_view) = AnyClass::get(c"WKWebView") else {
        return;
    };
    let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands the monitor a live event.
        let event = unsafe { event.as_ref() };
        if page_took(&app, event, web_view) {
            std::ptr::null_mut()
        } else {
            std::ptr::from_ref(event).cast_mut()
        }
    });
    // SAFETY: the handler returns the event it was given or null, as a
    // local monitor must; AppKit keeps the block while the monitor lives.
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
    };
    // The monitor stays for the life of the app.
    std::mem::forget(monitor);
}

/// Whether the web view holding keyboard focus took the Command key `event`.
fn page_took(app: &tauri::AppHandle, event: &NSEvent, web_view: &AnyClass) -> bool {
    if !event
        .modifierFlags()
        .contains(NSEventModifierFlags::Command)
    {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(window) = event.window(mtm) else {
        return false;
    };
    let Some(label) = own_window(app, &window) else {
        return false;
    };
    if left_to_system(app, &label, event) {
        return false;
    }
    let Some(responder) = window.firstResponder() else {
        return false;
    };
    let mut view: Option<Retained<NSView>> = responder.downcast::<NSView>().ok();
    while let Some(current) = view {
        if current.isKindOfClass(web_view) {
            // SAFETY: `current` is an instance of WKWebView (or a subclass,
            // wry's WryWebView), so WKWebView's implementation of
            // `performKeyEquivalent:` applies to it; it takes an NSEvent and
            // returns a BOOL.
            return unsafe { msg_send![super(&*current, web_view), performKeyEquivalent: event] };
        }
        // SAFETY: on the main thread, a view's superview is a live view or nil.
        view = unsafe { current.superview() };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ovras_own_pages_get_command_keys_first() {
        assert!(own_page("main"));
        assert!(!own_page("preview-1"));
        assert!(!own_page("screen-x"));
    }
}
