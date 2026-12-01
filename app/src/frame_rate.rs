//! WebKit renders a page at about 60 frames a second even on a 120 Hz
//! (ProMotion) display while its "prefer page rendering updates near 60 FPS"
//! feature is on. Safari turns it off; an embedded WKWebView keeps it on, so
//! scrolling and animations look stepped. The feature is only reachable
//! through WebKit's feature list, a private API, so every step checks that it
//! is there and does nothing if it is not: if Apple removes it, the page
//! simply stays at 60 fps.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char};

use objc2::{
    msg_send,
    runtime::{AnyClass, AnyObject},
    sel,
};

const FEATURE: &[u8] = b"PreferPageRenderingUpdatesNear60FPSEnabled";

/// Turns the 60 fps cap off in every webview the app creates.
pub(crate) fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("ovra-frame-rate")
        .on_webview_ready(|webview| unlock(&webview))
        .build()
}

fn unlock<R: tauri::Runtime>(webview: &tauri::Webview<R>) {
    let _ = webview.with_webview(|webview| {
        let wk = webview.inner().cast::<AnyObject>();
        if wk.is_null() {
            return;
        }
        // SAFETY: `wk` is the live WKWebView of this webview, used on the
        // main thread inside `with_webview`. Every private selector is
        // checked with `respondsToSelector:` before it is sent, and every
        // returned object pointer is checked for null.
        unsafe {
            let Some(class) = AnyClass::get(c"WKPreferences") else {
                return;
            };
            let has_features: bool = msg_send![class, respondsToSelector: sel!(_features)];
            if !has_features {
                return;
            }
            let config: *mut AnyObject = msg_send![wk, configuration];
            if config.is_null() {
                return;
            }
            let prefs: *mut AnyObject = msg_send![config, preferences];
            if prefs.is_null() {
                return;
            }
            let can_set: bool = msg_send![prefs, respondsToSelector: sel!(_setEnabled:forFeature:)];
            if !can_set {
                return;
            }
            let features: *mut AnyObject = msg_send![class, _features];
            if features.is_null() {
                return;
            }
            let count: usize = msg_send![features, count];
            for i in 0..count {
                let feature: *mut AnyObject = msg_send![features, objectAtIndex: i];
                if feature.is_null() {
                    continue;
                }
                let key: *mut AnyObject = msg_send![feature, key];
                if key.is_null() {
                    continue;
                }
                let name: *const c_char = msg_send![key, UTF8String];
                if !name.is_null() && CStr::from_ptr(name).to_bytes() == FEATURE {
                    let _: () = msg_send![prefs, _setEnabled: false, forFeature: feature];
                }
            }
        }
    });
}
