//! Tauri shell. It forwards frames between the window and the core and does
//! nothing else; all logic lives in `ovra-core`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod background;
mod caller;
mod capture;
mod cli;
#[cfg(target_os = "macos")]
mod command_keys;
#[cfg(unix)]
mod control;
mod core_calls;
mod core_link;
mod core_main;
mod devtools;
#[cfg(target_os = "macos")]
mod drop_promise;
mod edit_keys;
mod export_files;
mod files_out;
#[cfg(target_os = "macos")]
mod frame_rate;
mod glyph;
mod launch;
mod links;
mod mailbox;
mod menu;
mod notices;
mod outside;
mod preview;
mod remote;
mod screens;
#[cfg(feature = "security-test")]
mod security_test;
mod tray_panel;
mod updates;
mod window_state;

use std::sync::Arc;

use ovra_core::protocol::projects::ProjectId;
use ovra_core::services::CrashReports as _;
use ovra_store::CrashFiles;
use serde_json::json;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use crate::caller::{Caller, main_only, main_or_remote, remote_only};

/// Carries one client frame to the core of the calling window and returns
/// the reply frame: the laptop's for `main`, the machine's for `ssh-<id>`.
#[tauri::command]
async fn ovra_call(
    webview: tauri::Webview,
    link: tauri::State<'_, core_link::CoreLink>,
    remotes: tauri::State<'_, remote::Remotes>,
    frame: String,
) -> Result<String, ()> {
    match caller::caller(webview.label()) {
        Some(Caller::Main) => Ok(link.call(&frame).await),
        Some(Caller::Remote(id)) => Ok(remotes.call(&id, frame).await),
        None => Err(()),
    }
}

/// The calling window's channel for everything the app tells it: frames,
/// menu commands, drops and link status (`mailbox`).
#[tauri::command]
fn ovra_subscribe(
    webview: tauri::Webview,
    mailboxes: tauri::State<'_, mailbox::Mailboxes>,
    remotes: tauri::State<'_, remote::Remotes>,
    channel: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), ()> {
    let label = webview.label();
    if caller::caller(label).is_none() {
        return Err(());
    }
    mailboxes.set(label, channel);
    remotes.replay(&mailboxes, label);
    if label == "main"
        && let Some(waiting) = webview.try_state::<launch::Waiting>()
    {
        waiting.listening(&mailboxes);
    }
    // The main page started again: the screens it laid out are gone.
    if label == "main"
        && let Some(screens) = webview.try_state::<screens::Screens>()
    {
        screens.close_all(webview.app_handle());
    }
    Ok(())
}

/// Opens the window of remote machine `id`, or focuses it, and connects.
/// For the main window only.
#[tauri::command]
fn ovra_remote_show(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    remotes: tauri::State<'_, remote::Remotes>,
    id: String,
) -> Result<(), String> {
    main_only(&webview)?;
    let id = ovra_core::ssh::HostId::parse(&id).map_err(|e| e.message)?;
    remotes.show(&app, &id)
}

/// Connects the calling remote window to its machine again.
#[tauri::command]
fn ovra_remote_reconnect(
    webview: tauri::Webview,
    remotes: tauri::State<'_, remote::Remotes>,
) -> Result<(), String> {
    let id = remote_only(&webview)?;
    remotes.connect(webview.app_handle(), &id);
    Ok(())
}

/// Ends the calling remote window's link; the window stays.
#[tauri::command]
fn ovra_remote_disconnect(
    webview: tauri::Webview,
    remotes: tauri::State<'_, remote::Remotes>,
) -> Result<(), String> {
    let id = remote_only(&webview)?;
    remotes.close(webview.app_handle(), &id);
    Ok(())
}

/// Ends the core on the calling remote window's machine; the window stays.
#[tauri::command]
async fn ovra_remote_stop(
    webview: tauri::Webview,
    remotes: tauri::State<'_, remote::Remotes>,
) -> Result<(), String> {
    let id = remote_only(&webview)?;
    remotes.stop(&id).await
}

/// Restarts Ovra on machine `id` with the installed build and opens its
/// window. For the main window only: the person confirmed it there.
#[tauri::command]
fn ovra_remote_restart(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    remotes: tauri::State<'_, remote::Remotes>,
    id: String,
) -> Result<(), String> {
    main_only(&webview)?;
    let id = ovra_core::ssh::HostId::parse(&id).map_err(|e| e.message)?;
    remotes.restart(&app, &id)
}

/// Installs this laptop's build of Ovra on machine `id`. For the main
/// window only: the person clicked Install there.
#[tauri::command]
async fn ovra_remote_install(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    remotes: tauri::State<'_, remote::Remotes>,
    id: String,
) -> Result<(), String> {
    main_only(&webview)?;
    let id = ovra_core::ssh::HostId::parse(&id).map_err(|e| e.message)?;
    remotes.install(&app, &id).await
}

/// Opens a dev server's page on this computer's loopback in a window of its
/// own (`preview`), or focuses it. For the main window only.
#[tauri::command]
fn ovra_preview_open(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    url: String,
) -> Result<(), String> {
    main_only(&webview)?;
    preview::open(&app, &url)
}

/// Opens a web link from a remote window in the laptop's browser, unless
/// it points at this computer or its network.
#[tauri::command]
fn ovra_open_url(webview: tauri::Webview, url: String) -> Result<(), String> {
    remote_only(&webview)?;
    remote::open_url(&url)
}

/// What waits for the person, from the main window: the menu-bar icon
/// (when the person turned it on) and the Dock badge show it (`outside`).
#[tauri::command]
fn ovra_attention(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    outside: tauri::State<'_, outside::Outside>,
    attention: outside::Attention,
) -> Result<(), String> {
    main_only(&webview)?;
    let shown = outside.show(&app, &attention);
    // Hidden (started at login, or closed) with no icon to come back by,
    // and no Dock off macOS, also when the icon failed: the window shows.
    if let Some(window) = app.get_webview_window("main")
        && background::must_show(
            cfg!(target_os = "macos"),
            outside.has_icon(),
            window.is_visible().unwrap_or(true),
        )
    {
        outside::bring_up(&app);
    }
    shown.map_err(|err| format!("Ovra could not update its menu-bar icon: {err}"))
}

/// The person's quit from the icon's menu or panel: asks first while agents
/// work, as Cmd+Q does.
pub(crate) fn quit<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    let asks = app
        .try_state::<QuitGuard>()
        .is_some_and(|guard| guard.ask(app));
    if !asks {
        app.exit(0);
    }
}

/// Whether closing `window` leaves Ovra running in the menu bar: the main
/// window while Keep running is on (Settings > General), where the person
/// has a way back (the Dock on macOS, the icon elsewhere).
fn keeps_running(window: &tauri::Window) -> bool {
    let stay = window
        .try_state::<background::Background>()
        .is_some_and(|b| b.stays());
    let way_back = cfg!(target_os = "macos")
        || window
            .try_state::<outside::Outside>()
            .is_some_and(|o| o.has_icon());
    background::hides_on_close(window.label(), stay, way_back)
}

/// The app's own system notifications, for the main window only
/// (`notices`): their permission, and showing or taking back one.
#[tauri::command]
async fn ovra_notice(
    webview: tauri::Webview,
    call: notices::NoticeCall,
) -> Result<Option<&'static str>, String> {
    main_only(&webview)?;
    notices::run(call).await
}

/// The keys that bring Ovra up from any app, as the person set them in
/// Settings; `None` turns them off. For the main window only.
#[tauri::command]
fn ovra_global_shortcut(
    webview: tauri::Webview,
    app: tauri::AppHandle,
    keys: Option<String>,
) -> Result<(), String> {
    main_only(&webview)?;
    outside::set_shortcut(&app, keys.as_deref())
}

/// The sizes Settings > General offers for a window (`ui/src/shell/zoom.svelte.ts`).
const ZOOM: std::ops::RangeInclusive<f64> = 0.9..=2.0;

/// Draws `window` at `scale` (1 is the default size), as the person set it in
/// Settings or with Mod+= / Mod+-. Only the calling window changes.
#[tauri::command]
fn ovra_zoom(webview: tauri::Webview, scale: f64) -> Result<(), String> {
    main_or_remote(&webview)?;
    if !ZOOM.contains(&scale) {
        return Err(format!("A window size of {scale} is not offered."));
    }
    webview
        .set_zoom(scale)
        .map_err(|err| format!("Ovra could not resize the window's contents: {err}"))?;
    if webview.label() == "main"
        && let Some(screens) = webview.try_state::<screens::Screens>()
    {
        screens.zoomed(scale);
    }
    Ok(())
}

/// Shows the system's folder dialog over `window` and returns the chosen
/// folder, or `None` when the person cancels. The UI hands the path to
/// `projects.add`, which validates it like a typed one. Called from Rust, so
/// the window gets no dialog permission of its own.
#[tauri::command]
async fn ovra_pick_folder(webview: tauri::Webview) -> Result<Option<String>, String> {
    main_only(&webview)?;
    let dialog = webview.dialog().file().set_parent(&webview.window());
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_folder())
        .await
        .map_err(|err| format!("The folder dialog failed: {err}"))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|_| "That folder is not on this computer.".to_owned())?;
    path.into_os_string()
        .into_string()
        .map(Some)
        .map_err(|_| "Ovra cannot open folders whose path is not valid Unicode yet.".to_owned())
}

/// Shows the system's file dialog in the Applications folder, for Open
/// with…, and returns the chosen app, or `None` when the person cancels.
/// The UI hands the path to `open.with`, which checks it is an app and that
/// the file is no program before it runs `open -a`.
#[tauri::command]
async fn ovra_pick_app(webview: tauri::Webview) -> Result<Option<String>, String> {
    main_only(&webview)?;
    let dialog = webview
        .dialog()
        .file()
        .set_parent(&webview.window())
        .set_title("Open with")
        .set_directory("/Applications")
        .add_filter("Applications", &["app"]);
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file())
        .await
        .map_err(|err| format!("The app dialog failed: {err}"))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|_| "That app is not on this computer.".to_owned())?;
    path.into_os_string()
        .into_string()
        .map(Some)
        .map_err(|_| "Ovra cannot open apps whose path is not valid Unicode yet.".to_owned())
}

/// What the window learns about a drop: its id, the paths (for opening a
/// dropped folder as a project, through `projects.add` like a typed path)
/// and where it landed, in CSS pixels.
#[derive(Clone, serde::Serialize)]
struct DropFrame {
    id: String,
    paths: Vec<String>,
    x: f64,
    y: f64,
}

/// Files dragged over a window from another app, or out of Ovra and back.
fn on_drag_drop(window: &tauri::Window, drag: &tauri::DragDropEvent) {
    match drag {
        tauri::DragDropEvent::Enter { position, .. } | tauri::DragDropEvent::Over { position } => {
            on_drag_over(window, Some(*position));
        }
        tauri::DragDropEvent::Drop { paths, position } => {
            on_drag_over(window, None);
            on_drop(window, paths, *position);
        }
        _ => on_drag_over(window, None),
    }
}

/// Keeps a drop onto the main window under a new id and tells the window.
/// On macOS a file Ovra may not open (a screenshot's thumbnail) is read
/// into Ovra's own drops folder first (`drop_promise`).
fn on_drop(window: &tauri::Window, paths: &[std::path::PathBuf], at: tauri::PhysicalPosition<f64>) {
    if window.label() != "main" {
        return;
    }
    #[cfg(target_os = "macos")]
    if let Ok(cache) = window.app_handle().path().app_cache_dir() {
        let later = window.clone();
        let done = move |paths: Vec<std::path::PathBuf>| keep_drop(&later, &paths, at);
        // A panic here unwinds through AppKit's drop handler and ends the
        // whole app, agents included: the drop goes on as dropped instead.
        let rescued = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop_promise::rescue(paths, &cache.join("drops"), done)
        }));
        if rescued.unwrap_or(false) {
            return;
        }
    }
    keep_drop(window, paths, at);
}

fn keep_drop(
    window: &tauri::Window,
    paths: &[std::path::PathBuf],
    at: tauri::PhysicalPosition<f64>,
) {
    let Some(link) = window.try_state::<core_link::CoreLink>() else {
        return;
    };
    let at = css_point(window, at);
    // A drop onto an extension's screen is the screen's, never the project's.
    if over_screen(window, at) {
        return;
    }
    let (link, app) = (link.inner().clone(), window.app_handle().clone());
    let paths = paths.to_vec();
    // The core keeps the paths; the page gets their id.
    tauri::async_runtime::spawn(async move {
        let call = core_calls::Call::Drop {
            paths: paths.clone(),
        };
        let id: String = match link.ask(call).await {
            Ok(id) => id,
            Err(why) => {
                eprintln!("ovra: a drop was lost: {why}");
                return;
            }
        };
        let frame = DropFrame {
            id,
            paths: paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            x: at.x,
            y: at.y,
        };
        if let Some(mailboxes) = app.try_state::<mailbox::Mailboxes>() {
            mailboxes.send("main", json!({ "drop": frame }));
        }
    });
}

/// Where files dragged in from outside are while they are over the main
/// window, in CSS pixels (`ovra://drag-over`); null once they leave or drop.
fn on_drag_over(window: &tauri::Window, at: Option<tauri::PhysicalPosition<f64>>) {
    if window.label() != "main" {
        return;
    }
    let at = at
        .map(|at| css_point(window, at))
        .filter(|at| !over_screen(window, *at));
    if let Some(mailboxes) = window.try_state::<mailbox::Mailboxes>() {
        mailboxes.send("main", json!({ "dragOver": at }));
    }
}

/// Whether an extension's screen lies under `at`.
fn over_screen(window: &tauri::Window, at: tauri::LogicalPosition<f64>) -> bool {
    window
        .try_state::<screens::Screens>()
        .is_some_and(|screens| screens.covers(at.x, at.y))
}

/// A drag position from the window's drop handler in CSS pixels. Tauri
/// calls it physical, but only WebView2 reports device pixels: WebKit on
/// macOS (points) and WebKitGTK report CSS pixels already, so dividing
/// there put a Retina drop at half its place.
fn css_point(
    window: &tauri::Window,
    at: tauri::PhysicalPosition<f64>,
) -> tauri::LogicalPosition<f64> {
    if cfg!(windows) {
        at.to_logical(window.scale_factor().unwrap_or(1.0))
    } else {
        tauri::LogicalPosition::new(at.x, at.y)
    }
}

/// Copies the drop `drop_id` into the folder `target_dir` of `project`
/// (`core_calls::Calls::import`).
#[tauri::command]
async fn ovra_import_drop(
    webview: tauri::Webview,
    link: tauri::State<'_, core_link::CoreLink>,
    drop_id: String,
    project: ProjectId,
    target_dir: String,
    clash: core_calls::ClashAnswer,
) -> Result<core_calls::ImportReply, String> {
    main_only(&webview)?;
    link.ask(core_calls::Call::ImportDrop {
        drop_id,
        project,
        target_dir,
        clash,
    })
    .await
}

/// Tells the UI, before it starts, that the window draws its content under
/// the title bar (`titleBarStyle: Overlay`, macOS only), so the title bar
/// leaves room for the traffic lights. The UI never asks which OS it runs on.
fn window_chrome<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let script = if cfg!(target_os = "macos") {
        "(() => {
          const set = () => document.documentElement.setAttribute('data-chrome', 'overlay');
          if (document.documentElement) set();
          else document.addEventListener('readystatechange', set, { once: true });
        })();"
    } else {
        ""
    };
    tauri::plugin::Builder::new("ovra-chrome")
        .js_init_script(script)
        .build()
}

/// The pods' folder (`ovra_servers::servers_dir`), removed when the app
/// exits.
struct ServersDir(std::path::PathBuf);

/// This run's crash report file, with its panics written into it, marked
/// settled after [`ovra_store::CRASH_SETTLE`]; none when the folder cannot
/// be written.
fn crash_files(data_dir: &std::path::Path) -> Option<Arc<CrashFiles>> {
    match CrashFiles::start(data_dir) {
        Ok(files) => {
            let files = Arc::new(files);
            files.write_panics();
            let settling = files.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(ovra_store::CRASH_SETTLE).await;
                settling.settled();
            });
            Some(files)
        }
        Err(error) => {
            eprintln!("ovra: crash reports are off: the crashes folder cannot be written: {error}");
            None
        }
    }
}

/// The link to the core in a process of its own, where this Ovra keeps
/// one there, kept while the window runs.
fn apart(
    app: &tauri::App,
    data_dir: &std::path::Path,
    events: &tokio::sync::mpsc::Sender<String>,
) -> Option<Result<core_link::CoreLink, String>> {
    #[cfg(unix)]
    if core_link::apart::possible() {
        let handle = app.handle().clone();
        let stopped = move |why: String| core_stopped(&handle, &why);
        return Some(tauri::async_runtime::block_on(async {
            let link = core_link::apart::attach(data_dir, events.clone()).await?;
            core_link::apart::keep(link.clone(), data_dir.to_owned(), events.clone(), stopped);
            Ok(link)
        }));
    }
    let _ = (app, data_dir, events);
    None
}

/// Says that the core stopped and could not start again, and quits once
/// the person closed the message.
#[cfg(unix)]
fn core_stopped(app: &tauri::AppHandle, why: &str) {
    eprintln!("ovra: the core stopped: {why}");
    app.dialog()
        .message(format!(
            "{why}\n\nOpen Ovra again to go on: agents that were working go on by themselves."
        ))
        .title("Ovra's core stopped")
        .kind(tauri_plugin_dialog::MessageDialogKind::Error)
        .show({
            let app = app.clone();
            move |_| app.exit(1)
        });
}

/// The core built in this process, its link and the SSH it uses.
fn in_process(
    app: &tauri::App,
    data_dir: &std::path::Path,
    crashes: Option<Arc<CrashFiles>>,
    safe_start: bool,
    events: tokio::sync::mpsc::Sender<String>,
) -> Result<(core_link::CoreLink, Arc<ovra_ssh::OpenSsh>), Box<dyn std::error::Error>> {
    if !core_main::lock(data_dir)? {
        return Err("Another Ovra is using this data folder. Quit it and open Ovra again.".into());
    }
    let resolver = app.handle().clone();
    let built = core_main::build(
        data_dir,
        Arc::new(move |path: &str| Some(resolver.asset_resolver().get(path.to_owned())?.bytes)),
        crashes,
        safe_start,
        updates::service(app.handle()),
    )?;
    core_main::start_work(&built, |work| {
        tauri::async_runtime::spawn(work);
    });
    let looking = built.core.clone();
    tauri::async_runtime::spawn(async move { looking.look_for_updates() });
    let core_main::Built {
        core,
        fs,
        store,
        ssh,
        tunnels,
        servers_dir,
        ..
    } = built;
    app.manage(tunnels);
    app.manage(ServersDir(servers_dir));
    let calls = core_calls::Calls::new(core.clone(), fs, store);
    let link = tauri::async_runtime::block_on(core_link::CoreLink::in_process(
        core,
        calls,
        core_main::hello(),
        events,
    ))?;
    Ok((link, ssh))
}

/// Wires the services into the core and the core into the window.
fn start(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir()?;
    std::fs::create_dir_all(&data_dir)?;
    let crashes = crash_files(&data_dir);
    // Two crashes in a row while opening: this run starts without extensions.
    let safe_start = crashes.as_ref().is_some_and(|c| c.safe_start());
    let background = background::Background::load(&data_dir);
    // Started at login with Keep running on: Ovra waits in the menu bar.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if background::starts_hidden(&args, background.stays())
        && let Some(window) = app.get_webview_window("main")
    {
        let _ = window.hide();
    }
    app.manage(background);
    if let Some(crashes) = &crashes {
        app.manage(crashes.clone());
    }
    // The window speaks to its core only over the link: to a core in a
    // process of its own where its executable lasts, otherwise to one in
    // this process (ADR 0040).
    let (events_tx, mut events) = tokio::sync::mpsc::channel(core_link::EVENTS_HELD);
    let (link, ssh) = match apart(app, &data_dir, &events_tx) {
        // Until hosts and pins go through the core, the window's own.
        Some(link) => (link?, Arc::new(ovra_ssh::OpenSsh::new(&data_dir))),
        None => in_process(app, &data_dir, crashes.clone(), safe_start, events_tx)?,
    };
    app.manage(link.clone());
    app.manage(QuitGuard {
        link: link.clone(),
        confirmed: std::sync::atomic::AtomicBool::new(false),
    });
    app.manage(screens::Screens::start(
        app.handle(),
        link.clone(),
        &data_dir,
    ));
    app.manage(remote::Remotes::new(ssh));
    app.manage(mailbox::Mailboxes::default());
    // Maintenance agents of the person drive this window without presses;
    // after the mailboxes, which the window's presses go through.
    #[cfg(unix)]
    control::start(app.handle(), link.clone(), &data_dir);
    // The folders and files Ovra was started with.
    if let Ok(cwd) = std::env::current_dir() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        launch::open_args(app.handle(), &args, &cwd);
    }
    notices::setup(app.handle());
    files_out::setup(app.handle());
    app.manage(edit_keys::EditKeys::default());
    // Command keys reach the page before the menu bar (`command_keys.rs`).
    #[cfg(target_os = "macos")]
    command_keys::install(app.handle().clone());
    app.manage(outside::Outside::default());
    app.manage(tray_panel::Panel::default());
    #[cfg(feature = "security-test")]
    security_test::start(app.handle());
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        // A lagging window gets `info.resync` and keeps receiving. Events
        // go at most once a frame, a burst as one message (`mailbox`).
        let mut last = None;
        while let Some(frames) = mailbox::next_batch(&mut events, last).await {
            // A screen whose extension went off closes.
            if frames
                .iter()
                .any(|frame| mailbox::is_event(frame, "ext.changed"))
            {
                let app = handle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(screens) = app.try_state::<screens::Screens>() {
                        screens.close_gone(&app).await;
                    }
                });
            }
            last = Some(tokio::time::Instant::now());
            // The laptop's events reach its own window only.
            handle
                .state::<mailbox::Mailboxes>()
                .send("main", json!({ "frames": frames }));
        }
    });
    Ok(())
}

/// What every exit does last, also the Windows installer's exit that
/// skips `RunEvent::Exit` (`updates.rs`): public links close, the pods'
/// folder goes, and the next start shows no crash line.
fn before_exit(app: &tauri::AppHandle) {
    if let Some(tunnels) = app.try_state::<Arc<ovra_tunnel::PersonTunnels>>() {
        tunnels.close_all();
    }
    if let Some(dir) = app.try_state::<ServersDir>() {
        let _ = std::fs::remove_dir_all(&dir.0);
    }
    // A quit the person made: the next start shows no crash line.
    if let Some(crashes) = app.try_state::<Arc<CrashFiles>>() {
        crashes.quit();
    }
}

/// Asks before the person quits while agents work.
struct QuitGuard {
    link: core_link::CoreLink,
    /// The person said Quit: the next exit goes through.
    confirmed: std::sync::atomic::AtomicBool,
}

impl QuitGuard {
    /// Whether the exit waits for the person's answer.
    fn ask<R: tauri::Runtime>(&self, app: &tauri::AppHandle<R>) -> bool {
        use std::sync::atomic::Ordering;
        if self.confirmed.load(Ordering::SeqCst) {
            return false;
        }
        // A core that is gone stops nothing.
        if self.link.gone() {
            return false;
        }
        let warning = match self
            .link
            .ask_now::<Option<String>>(core_calls::Call::QuitWarning {})
        {
            Ok(None) => return false,
            Ok(Some(warning)) => warning,
            // A busy core may not answer in time: ask anyway.
            Err(_) => "Agents may be working. Quitting stops them.".to_owned(),
        };
        let handle = app.clone();
        app.dialog()
            .message(warning)
            .title("Quit Ovra?")
            .kind(tauri_plugin_dialog::MessageDialogKind::Warning)
            .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom(
                "Quit".to_owned(),
                "Cancel".to_owned(),
            ))
            .show(move |quit| {
                if quit && let Some(guard) = handle.try_state::<QuitGuard>() {
                    guard.confirmed.store(true, Ordering::SeqCst);
                    handle.exit(0);
                }
            });
        true
    }
}

/// Says why Ovra cannot start and quits once the person closes the message.
fn refuse_start(app: &tauri::AppHandle, reason: &str) {
    eprintln!("ovra failed to start: {reason}");
    for window in app.webview_windows().values() {
        let _ = window.hide();
    }
    app.dialog()
        .message(reason)
        .title("Ovra could not start")
        .kind(tauri_plugin_dialog::MessageDialogKind::Error)
        .show(|_| std::process::exit(1));
}

fn main() {
    // As a script worker, this process runs one agent's script.
    ovra_code_mode::worker_if_asked();
    // Inside an agent's sandbox this process is the sandbox's helper.
    ovra_sandbox::helper_if_asked();
    // As a server pod, this process is the pod's init.
    ovra_servers::pod_init_if_asked();
    // Started by an ACP agent inside its sandbox, this process is the
    // bridge to Ovra's IDE tools.
    #[cfg(unix)]
    ovra_acp_client::mcp_bridge_if_asked();
    // Run by Claude in a terminal session, this process is its hook
    // (`docs/specs/claude-terminal-fallback.md`).
    ovra_agent_runtime::claude_hook_if_asked();
    // Started from the Finder or a launcher, the app lacks the user's PATH.
    ovra_sandbox::use_login_path();
    // Taken before anything could replace the binary.
    #[cfg(unix)]
    let _ = core_main::build_id();
    let context = tauri::generate_context!();
    // Started by Ovra's window as its core (ADR 0040), this process serves
    // it and never opens a window.
    #[cfg(unix)]
    if let Some(data_dir) = core_main::asked() {
        let context: &'static tauri::Context = Box::leak(Box::new(context));
        core_main::run(
            &data_dir,
            Arc::new(|path: &str| {
                let key = tauri::utils::assets::AssetKey::from(path);
                Some(context.assets().get(&key)?.into_owned())
            }),
        );
    }
    let builder = tauri::Builder::default();
    // On macOS the menu bar runs the UI's commands; elsewhere there is none.
    let builder = if cfg!(target_os = "macos") {
        builder.menu(menu::build).on_menu_event(menu::forward)
    } else {
        builder
    };
    // ProMotion displays scroll at 120 Hz, not WebKit's default 60 fps.
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(frame_rate::plugin());
    // A release build's webviews start without the Web Inspector.
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(devtools::plugin());
    // Ovra's own updates, in a release build only (`updates.rs`).
    let builder = match updates::plugin() {
        Some(plugin) => builder.plugin(plugin),
        None => builder,
    };
    let result = builder
        // Registered first: a second launch brings this Ovra up and quits
        // before it opens the project database the first one holds.
        // A second launch's folders and files open here.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            outside::bring_up(app);
            let args = args.get(1..).unwrap_or_default();
            launch::open_args(app, args, std::path::Path::new(&cwd));
        }))
        // Provides window.Notification to the UI for system notifications.
        .plugin(tauri_plugin_notification::init())
        // Open at login (Settings > General), set from Rust only
        // (`ovra_background`): no window gets the plugin's own commands.
        .plugin(background::plugin())
        // Folder and app dialogs, opened from Rust only (`ovra_pick_folder`,
        // `ovra_pick_app`, `ovra_save_export`, `ovra_pick_import`).
        .plugin(tauri_plugin_dialog::init())
        // The shortcut that brings Ovra up, registered from Rust only
        // (`ovra_global_shortcut`).
        .plugin(outside::shortcut_plugin())
        .plugin(window_chrome())
        // Kept before the app starts: macOS can hand over a folder first.
        .manage(launch::Waiting::default())
        // Whether the page may hand files to other apps (`files_out.rs`).
        .plugin(files_out::plugin())
        // Whether the page may offer a screenshot of a part of the screen (`capture.rs`).
        .plugin(capture::plugin())
        // Windows open at their last size and place, inside the screen.
        .plugin(window_state::plugin())
        .plugin(window_state::fit_plugin())
        // Extension screens' own path (`screens.rs`).
        .register_asynchronous_uri_scheme_protocol("ovra-ext", screens::serve)
        .setup(|app| {
            // An error returned here would abort the process from inside
            // macOS's launch event: a "quit unexpectedly" report instead of
            // a reason.
            if let Err(err) = start(app) {
                refuse_start(app.handle(), &err.to_string());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                if let Some(mailboxes) = window.try_state::<mailbox::Mailboxes>() {
                    mailboxes.forget(window.label());
                }
                if let Some(id) = ovra_ssh::window::machine(window.label())
                    && let Some(remotes) = window.try_state::<remote::Remotes>()
                {
                    remotes.close(window.app_handle(), &id);
                }
            }
            if let tauri::WindowEvent::DragDrop(drag) = event {
                on_drag_drop(window, drag);
            }
            if let tauri::WindowEvent::Focused(false) = event {
                tray_panel::blurred(window);
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && keeps_running(window)
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        // With child webviews (the `unstable` feature) drags over a window's
        // page come as the webview's events, not the window's.
        .on_webview_event(|webview, event| {
            if let tauri::WebviewEvent::DragDrop(drag) = event {
                on_drag_drop(&webview.window(), drag);
            }
        })
        .invoke_handler(tauri::generate_handler![
            ovra_call,
            ovra_subscribe,
            ovra_pick_folder,
            ovra_pick_app,
            export_files::ovra_save_export,
            export_files::ovra_pick_import,
            ovra_import_drop,
            files_out::ovra_drag_out,
            files_out::ovra_copy_files,
            edit_keys::ovra_edit_keys,
            devtools::ovra_devtools,
            ovra_remote_show,
            ovra_remote_reconnect,
            ovra_remote_disconnect,
            ovra_remote_stop,
            ovra_remote_restart,
            ovra_remote_install,
            ovra_open_url,
            ovra_preview_open,
            ovra_attention,
            ovra_global_shortcut,
            background::ovra_background,
            tray_panel::ovra_tray_ready,
            tray_panel::ovra_tray_pick,
            ovra_notice,
            ovra_zoom,
            cli::ovra_cli,
            capture::ovra_capture,
            screens::ovra_screen_open,
            screens::ovra_screen_place,
            screens::ovra_screen_close,
            screens::ext_ready,
            screens::ext_changed,
            screens::ext_open
        ])
        .build(context);
    match result {
        Ok(app) => app.run(|app, event| {
            // The person's own quit (Cmd+Q, the last window closed) asks
            // first while agents work: it stops them for good.
            if let tauri::RunEvent::ExitRequested {
                api, code: None, ..
            } = &event
                && let Some(guard) = app.try_state::<QuitGuard>()
                && guard.ask(app)
            {
                api.prevent_exit();
            }
            // A click on the Dock icon while the window waits hidden.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = &event
                && app
                    .get_webview_window("main")
                    .is_some_and(|main| !main.is_visible().unwrap_or(true))
            {
                outside::bring_up(app);
            }
            // A folder dropped on the Dock icon or opened with Ovra in the Finder.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &event {
                launch::opened(app, urls);
            }
            if let tauri::RunEvent::Exit = event {
                // The person's Quit ends the core too, as before it lived
                // apart: its agents stop and go on at the next start.
                if let Some(link) = app.try_state::<core_link::CoreLink>() {
                    link.quit_now();
                }
                before_exit(app);
            }
        }),
        Err(err) => {
            eprintln!("ovra failed to start: {err}");
            std::process::exit(1);
        }
    }
}
