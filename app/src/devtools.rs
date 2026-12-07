//! The window's Web Inspector (Settings > Extras, item 13 of the
//! 2026-12-07 list). A development build always has it. A release build on
//! macOS has it only while the person's switch is on: every webview starts
//! with WebKit's inspection off, and the main window's page turns it on
//! (`ovra_devtools`) when the switch is on. Elsewhere a release build has
//! none: Tauri's `devtools` feature is on for macOS only.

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

    /// Sets `WKWebView.inspectable` (macOS 13.3 and later; an older system
    /// keeps what the webview was built with).
    pub(super) fn inspectable<R: tauri::Runtime>(webview: &tauri::Webview<R>, on: bool) {
        let _ = webview.with_webview(move |webview| {
            let wk = webview.inner().cast::<AnyObject>();
            if wk.is_null() {
                return;
            }
            // SAFETY: `wk` is the live WKWebView of this webview, used on
            // the main thread inside `with_webview`; the selector is checked
            // with `respondsToSelector:` before it is sent.
            unsafe {
                let can: bool = msg_send![wk, respondsToSelector: sel!(setInspectable:)];
                if can {
                    let _: () = msg_send![wk, setInspectable: on];
                }
            }
        });
    }
}
