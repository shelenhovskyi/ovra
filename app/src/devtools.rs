//! The window's Web Inspector (Settings > Extras, item 13 of the
//! 2026-12-07 list). A development build always has it. A release build on
//! macOS has it only in the main window, while the person's switch is on.
//! With Tauri's `devtools` feature wry builds every webview inspectable and
//! with WebKit's developer extras (the "Inspect Element" menu item), so a
//! release build turns both off in every webview as it is ready, and the
//! window builders Ovra calls (`preview.rs`, `remote.rs`) ask for none.
//! Only the main window may call `ovra_devtools` (`capabilities/main.json`).
//! Elsewhere a release build has none: the feature is on for macOS only.

/// Turns WebKit's inspection off in every webview a release build creates;
/// a development build keeps it.
#[cfg(target_os = "macos")]
pub(crate) fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("ovra-devtools")
        .on_webview_ready(|webview| {
            if !cfg!(debug_assertions) {
                mac::inspectable(&webview, false);
            }
        })
        .build()
}

/// Turns the calling window's inspector on or off as the person's switch
/// says; with `open`, shows it too. False where this build has none.
#[tauri::command]
pub(crate) fn ovra_devtools(webview: tauri::WebviewWindow, on: bool, open: bool) -> bool {
    // The capability names only the main window; this holds if it ever
    // names more.
    if webview.label() != "main" {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        if !cfg!(debug_assertions) {
            mac::inspectable(webview.as_ref(), on);
        }
        if on && open {
            webview.open_devtools();
        } else if !on {
            webview.close_devtools();
        }
        true
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(debug_assertions)]
        if on && open {
            webview.open_devtools();
        }
        let _ = (webview, on, open);
        cfg!(debug_assertions)
    }
}

#[cfg(target_os = "macos")]
mod mac {
    #![allow(unsafe_code)]

    use objc2::{msg_send, runtime::AnyObject, sel};
    use objc2_foundation::{NSNumber, NSString};

    /// Sets WebKit's developer extras (the in-window "Inspect Element") and
    /// `WKWebView.inspectable` (macOS 13.3 and later: Safari's Develop menu).
    pub(super) fn inspectable<R: tauri::Runtime>(webview: &tauri::Webview<R>, on: bool) {
        let _ = webview.with_webview(move |webview| {
            let wk = webview.inner().cast::<AnyObject>();
            if wk.is_null() {
                return;
            }
            // SAFETY: `wk` is the live WKWebView of this webview, used on
            // the main thread inside `with_webview`. Each selector is checked
            // with `respondsToSelector:` before it is sent, and each returned
            // object pointer is checked for null. The key is the one wry
            // itself sets, through key-value coding on WKPreferences.
            unsafe {
                let config: *mut AnyObject = msg_send![wk, configuration];
                if !config.is_null() {
                    let prefs: *mut AnyObject = msg_send![config, preferences];
                    if !prefs.is_null() {
                        let value = NSNumber::numberWithBool(on);
                        let key = NSString::from_str("developerExtrasEnabled");
                        let _: () = msg_send![prefs, setValue: &*value, forKey: &*key];
                    }
                }
                let can: bool = msg_send![wk, respondsToSelector: sel!(setInspectable:)];
                if can {
                    let _: () = msg_send![wk, setInspectable: on];
                }
            }
        });
    }
}
