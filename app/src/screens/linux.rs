//! Screens on Linux (WebKitGTK; `docs/research/ext-screens-spike.md`).
//! Each screen is a child webview with its own ephemeral context (a data
//! folder of its own, so Tauri registers the protocols on it), WebRTC and
//! media streams off and read back, a proxy that refuses every connection,
//! permission requests denied, and only its extension's path to navigate
//! to. Tauri packs Linux children into the window's `GtkBox`, so the main
//! webview moves into a `GtkOverlay` and each screen lies on it at the
//! place the main window keeps for it.
//!
//! Screens are offered only after the checks at start: WebKitGTK at least
//! the version E3's security tests passed on, and a probe webview built
//! like a screen whose `fetch` to a listener of Ovra's fails without the
//! listener seeing it (WebKitGTK cannot read the proxy back).

use std::io::ErrorKind;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use ovra_core::Core;
use ovra_core::ext::screen::{Served, base, stays_on};
use ovra_core::ext::{OpenedScreen, ScreensHere};
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Url, WebviewBuilder, WebviewUrl};
use webkit2gtk::{PermissionRequestExt, SettingsExt, WebViewExt};

use super::Bounds;

/// A port below 1024 on loopback that nothing listens on and no
/// unprivileged program can take: every connection is refused, so nothing
/// can pose as the proxy and read the screen's requests.
const REFUSING_PROXY: &str = "http://127.0.0.1:1";
/// The oldest WebKitGTK E3's security tests passed on.
const OLDEST: (u32, u32) = (2, 52);
/// The probe's label: no capability names it.
const PROBE: &str = "ext-probe";
/// How long a screen's or the probe's setup may take.
const SETUP: Duration = Duration::from_secs(10);

/// The probe while it runs: the listener's port and where its page's
/// answer goes (`true`: its fetch failed).
#[derive(Default)]
struct Probe(Mutex<Option<(u16, mpsc::Sender<bool>)>>);

#[expect(unsafe_code, reason = "WebKitGTK's version has no safe binding")]
fn version() -> (u32, u32) {
    // SAFETY: both take no arguments and return constants of the loaded
    // library; they are safe to call from any thread at any time.
    unsafe {
        (
            webkit2gtk::ffi::webkit_get_major_version(),
            webkit2gtk::ffi::webkit_get_minor_version(),
        )
    }
}

pub(super) fn check(app: AppHandle, core: Core, dir: PathBuf) {
    if version() < OLDEST {
        core.set_screens(ScreensHere::Off);
        return;
    }
    core.set_screens(ScreensHere::Checking);
    app.manage(Probe::default());
    std::thread::spawn(move || {
        let passed = probe(&app, dir).unwrap_or_else(|e| {
            eprintln!("ovra: extension screens are off: {e}");
            false
        });
        core.set_screens(if passed {
            ScreensHere::On
        } else {
            ScreensHere::Off
        });
    });
}

/// A child webview built as every screen is; `stay` says where it may go.
fn builder(
    label: &str,
    url: Url,
    dir: PathBuf,
    stay: impl Fn(&Url) -> bool + Send + 'static,
) -> Result<WebviewBuilder<tauri::Wry>, String> {
    let proxy = Url::parse(REFUSING_PROXY).map_err(|e| e.to_string())?;
    Ok(WebviewBuilder::new(label, WebviewUrl::CustomProtocol(url))
        .incognito(true)
        // Tauri registers its protocols on a context only the first time
        // its data folder is used: each screen needs its own.
        .data_directory(dir)
        .proxy_url(proxy)
        .disable_drag_drop_handler()
        .devtools(false)
        .on_navigation(stay)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false))
}

/// Adds the child, turns WebRTC, media streams and developer tools off
/// and reads them back, denies every permission request, and lays it at
/// `at` over the main webview.
async fn add(
    app: &AppHandle,
    builder: WebviewBuilder<tauri::Wry>,
    at: Bounds,
    keys: bool,
) -> Result<tauri::Webview, String> {
    let main = app
        .get_webview("main")
        .ok_or_else(|| "the main window is not open".to_owned())?;
    let window = main.window();
    let child = tauri::async_runtime::spawn_blocking(move || {
        window.add_child(
            builder,
            LogicalPosition::new(at.x, at.y),
            LogicalSize::new(at.width, at.height),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let (done, setup) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    let harden = child.with_webview(move |platform| {
        let view = platform.inner();
        let result = harden(&view).and_then(|()| {
            let widget = view.clone().upcast::<gtk::Widget>();
            overlay(&widget)?;
            put(&widget, Some(at));
            if keys {
                forward_save(&view, handle);
            }
            Ok(())
        });
        let _ = done.send(result);
    });
    let ready = match harden {
        Ok(()) => tokio::time::timeout(SETUP, setup)
            .await
            .map_err(|_| "the screen did not start".to_owned())
            .and_then(|r| r.map_err(|_| "the screen did not start".to_owned()))
            .and_then(|r| r),
        Err(e) => Err(e.to_string()),
    };
    match ready {
        Ok(()) => Ok(child),
        Err(e) => {
            let _ = child.close();
            Err(e)
        }
    }
}

fn harden(view: &webkit2gtk::WebView) -> Result<(), String> {
    let settings = WebViewExt::settings(view).ok_or("the webview has no settings")?;
    settings.set_enable_webrtc(false);
    settings.set_enable_media_stream(false);
    settings.set_enable_developer_extras(false);
    settings.set_javascript_can_open_windows_automatically(false);
    if settings.enables_webrtc() || settings.enables_media_stream() {
        return Err("WebRTC stayed on".to_owned());
    }
    view.connect_permission_request(|_, request| {
        request.deny();
        true
    });
    Ok(())
}

/// Moves `child` out of the window's box onto an overlay over the main
/// webview, making that overlay the first time.
fn overlay(child: &gtk::Widget) -> Result<(), String> {
    let parent = child.parent().ok_or("the screen has no place")?;
    if parent.is::<gtk::Overlay>() {
        return Ok(());
    }
    let shelf = parent
        .downcast::<gtk::Box>()
        .map_err(|_| "the window is not laid out as Tauri does")?;
    let children = shelf.children();
    let overlay = match children
        .iter()
        .find_map(|c| c.clone().downcast::<gtk::Overlay>().ok())
    {
        Some(overlay) => overlay,
        None => {
            let main = children
                .iter()
                .find(|c| *c != child && c.is::<webkit2gtk::WebView>())
                .ok_or("the main webview is not in the window")?;
            let overlay = gtk::Overlay::new();
            shelf.remove(main);
            overlay.add(main);
            shelf.pack_start(&overlay, true, true, 0);
            overlay.show();
            overlay
        }
    };
    shelf.remove(child);
    overlay.add_overlay(child);
    child.set_halign(gtk::Align::Start);
    child.set_valign(gtk::Align::Start);
    Ok(())
}

/// Lays `widget` at `at` on the overlay, or hides it.
fn put(widget: &gtk::Widget, at: Option<Bounds>) {
    let Some(at) = at else {
        widget.set_visible(false);
        return;
    };
    let px = |v: f64| v.round().clamp(0.0, f64::from(i32::MAX)) as i32;
    widget.set_margin_start(px(at.x));
    widget.set_margin_top(px(at.y));
    widget.set_size_request(px(at.width).max(1), px(at.height).max(1));
    widget.set_visible(true);
}

/// Ctrl+S inside a screen saves its file as it does in Ovra's own page:
/// the screen has the keyboard, so Ovra would not hear it. The key is
/// read in the layout's first group, so it works on non-Latin layouts.
fn forward_save(view: &webkit2gtk::WebView, app: AppHandle) {
    view.connect_key_press_event(move |_, key| {
        let control = key.state().contains(gtk::gdk::ModifierType::CONTROL_MASK);
        let latin = gtk::gdk::Display::default()
            .and_then(|display| gtk::gdk::Keymap::for_display(&display))
            .and_then(|map| {
                map.translate_keyboard_state(
                    u32::from(key.hardware_keycode()),
                    gtk::gdk::ModifierType::empty(),
                    0,
                )
            })
            .map(|(keyval, ..)| gtk::gdk::keys::Key::from(keyval).to_lower());
        if control && latin == Some(gtk::gdk::keys::constants::s) {
            if let Some(mailboxes) = app.try_state::<crate::mailbox::Mailboxes>() {
                mailboxes.send("main", serde_json::json!({ "menu": "editor.save" }));
            }
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
}

pub(super) async fn open(
    app: &AppHandle,
    label: &str,
    opened: &OpenedScreen,
    dir: PathBuf,
    at: Bounds,
) -> Result<(), String> {
    let at_base = base(&opened.ext);
    // It starts on its folder, which answers an empty 404 under the
    // policy, and goes to its page once it is hardened.
    let start = Url::parse(&at_base).map_err(|e| e.to_string())?;
    let entry = start.join(&opened.entry).map_err(|e| e.to_string())?;
    let ext = opened.ext.clone();
    let builder = builder(label, start, dir, move |url| stays_on(url.as_str(), &ext))?;
    let child = add(app, builder, at, true).await?;
    child.navigate(entry).map_err(|e| {
        let _ = child.close();
        e.to_string()
    })
}

pub(super) fn place(app: &AppHandle, label: &str, at: Option<Bounds>) {
    if let Some(child) = app.get_webview(label) {
        let _ = child.with_webview(move |platform| {
            put(&platform.inner().upcast::<gtk::Widget>(), at);
        });
    }
}

/// The probe's own pages, to the probe only: a page without Ovra's CSP
/// limits that fetches the listener, then where its answer lands.
pub(super) fn serve_probe(app: &AppHandle, label: &str, uri: &str) -> Option<Served> {
    if label != PROBE {
        return None;
    }
    let probe = app.try_state::<Probe>()?;
    let waiting = probe.0.lock().unwrap_or_else(PoisonError::into_inner);
    let (port, answer) = waiting.as_ref()?;
    let path = Url::parse(uri).ok()?.path().to_owned();
    let mut served = Served::refused(404, None);
    match path.as_str() {
        "/.probe/" => {
            served.status = 200;
            served.headers = vec![
                (
                    "Content-Security-Policy",
                    format!(
                        "default-src 'none'; script-src 'unsafe-inline'; \
                         connect-src http://127.0.0.1:{port}"
                    ),
                ),
                ("Content-Type", "text/html; charset=utf-8".to_owned()),
            ];
            served.body = format!(
                "<script>fetch('http://127.0.0.1:{port}/', {{ mode: 'no-cors' }}).then(\
                 () => location.replace('/.probe/reached'), \
                 () => location.replace('/.probe/failed'));</script>"
            )
            .into_bytes();
        }
        "/.probe/failed" => {
            let _ = answer.send(true);
        }
        "/.probe/reached" => {
            let _ = answer.send(false);
        }
        _ => {}
    }
    Some(served)
}

/// Builds a webview as a screen is built and checks that its network goes
/// nowhere: its fetch to a listener of Ovra's on loopback fails and the
/// listener sees no connection.
fn probe(app: &AppHandle, dir: PathBuf) -> Result<bool, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let reached = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let watch = {
        let (reached, stop) = (reached.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok(_) => reached.store(true, Ordering::SeqCst),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => return,
                }
            }
        })
    };
    let (answer, answered) = mpsc::channel();
    if let Some(probe) = app.try_state::<Probe>() {
        *probe.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((port, answer));
    }
    let result = (|| {
        let started = Instant::now();
        while app.get_webview("main").is_none() {
            if started.elapsed() > SETUP {
                return Err("the main window did not open".to_owned());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let page = Url::parse("ovra-ext://localhost/.probe/").map_err(|e| e.to_string())?;
        let builder = builder(PROBE, page, dir.clone(), |url| {
            url.scheme() == "ovra-ext"
                && url.host_str() == Some("localhost")
                && url.path().starts_with("/.probe/")
        })?;
        let at = Bounds {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        };
        let child = tauri::async_runtime::block_on(add(app, builder, at, false))?;
        let failed = answered.recv_timeout(SETUP);
        let _ = child.close();
        Ok(failed == Ok(true))
    })();
    if let Some(probe) = app.try_state::<Probe>() {
        *probe.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
    // A connection still on its way would arrive now.
    std::thread::sleep(Duration::from_millis(200));
    stop.store(true, Ordering::SeqCst);
    let _ = watch.join();
    let _ = std::fs::remove_dir_all(&dir);
    Ok(result? && !reached.load(Ordering::SeqCst))
}
