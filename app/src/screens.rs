//! Extension screens (level 4, `docs/specs/extensions.md`, ADR 0031): each
//! a child webview `ext-screen-<n>` of the main window, laid over the place
//! the main window keeps for it. The core ties screen `n` to its one file
//! (`ovra_core::ext::OpenedScreen`); this module makes and closes the
//! webviews, serves their path (`ovra-ext://localhost/<id>/`) and carries
//! the bridge, which `capabilities/ext-screen.json` grants to screens only:
//! `ext_ready`, `ext_changed` and `ext_open`. No bridge command takes a
//! path; each finds its screen by the calling webview's label.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use ovra_core::ext::OpenedScreen;
use ovra_core::ext::screen::{Changes, MAX_MESSAGE, Offer, Served};
use ovra_core::protocol::projects::ProjectId;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::caller::{main_only, screen_only};
use crate::core_calls::{Answer, Call, Here, Opened};
use crate::core_link::CoreLink;

#[cfg(target_os = "linux")]
#[path = "screens/linux.rs"]
mod engine;

#[cfg(not(target_os = "linux"))]
#[path = "screens/other.rs"]
mod engine;

/// Tells the core whether screens are offered here.
type SetHere = Box<dyn Fn(Here) + Send + 'static>;

/// Where the main window keeps a screen's place, in its CSS pixels times
/// its zoom.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub(crate) struct Bounds {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

impl Bounds {
    fn sane(&self) -> bool {
        let fits = |v: f64| v.is_finite() && (0.0..100_000.0).contains(&v);
        fits(self.x) && fits(self.y) && fits(self.width) && fits(self.height)
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// Whether one of `places` (CSS pixels times `zoom`) lies under the main
/// page's point `(x, y)` in CSS pixels.
fn hit(mut places: impl Iterator<Item = Bounds>, zoom: f64, x: f64, y: f64) -> bool {
    places.any(|at| at.contains(x * zoom, y * zoom))
}

/// The screens open in the main window.
pub(crate) struct Screens {
    link: CoreLink,
    /// `<data>/webview/ext-screens`: a folder per screen, emptied at start.
    dir: PathBuf,
    open: Mutex<HashMap<u64, Open>>,
    /// The main window's zoom (`ovra_zoom`), as the bits of an `f64`.
    zoom: AtomicU64,
    /// Bumped by `close_all`: a screen being opened from before is not kept.
    page: AtomicU64,
}

#[derive(Default)]
struct Open {
    /// Where it is now; `None` while hidden.
    at: Option<Bounds>,
    changes: Changes,
}

fn label(n: u64) -> String {
    format!("ext-screen-{n}")
}

impl Screens {
    /// Empties what screens of an earlier run left and starts the engine's
    /// checks; screens are offered once they pass.
    pub(crate) fn start(app: &AppHandle, link: CoreLink, data_dir: &std::path::Path) -> Self {
        let dir = data_dir.join("webview").join("ext-screens");
        if let Err(e) = std::fs::remove_dir_all(&dir)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("ovra: could not empty {}: {e}", dir.display());
        }
        let setting = link.clone();
        let set = move |here: Here| setting.tell(Call::SetScreens { here });
        engine::check(app.clone(), Box::new(set), dir.join("probe"));
        Self {
            link,
            dir,
            open: Mutex::default(),
            zoom: AtomicU64::new(1.0_f64.to_bits()),
            page: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a screen lies under the main page's point `(x, y)` in CSS
    /// pixels: a drop there is the screen's, never the project's.
    pub(crate) fn covers(&self, x: f64, y: f64) -> bool {
        let zoom = f64::from_bits(self.zoom.load(Ordering::Relaxed));
        hit(self.lock().values().filter_map(|o| o.at), zoom, x, y)
    }

    /// The main window is drawn at `scale` now.
    pub(crate) fn zoomed(&self, scale: f64) {
        self.zoom.store(scale.to_bits(), Ordering::Relaxed);
    }

    /// Closes screen `n` and forgets its file.
    fn close(&self, app: &AppHandle, n: u64) {
        self.lock().remove(&n);
        self.link.tell(Call::CloseScreen { n });
        if let Some(webview) = app.get_webview(&label(n)) {
            let _ = webview.close();
        }
        let _ = std::fs::remove_dir_all(self.dir.join(n.to_string()));
    }

    /// Closes every screen: the main page started again.
    pub(crate) fn close_all(&self, app: &AppHandle) {
        self.page.fetch_add(1, Ordering::SeqCst);
        let open: Vec<u64> = self.lock().keys().copied().collect();
        for n in open {
            self.close(app, n);
        }
    }

    /// Closes the screens that may no longer be open (their extension went
    /// off) and tells the main window.
    pub(crate) async fn close_gone(&self, app: &AppHandle) {
        let gone: Vec<u64> = match self.link.ask(Call::ScreensGone {}).await {
            Ok(gone) => gone,
            Err(why) => {
                eprintln!("ovra: could not check the open screens: {why}");
                return;
            }
        };
        for n in gone {
            self.close(app, n);
            tell(app, n, "closed", Value::Bool(true));
        }
    }
}

/// Tells the main window what screen `n` did.
fn tell(app: &AppHandle, n: u64, what: &str, value: Value) {
    let message = json!({ "screen": { "n": n, what: value } });
    #[cfg(feature = "security-test")]
    crate::security_test::heard(app, &message);
    if let Some(mailboxes) = app.try_state::<crate::mailbox::Mailboxes>() {
        mailboxes.send("main", message);
    }
}

/// Opens extension `ext`'s screen for the file at `path` of `project` at
/// `at`, holding `text` when the editor has unsaved text for it, and
/// answers its number. For the main window only.
#[tauri::command]
#[expect(clippy::too_many_arguments, reason = "a Tauri command's arguments")]
pub(crate) async fn ovra_screen_open(
    webview: tauri::Webview,
    screens: tauri::State<'_, Screens>,
    project: ProjectId,
    path: String,
    ext: String,
    text: Option<String>,
    theme: BTreeMap<String, String>,
    at: Bounds,
) -> Result<u64, String> {
    main_only(&webview)?;
    let file = ScreenFile {
        project,
        path,
        ext,
        text,
        theme,
    };
    screens.open(webview.app_handle(), file, at).await
}

/// What a screen opens with.
pub(crate) struct ScreenFile {
    pub(crate) project: ProjectId,
    pub(crate) path: String,
    pub(crate) ext: String,
    pub(crate) text: Option<String>,
    pub(crate) theme: BTreeMap<String, String>,
}

impl Screens {
    pub(crate) async fn open(
        &self,
        app: &AppHandle,
        file: ScreenFile,
        at: Bounds,
    ) -> Result<u64, String> {
        if !at.sane() {
            return Err("not a place on the window".to_owned());
        }
        let page = self.page.load(Ordering::SeqCst);
        let opened: Opened = self
            .link
            .ask(Call::OpenScreen {
                project: file.project,
                path: file.path,
                ext: file.ext,
                text: file.text,
                theme: file.theme,
            })
            .await?;
        let opened = OpenedScreen {
            n: opened.n,
            ext: opened.ext,
            entry: opened.entry,
        };
        let n = opened.n;
        self.lock().insert(
            n,
            Open {
                at: Some(at),
                ..Open::default()
            },
        );
        let dir = self.dir.join(n.to_string());
        if let Err(e) = engine::open(app, &label(n), &opened, dir, at).await {
            self.close(app, n);
            return Err(e);
        }
        // Closed while its webview was made (`close_all`, `close_gone` or
        // the page's own close): the webview made since goes too.
        let kept = self.page.load(Ordering::SeqCst) == page
            && self.lock().contains_key(&n)
            && self.link.ask(Call::ScreenOpen { n }).await == Ok(true);
        if !kept {
            self.close(app, n);
            return Err("the screen was closed while it opened".to_owned());
        }
        Ok(n)
    }
}

/// Moves screen `n` to `at`, or hides it (`None`) while something of the
/// main window is drawn over its place. For the main window only.
#[tauri::command]
pub(crate) fn ovra_screen_place(
    webview: tauri::Webview,
    screens: tauri::State<'_, Screens>,
    n: u64,
    at: Option<Bounds>,
) -> Result<(), String> {
    main_only(&webview)?;
    if at.is_some_and(|at| !at.sane()) {
        return Err("not a place on the window".to_owned());
    }
    match screens.lock().get_mut(&n) {
        Some(open) => open.at = at,
        None => return Err("no such screen".to_owned()),
    }
    engine::place(webview.app_handle(), &label(n), at);
    Ok(())
}

/// Closes screen `n`: its file closed, the person left it, or switched
/// to Text. For the main window only.
#[tauri::command]
pub(crate) fn ovra_screen_close(
    webview: tauri::Webview,
    screens: tauri::State<'_, Screens>,
    n: u64,
) -> Result<(), String> {
    main_only(&webview)?;
    screens.close(webview.app_handle(), n);
    Ok(())
}

/// The bridge: the calling screen's file, Ovra's theme and the
/// extension's settings, once per screen.
#[tauri::command]
pub(crate) async fn ext_ready(
    webview: tauri::Webview,
    screens: tauri::State<'_, Screens>,
) -> Result<Value, String> {
    let n = screen_only(&webview)?;
    screens.link.ask(Call::ScreenReady { n }).await
}

/// The bridge: the screen's new text of its file, for a viewer that
/// writes. The main window marks the file unsaved; the person saves it.
/// Past [`ovra_core::ext::screen::CHANGES_PER_SECOND`] a second only the
/// latest text is kept.
#[tauri::command]
pub(crate) async fn ext_changed(
    webview: tauri::Webview,
    screens: tauri::State<'_, Screens>,
    text: String,
) -> Result<(), String> {
    let n = screen_only(&webview)?;
    if text.len() > MAX_MESSAGE {
        return Err("the text is over 16 MiB".to_owned());
    }
    screens.link.ask::<Value>(Call::ScreenWrites { n }).await?;
    let offer = match screens.lock().get_mut(&n) {
        Some(open) => open.changes.offer(Instant::now(), text),
        None => return Err("no such screen".to_owned()),
    };
    let app = webview.app_handle().clone();
    match offer {
        Offer::Now(text) => tell(&app, n, "changed", Value::String(text)),
        Offer::Hold { at } => {
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep_until(at.into()).await;
                let Some(screens) = app.try_state::<Screens>() else {
                    return;
                };
                let text = screens
                    .lock()
                    .get_mut(&n)
                    .and_then(|open| open.changes.flush(Instant::now()));
                if let Some(text) = text {
                    tell(&app, n, "changed", Value::String(text));
                }
            });
        }
        Offer::Held => {}
    }
    Ok(())
}

/// The bridge: a web link the screen wants opened. The main window shows
/// its host and opens it only when the person presses it.
#[tauri::command]
pub(crate) async fn ext_open(
    webview: tauri::Webview,
    screens: tauri::State<'_, Screens>,
    link: String,
) -> Result<(), String> {
    let n = screen_only(&webview)?;
    if screens.link.ask(Call::ScreenOpen { n }).await != Ok(true) {
        return Err("no such screen".to_owned());
    }
    let link = ovra_core::ext::screen::link(&link)?;
    tell(
        webview.app_handle(),
        n,
        "link",
        json!({ "url": link.url, "host": link.host }),
    );
    Ok(())
}

/// The `ovra-ext` protocol: a screen's own path, served to that screen
/// only, with the policy headers on every answer.
pub(crate) fn serve(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let label = ctx.webview_label().to_owned();
    let get = request.method() == tauri::http::Method::GET;
    let uri = request.uri().to_string();
    tauri::async_runtime::spawn(async move {
        let answer = match engine::serve_probe(&app, &label, &uri) {
            Some(probe) => Answer::from(probe),
            None => {
                let call = Call::ServeScreen {
                    n: crate::caller::screen(&label),
                    get,
                    uri,
                };
                let asked = match app.try_state::<Screens>() {
                    Some(screens) => screens.link.ask(call).await.ok(),
                    None => None,
                };
                asked.unwrap_or_else(|| Answer::from(Served::refused(403, None)))
            }
        };
        responder.respond(response(answer));
    });
}

fn response(served: Answer) -> tauri::http::Response<Vec<u8>> {
    let mut builder = tauri::http::Response::builder().status(served.status);
    for (name, value) in &served.headers {
        builder = builder.header(name, value);
    }
    builder.body(served.body).unwrap_or_else(|_| {
        let mut refused = tauri::http::Response::new(Vec::new());
        *refused.status_mut() = tauri::http::StatusCode::INTERNAL_SERVER_ERROR;
        refused
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_a_finite_rectangle_on_the_window() {
        let at = |x, y, width, height| Bounds {
            x,
            y,
            width,
            height,
        };
        assert!(at(0.0, 40.0, 800.0, 600.0).sane());
        for bad in [
            at(f64::NAN, 0.0, 1.0, 1.0),
            at(0.0, f64::INFINITY, 1.0, 1.0),
            at(-1.0, 0.0, 1.0, 1.0),
            at(0.0, 0.0, 1e9, 1.0),
        ] {
            assert!(!bad.sane(), "{bad:?}");
        }
        let place = at(10.0, 20.0, 100.0, 50.0);
        assert!(place.contains(10.0, 20.0));
        assert!(place.contains(109.0, 69.0));
        assert!(!place.contains(110.0, 30.0));
        assert!(!place.contains(50.0, 19.0));
    }

    #[test]
    fn a_drop_hits_a_place_in_the_same_pixels_at_any_zoom() {
        // A place at CSS (100, 50) to (300, 150), sent at zoom 1.5.
        let place = Bounds {
            x: 150.0,
            y: 75.0,
            width: 300.0,
            height: 150.0,
        };
        let hits = |zoom, x, y| hit(std::iter::once(place), zoom, x, y);
        assert!(hits(1.5, 100.0, 50.0));
        assert!(hits(1.5, 299.0, 149.0));
        // In CSS pixels this point is past the place, though under its
        // zoomed numbers.
        assert!(!hits(1.5, 310.0, 100.0));
        assert!(!hits(1.5, 99.0, 100.0));
        assert!(hits(1.0, 310.0, 100.0));
        assert!(!hits(1.0, 120.0, 60.0));
        assert!(!hit(std::iter::empty(), 1.0, 200.0, 100.0));
    }

    #[test]
    fn every_answer_keeps_the_policy_headers() {
        let built = response(Answer::from(Served::refused(404, Some("acme.csv-table"))));
        assert_eq!(built.status(), 404);
        let csp = built
            .headers()
            .get("Content-Security-Policy")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        assert!(csp.contains("connect-src 'none'"), "{csp}");
        assert!(built.headers().contains_key("Permissions-Policy"));
    }
}
