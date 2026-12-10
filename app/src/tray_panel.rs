//! The menu-bar icon's panel (macOS and Windows): a small window under the
//! icon that shows what waits with its answers, the tasks at work, and a box
//! that tells a project's Coordinator. It draws the window's last word
//! (`outside::Attention`) and hands every pick back to the main window,
//! which answers as its own Needs you does. The panel's page (`tray.html`)
//! reaches two commands only (`capabilities/tray.json`): `ovra_tray_ready`
//! for its channel and `ovra_tray_pick`; it never reaches the core.
//! Every pick is checked here against what the panel was shown. Linux has
//! no click on the icon: there the icon keeps its menu (`outside.rs`).

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, Runtime, WebviewUrl, WebviewWindowBuilder};

use crate::mailbox::Mailboxes;
use crate::outside::{self, Attention, Outside, TaskState};

/// Whether the icon opens the panel on this system.
pub(crate) const SHOWN: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// The panel's webview, and its window.
pub(crate) const LABEL: &str = "tray";
/// Width and the bounds of height, in logical pixels.
const WIDTH: f64 = 360.0;
const MIN_HEIGHT: f64 = 120.0;
const MAX_HEIGHT: f64 = 640.0;
/// Room between the icon and the panel, in logical pixels.
const GAP: f64 = 6.0;
/// The longest message the box may send.
const MAX_TELL: usize = 20_000;
/// A click on the icon this soon after the panel hid (the same click took
/// its focus away) closes it rather than opening it again.
const REOPEN_AFTER: Duration = Duration::from_millis(300);

/// Where the icon is and when the panel last hid.
#[derive(Default)]
pub(crate) struct Panel(Mutex<PanelState>);

#[derive(Default)]
struct PanelState {
    icon: Option<Area>,
    hidden_at: Option<Instant>,
}

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Area {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

/// Where a panel of `size` (width, height) goes for an icon at `icon` on
/// `screen` (its work area): centred under the icon, above it when the icon
/// sits at the screen's foot (a taskbar), and always inside the screen.
pub(crate) fn place(icon: Area, size: (f64, f64), screen: Area, gap: f64) -> (f64, f64) {
    let (width, height) = size;
    let centre = icon.x + icon.width / 2.0;
    let max_x = (screen.x + screen.width - width).max(screen.x);
    let x = (centre - width / 2.0).clamp(screen.x, max_x);
    let below = icon.y + icon.height + gap;
    let above = icon.y - gap - height;
    let fits_below = below + height <= screen.y + screen.height;
    let y = if fits_below || above < screen.y {
        below
    } else {
        above
    };
    let max_y = (screen.y + screen.height - height).max(screen.y);
    (x, y.clamp(screen.y, max_y))
}

/// What the panel's page may ask for.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "pick", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Pick {
    /// Open a task's row in the window.
    Need {
        key: String,
    },
    /// Allow or Deny a task's one approval.
    Answer {
        key: String,
        allow: bool,
    },
    /// One of a question's offered answers.
    Reply {
        key: String,
        text: String,
    },
    /// Tell a project's Coordinator.
    Tell {
        project: String,
        text: String,
    },
    /// Bring the window up.
    Open,
    /// Settings in the window.
    Settings,
    /// Escape: the panel hides.
    Close,
    Quit,
    /// The page's own height, in logical pixels.
    Size {
        height: u32,
    },
}

/// The most a question may hold to reach the panel; a bigger one is answered in the window.
const MAX_QUESTION: usize = 2_000;
const MAX_OPTIONS: usize = 6;
const MAX_OPTION: usize = 200;

/// `task`'s question, if the panel may offer its answers.
fn question(task: &outside::TaskItem) -> Option<&outside::Question> {
    task.question.as_ref().filter(|q| {
        task.state == TaskState::Needs
            && q.text.len() <= MAX_QUESTION
            && !q.options.is_empty()
            && q.options.len() <= MAX_OPTIONS
            && q.options
                .iter()
                .all(|o| !o.trim().is_empty() && o.len() <= MAX_OPTION)
    })
}

/// What a pick does.
#[derive(Debug, PartialEq)]
pub(crate) enum Route {
    /// Tells the main window `message`; brings it up first when `up`. The
    /// panel hides when `hide`.
    Main {
        message: Value,
        up: bool,
        hide: bool,
    },
    Open,
    Close,
    Quit,
    Size(f64),
    /// Not something the panel was offered: nothing happens.
    Drop,
}

/// The route of `pick`, given what the panel was shown (`attention`) and the
/// keys Allow and Deny are offered for (`asks`).
pub(crate) fn route(pick: Pick, attention: &Attention, asks: &HashSet<String>) -> Route {
    let row = |key: &str| attention.rows().find(|t| t.key == key);
    // With the icon off the panel shows nothing: nothing it sends is answered.
    if !attention.icon
        && matches!(
            pick,
            Pick::Need { .. } | Pick::Answer { .. } | Pick::Reply { .. } | Pick::Tell { .. }
        )
    {
        return Route::Drop;
    }
    match pick {
        Pick::Need { key } if row(&key).is_some() => Route::Main {
            message: json!({ "need": key }),
            up: true,
            hide: true,
        },
        Pick::Answer { key, allow } if asks.contains(&key) => Route::Main {
            message: json!({ "answer": { "key": key, "allow": allow } }),
            up: false,
            hide: false,
        },
        Pick::Reply { key, text }
            if row(&key)
                .is_some_and(|t| question(t).is_some_and(|q| q.options.contains(&text))) =>
        {
            Route::Main {
                message: json!({ "reply": { "key": key, "text": text } }),
                up: false,
                hide: false,
            }
        }
        Pick::Tell { project, text }
            if attention.projects.iter().any(|p| p.id == project)
                && !text.trim().is_empty()
                && text.len() <= MAX_TELL =>
        {
            Route::Main {
                message: json!({ "tell": { "project": project, "text": text } }),
                up: false,
                hide: true,
            }
        }
        Pick::Open => Route::Open,
        Pick::Close => Route::Close,
        Pick::Settings => Route::Main {
            message: json!({ "menu": "settings.open" }),
            up: true,
            hide: true,
        },
        Pick::Quit => Route::Quit,
        Pick::Size { height } => Route::Size(f64::from(height).clamp(MIN_HEIGHT, MAX_HEIGHT)),
        _ => Route::Drop,
    }
}

/// What the panel is shown: the window's word, with an approval's request
/// only where the icon's menu offers Allow for it (shown whole, no warning).
pub(crate) fn shown(attention: &Attention, asks: &HashSet<String>) -> Value {
    let mut out = attention.clone();
    for task in &mut out.tasks {
        if !asks.contains(&task.key) {
            task.ask = None;
        }
        if question(task).is_none() {
            task.question = None;
        }
    }
    json!({ "attention": out })
}

/// Tells the panel what the window said, if it is open.
pub(crate) fn draw<R: Runtime>(app: &AppHandle<R>, attention: &Attention, asks: &HashSet<String>) {
    if let Some(mailboxes) = app.try_state::<Mailboxes>() {
        mailboxes.send(LABEL, shown(attention, asks));
    }
}

/// Hides the panel, if there is one.
pub(crate) fn hide<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// A click on the icon: a left click opens the panel, or closes it.
pub(crate) fn on_icon<R: Runtime>(icon: &TrayIcon<R>, event: TrayIconEvent) {
    if !SHOWN {
        return;
    }
    let TrayIconEvent::Click {
        rect,
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    else {
        return;
    };
    let app = icon.app_handle();
    let scale = app
        .get_webview_window("main")
        .and_then(|w| w.scale_factor().ok())
        .unwrap_or(1.0);
    let at = rect.position.to_physical::<f64>(scale);
    let size = rect.size.to_physical::<f64>(scale);
    let area = Area {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
    };
    if let Err(err) = toggle(app, area) {
        eprintln!("ovra: the menu-bar panel could not open: {err}");
    }
}

fn toggle<R: Runtime>(app: &AppHandle<R>, icon: Area) -> tauri::Result<()> {
    let panel = app.state::<Panel>();
    {
        let mut state = panel.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.icon = Some(icon);
        if state
            .hidden_at
            .take()
            .is_some_and(|at| at.elapsed() < REOPEN_AFTER)
        {
            return Ok(());
        }
    }
    let window = match app.get_webview_window(LABEL) {
        Some(window) if window.is_visible()? => {
            window.hide()?;
            return Ok(());
        }
        Some(window) => window,
        None => build(app)?,
    };
    put(app, &window, None)?;
    window.show()?;
    window.set_focus()?;
    // Its answers wait a moment again before a press counts.
    if let Some(mailboxes) = app.try_state::<Mailboxes>() {
        mailboxes.send(LABEL, json!({ "shown": true }));
    }
    Ok(())
}

/// Moves the panel under the icon, at `height` (logical) when given.
fn put<R: Runtime>(
    app: &AppHandle<R>,
    window: &tauri::WebviewWindow<R>,
    height: Option<f64>,
) -> tauri::Result<()> {
    let Some(icon) = app
        .state::<Panel>()
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .icon
    else {
        return Ok(());
    };
    let monitor = app
        .monitor_from_point(icon.x + icon.width / 2.0, icon.y + icon.height / 2.0)?
        .or(window.current_monitor()?);
    let Some(monitor) = monitor else {
        return Ok(());
    };
    let scale = monitor.scale_factor();
    if let Some(height) = height {
        window.set_size(tauri::LogicalSize::new(WIDTH, height))?;
    }
    let size = window.outer_size()?;
    let work = monitor.work_area();
    let screen = Area {
        x: f64::from(work.position.x),
        y: f64::from(work.position.y),
        width: f64::from(work.size.width),
        height: f64::from(work.size.height),
    };
    let (x, y) = place(
        icon,
        (f64::from(size.width), f64::from(size.height)),
        screen,
        GAP * scale,
    );
    window.set_position(PhysicalPosition::new(x, y))
}

fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<tauri::WebviewWindow<R>> {
    let dev = app.config().build.dev_url.clone();
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("tray.html".into()))
        .title("Ovra")
        .inner_size(WIDTH, 420.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .visible_on_all_workspaces(true)
        .disable_drag_drop_handler()
        .devtools(cfg!(debug_assertions))
        // Ovra's own page only (the dev server in a debug build): no link
        // opens in the panel or a new window.
        .on_navigation(move |url| {
            let own = matches!(url.scheme(), "tauri") || url.host_str() == Some("tauri.localhost");
            let dev_server =
                cfg!(debug_assertions) && dev.as_ref().is_some_and(|d| d.origin() == url.origin());
            own || dev_server
        })
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
    #[cfg(target_os = "macos")]
    let builder = builder.effects(
        tauri::window::EffectsBuilder::new()
            .effect(tauri::window::Effect::Popover)
            .state(tauri::window::EffectState::Active)
            .radius(12.0)
            .build(),
    );
    builder.build()
}

/// The panel lost focus: it hides, as a menu does.
pub(crate) fn blurred<R: Runtime>(window: &tauri::Window<R>) {
    if window.label() != LABEL {
        return;
    }
    let _ = window.hide();
    if let Some(panel) = window.try_state::<Panel>() {
        panel
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .hidden_at = Some(Instant::now());
    }
}

/// Refuses any webview but the panel's.
fn panel_only(webview: &tauri::Webview) -> Result<(), String> {
    if webview.label() == LABEL {
        Ok(())
    } else {
        Err("only the menu-bar panel may do this".to_owned())
    }
}

/// The panel's channel; it is shown what the window said last at once.
#[tauri::command]
pub(crate) fn ovra_tray_ready(
    webview: tauri::Webview,
    mailboxes: tauri::State<'_, Mailboxes>,
    outside: tauri::State<'_, Outside>,
    channel: tauri::ipc::Channel<Value>,
) -> Result<(), String> {
    panel_only(&webview)?;
    outside.with_said(|attention, asks| {
        mailboxes.set(LABEL, channel);
        mailboxes.send(LABEL, shown(attention, asks));
    });
    Ok(())
}

/// A pick in the panel, checked against what it was shown.
#[tauri::command]
pub(crate) fn ovra_tray_pick(
    webview: tauri::Webview,
    app: AppHandle,
    outside: tauri::State<'_, Outside>,
    pick: Pick,
) -> Result<(), String> {
    panel_only(&webview)?;
    let (attention, asks) = outside.now();
    match route(pick, &attention, &asks) {
        Route::Main {
            message,
            up,
            hide: h,
        } => {
            if up {
                outside::bring_up(&app);
            }
            if h {
                hide(&app);
            }
            if let Some(mailboxes) = app.try_state::<Mailboxes>() {
                mailboxes.send("main", message);
            }
        }
        Route::Open => {
            hide(&app);
            outside::bring_up(&app);
        }
        Route::Close => hide(&app),
        Route::Quit => crate::quit(&app),
        Route::Size(height) => {
            if let Some(window) = app.get_webview_window(LABEL) {
                put(&app, &window, Some(height)).map_err(|e| e.to_string())?;
            }
        }
        Route::Drop => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outside::{ProjectChoice, Question, TaskItem};

    fn row(key: &str, state: TaskState) -> TaskItem {
        TaskItem {
            key: key.to_owned(),
            project: String::new(),
            title: "Fix".to_owned(),
            line: String::new(),
            state,
            ask: None,
            kind: None,
            question: None,
        }
    }

    fn attention() -> Attention {
        Attention {
            icon: true,
            tasks: vec![
                TaskItem {
                    ask: Some("npm test".to_owned()),
                    ..row("tool:1", TaskState::Needs)
                },
                TaskItem {
                    ask: Some("echo \u{202E}hs.x".to_owned()),
                    ..row("tool:2", TaskState::Needs)
                },
                TaskItem {
                    question: Some(Question {
                        text: "Push now?".to_owned(),
                        options: vec!["Push".to_owned(), "Later".to_owned()],
                        recommended: Some(0),
                    }),
                    ..row("question:t:1", TaskState::Needs)
                },
                row("working:s", TaskState::Working),
            ],
            projects: vec![ProjectChoice {
                id: "p1".to_owned(),
                name: "ovra".to_owned(),
            }],
            current: "p1".to_owned(),
            ..Attention::default()
        }
    }

    fn asks() -> HashSet<String> {
        ["tool:1".to_owned()].into()
    }

    fn sent(pick: Pick) -> Option<Value> {
        match route(pick, &attention(), &asks()) {
            Route::Main { message, .. } => Some(message),
            _ => None,
        }
    }

    #[test]
    fn picks_reach_the_window_only_for_what_the_panel_was_shown() {
        let s = |v: &str| v.to_owned();
        assert_eq!(
            sent(Pick::Answer {
                key: s("tool:1"),
                allow: true
            }),
            Some(json!({ "answer": { "key": "tool:1", "allow": true } }))
        );
        // A request the menu would not show whole gets no Allow here either.
        assert_eq!(
            sent(Pick::Answer {
                key: s("tool:2"),
                allow: true
            }),
            None
        );
        assert_eq!(
            sent(Pick::Answer {
                key: s("tool:9"),
                allow: false
            }),
            None
        );
        assert_eq!(
            sent(Pick::Reply {
                key: s("question:t:1"),
                text: s("Later")
            }),
            Some(json!({ "reply": { "key": "question:t:1", "text": "Later" } }))
        );
        // Only an answer the question offers, and only to a question.
        assert_eq!(
            sent(Pick::Reply {
                key: s("question:t:1"),
                text: s("rm -rf")
            }),
            None
        );
        assert_eq!(
            sent(Pick::Reply {
                key: s("tool:1"),
                text: s("Push")
            }),
            None
        );
        // A question too big for the panel is neither shown nor answered there.
        let mut big = attention();
        if let Some(q) = big.tasks[2].question.as_mut() {
            q.options.push("x".repeat(MAX_OPTION + 1));
        }
        let reply = Pick::Reply {
            key: s("question:t:1"),
            text: s("Push"),
        };
        assert_eq!(route(reply, &big, &asks()), Route::Drop);
        assert_eq!(
            shown(&big, &asks())["attention"]["tasks"][2]["question"],
            Value::Null
        );
        // With the icon off nothing is offered: no Allow either.
        let off = Pick::Answer {
            key: s("tool:1"),
            allow: true,
        };
        assert_eq!(route(off, &attention(), &HashSet::new()), Route::Drop);
        let hidden = Attention {
            icon: false,
            ..attention()
        };
        let tell = Pick::Tell {
            project: s("p1"),
            text: s("x"),
        };
        assert_eq!(route(tell, &hidden, &asks()), Route::Drop);
        let need = Pick::Need {
            key: s("working:s"),
        };
        assert_eq!(route(need, &hidden, &asks()), Route::Drop);
        assert_eq!(
            sent(Pick::Need {
                key: s("working:s")
            }),
            Some(json!({ "need": "working:s" }))
        );
        assert_eq!(
            sent(Pick::Need {
                key: s("working:x")
            }),
            None
        );
        assert_eq!(
            sent(Pick::Tell {
                project: s("p1"),
                text: s("Add dark mode")
            }),
            Some(json!({ "tell": { "project": "p1", "text": "Add dark mode" } }))
        );
        assert_eq!(
            sent(Pick::Tell {
                project: s("p2"),
                text: s("x")
            }),
            None
        );
        assert_eq!(
            sent(Pick::Tell {
                project: s("p1"),
                text: s("  \n")
            }),
            None
        );
        assert_eq!(
            sent(Pick::Tell {
                project: s("p1"),
                text: "x".repeat(MAX_TELL + 1)
            }),
            None
        );
        assert_eq!(
            route(Pick::Size { height: 5000 }, &attention(), &asks()),
            Route::Size(MAX_HEIGHT)
        );
    }

    #[test]
    fn the_page_sends_only_known_picks() {
        let pick = |v: Value| serde_json::from_value::<Pick>(v).ok();
        assert_eq!(
            pick(json!({ "pick": "need", "key": "k" })),
            Some(Pick::Need {
                key: "k".to_owned()
            })
        );
        assert_eq!(pick(json!({ "pick": "quit" })), Some(Pick::Quit));
        assert_eq!(pick(json!({ "pick": "call", "frame": "{}" })), None);
        assert_eq!(
            pick(json!({ "pick": "need", "key": "k", "up": true })),
            None
        );
    }

    #[test]
    fn the_panel_is_shown_only_the_requests_it_may_allow() {
        let shown = shown(&attention(), &asks());
        let tasks = &shown["attention"]["tasks"];
        assert_eq!(tasks[0]["ask"], json!("npm test"));
        assert_eq!(tasks[1]["ask"], Value::Null);
        assert_eq!(shown["attention"]["projects"][0]["name"], json!("ovra"));
    }

    #[test]
    fn the_panel_hangs_under_the_icon_inside_the_screen() {
        let screen = Area {
            x: 0.0,
            y: 50.0,
            width: 1000.0,
            height: 700.0,
        };
        let icon = |x: f64, y: f64| Area {
            x,
            y,
            width: 40.0,
            height: 44.0,
        };
        // Under a menu-bar icon, centred.
        assert_eq!(
            place(icon(500.0, 0.0), (360.0, 400.0), screen, 6.0),
            (340.0, 50.0)
        );
        // Near the right edge: pulled in.
        assert_eq!(
            place(icon(980.0, 0.0), (360.0, 400.0), screen, 6.0),
            (640.0, 50.0)
        );
        // A taskbar icon under the work area: above it, inside the area.
        let bottom = icon(500.0, 760.0);
        let screen = Area {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 750.0,
        };
        assert_eq!(place(bottom, (360.0, 400.0), screen, 6.0), (340.0, 350.0));
        // Taller than the screen: from its top.
        assert_eq!(place(bottom, (360.0, 900.0), screen, 6.0), (340.0, 0.0));
    }
}
