//! Ovra outside its window: the menu-bar icon (the tray elsewhere), the Dock
//! badge and the shortcut that brings Ovra up from any app. The window says
//! what waits for the person and what runs (`ovra_attention`) and which keys
//! the person chose (`ovra_global_shortcut`); the app only draws that and
//! hands picks back to the window: a row's key as `{"need": key}`, Allow or
//! Deny for a task's one approval as `{"answer": {key, allow}}`, "Tell the
//! Coordinator" as the menu command `agents.new_session`.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::image::Image;
use tauri::menu::{IconMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::glyph::{self, Dot};

/// How many tasks the icon's menu lists; the rest are one line.
const MAX_LISTED: usize = 10;
/// How long a listed row may be, in characters.
const MAX_TITLE: usize = 60;
/// The longest key the window may hand over; real keys are far shorter.
const MAX_KEY: usize = 200;

/// What a task's row is about.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TaskState {
    /// Something of it waits for the person: an approval, a question, a failure.
    Needs,
    /// Its result waits for Keep or Discard.
    Review,
    /// It is at work.
    Working,
}

impl TaskState {
    fn dot(self) -> Dot {
        match self {
            TaskState::Needs => Dot::Needs,
            TaskState::Review => Dot::Review,
            TaskState::Working => Dot::Working,
        }
    }
}

/// A task's row, as the window lists it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct TaskItem {
    /// The window's key for it, handed back when it is picked.
    pub(crate) key: String,
    /// Its project's name while several are open, else empty.
    #[serde(default)]
    pub(crate) project: String,
    pub(crate) title: String,
    /// What waits, or how long it has worked.
    #[serde(default)]
    pub(crate) line: String,
    pub(crate) state: TaskState,
    /// Its one approval, spelled out: answered with Allow or Deny here.
    #[serde(default)]
    pub(crate) ask: Option<String>,
    /// Its kind of work (`TaskKind`), for its icon in the panel.
    #[serde(default)]
    pub(crate) kind: Option<String>,
    /// Its one question with answers to pick, answered in the panel.
    #[serde(default)]
    pub(crate) question: Option<Question>,
}

/// A question the panel answers with one press: its words and the answers it offers.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Question {
    pub(crate) text: String,
    pub(crate) options: Vec<String>,
    /// The option the asker suggests, drawn as the main button.
    #[serde(default)]
    pub(crate) recommended: Option<usize>,
}

/// An open project the panel's box can tell the Coordinator of.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct ProjectChoice {
    pub(crate) id: String,
    pub(crate) name: String,
}

/// What the window says about the person's work.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Attention {
    /// Whether the person turned the menu-bar icon on (Settings > General).
    pub(crate) icon: bool,
    /// Whether the Dock (or taskbar) badge counts the tasks that need the person.
    pub(crate) badge: bool,
    /// Whether the system draws dark, as the menu bar does.
    #[serde(default)]
    pub(crate) dark: bool,
    /// One row per task: those that need the person, then those at work.
    pub(crate) tasks: Vec<TaskItem>,
    /// The open projects, for the panel's "Tell the Coordinator" box.
    #[serde(default)]
    pub(crate) projects: Vec<ProjectChoice>,
    /// The project the window shows now: the box's first pick.
    #[serde(default)]
    pub(crate) current: String,
}

impl Attention {
    /// The rows the menu can hand back.
    pub(crate) fn rows(&self) -> impl Iterator<Item = &TaskItem> {
        self.tasks
            .iter()
            .filter(|t| !t.key.is_empty() && t.key.len() <= MAX_KEY)
    }

    /// How many tasks need the person: the window's one count (ADR 0022).
    fn waiting(&self) -> usize {
        self.rows()
            .filter(|t| t.state != TaskState::Working)
            .count()
    }

    /// The icon's dot: the most urgent state of any task, none when nothing goes on.
    fn dot(&self) -> Option<Dot> {
        [TaskState::Needs, TaskState::Review, TaskState::Working]
            .into_iter()
            .find(|s| self.rows().any(|t| t.state == *s))
            .map(TaskState::dot)
    }
}

/// One line of the icon's menu.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Line {
    /// A project's name over its tasks.
    Project(String),
    /// A task; opens it. With `ask`, a submenu answers its one approval.
    Task {
        key: String,
        text: String,
        dot: Dot,
        ask: Option<String>,
    },
    /// A line that only says something.
    Note(String),
    Tell,
    Open,
    Quit,
    Separator,
}

const TELL_ID: &str = "outside.tell";
const OPEN_ID: &str = "outside.open";
const QUIT_ID: &str = "outside.quit";
const NEED_PREFIX: &str = "need:";
const ALLOW_PREFIX: &str = "allow:";
const DENY_PREFIX: &str = "deny:";

/// The icon's menu for `attention`: the tasks grouped by project (named
/// while several are open), each project's waiting tasks before its working ones.
pub(crate) fn lines(attention: &Attention) -> Vec<Line> {
    let mut out = Vec::new();
    let rows: Vec<&TaskItem> = attention.rows().collect();
    if rows.is_empty() {
        out.push(Line::Note("Nothing going on".to_owned()));
    }
    // The rows listed: every waiting task before any working one, each in the window's order.
    let mut picked: Vec<&TaskItem> = rows.clone();
    picked.sort_by_key(|r| r.state == TaskState::Working);
    picked.truncate(MAX_LISTED);
    let listed = picked.len();
    let mut projects: Vec<&str> = Vec::new();
    for row in &picked {
        if !projects.contains(&row.project.as_str()) {
            projects.push(&row.project);
        }
    }
    for project in projects {
        if !project.is_empty() {
            out.push(Line::Project(clip(project)));
        }
        for row in picked.iter().filter(|r| r.project == project) {
            let text = if row.line.trim().is_empty() {
                clip(&row.title)
            } else {
                clip(&format!("{} · {}", one_line(&row.title), row.line))
            };
            out.push(Line::Task {
                key: row.key.clone(),
                text,
                dot: row.state.dot(),
                // Allow only for what is shown whole: one line the menu does not cut.
                ask: row
                    .ask
                    .clone()
                    .filter(|ask| row.state == TaskState::Needs && shown_whole(ask)),
            });
        }
    }
    if rows.len() > listed {
        out.push(Line::Note(format!("{} more in Ovra", rows.len() - listed)));
    }
    out.push(Line::Separator);
    out.push(Line::Tell);
    out.push(Line::Open);
    out.push(Line::Separator);
    out.push(Line::Quit);
    out
}

/// What the icon shows beside itself (macOS) and as its tooltip.
pub(crate) fn count_text(attention: &Attention) -> (Option<String>, String) {
    let waiting = attention.waiting();
    let working = attention.rows().count() - waiting;
    let mut said = Vec::new();
    match waiting {
        0 => {}
        1 => said.push("1 task needs you".to_owned()),
        n => said.push(format!("{n} tasks need you")),
    }
    if working > 0 {
        said.push(format!("{working} working"));
    }
    let tooltip = if said.is_empty() {
        "Ovra".to_owned()
    } else {
        format!("Ovra: {}", said.join(" · "))
    };
    ((waiting > 0).then(|| waiting.to_string()), tooltip)
}

/// Whether `ask` shows exactly as it is in a menu line: one line, not cut,
/// plain printable ASCII (no control, zero-width or reordering characters)
/// and no `&`, which menus read as a mnemonic mark. Anything else is
/// answered in the window, where it shows whole.
fn shown_whole(ask: &str) -> bool {
    !ask.is_empty()
        && one_line(ask) == ask
        && ask.chars().count() <= MAX_TITLE
        && ask
            .chars()
            .all(|c| c == ' ' || (c.is_ascii_graphic() && c != '&'))
}

/// `text` as a menu shows it: menus drop a lone `&` and show `&&` as one.
fn label(text: &str) -> String {
    text.replace('&', "&&")
}

/// The keys `lines` offers Allow and Deny for: a pick of any other is dropped.
pub(crate) fn offered(lines: &[Line]) -> HashSet<String> {
    lines
        .iter()
        .filter_map(|l| match l {
            Line::Task {
                key, ask: Some(_), ..
            } => Some(key.clone()),
            _ => None,
        })
        .collect()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `title` on one line, at most `MAX_TITLE` characters.
fn clip(title: &str) -> String {
    let one = one_line(title);
    if one.chars().count() <= MAX_TITLE {
        return if one.is_empty() {
            "Untitled".to_owned()
        } else {
            one
        };
    }
    let mut cut: String = one.chars().take(MAX_TITLE - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

/// The picked menu id's meaning.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pick<'a> {
    Need(&'a str),
    Answer { key: &'a str, allow: bool },
    Tell,
    Open,
    Quit,
}

pub(crate) fn pick(id: &str) -> Option<Pick<'_>> {
    match id {
        TELL_ID => Some(Pick::Tell),
        OPEN_ID => Some(Pick::Open),
        QUIT_ID => Some(Pick::Quit),
        _ => id
            .strip_prefix(NEED_PREFIX)
            .map(Pick::Need)
            .or_else(|| {
                id.strip_prefix(ALLOW_PREFIX)
                    .map(|key| Pick::Answer { key, allow: true })
            })
            .or_else(|| {
                id.strip_prefix(DENY_PREFIX)
                    .map(|key| Pick::Answer { key, allow: false })
            }),
    }
}

/// The keys in Tauri's notation, from the window's (`Alt+Space`, `Mod` for
/// Cmd on a Mac and Ctrl elsewhere). Refused unless they hold Alt or two
/// modifiers: one alone (Cmd+C, Ctrl+Space) would take keys most apps use.
/// A few system keys that pass that rule are refused by name (`SYSTEM`);
/// others the person may still pick, and the system may then refuse them.
pub(crate) fn accelerator(keys: &str) -> Result<String, String> {
    accelerator_on(keys, cfg!(target_os = "macos"))
}

/// System keys the modifier rule lets through: close a window, and the
/// Mac's screenshots.
const SYSTEM: &[&str] = &["Alt+F4"];
const SYSTEM_MAC: &[&str] = &["Mod+Shift+3", "Mod+Shift+4", "Mod+Shift+5"];

fn accelerator_on(keys: &str, mac: bool) -> Result<String, String> {
    let parts: Vec<&str> = keys.split('+').collect();
    let (key, mods) = parts.split_last().ok_or_else(refused)?;
    let mut seen = Vec::new();
    for part in mods {
        if !matches!(*part, "Mod" | "Ctrl" | "Alt" | "Shift") || seen.contains(part) {
            return Err(refused());
        }
        seen.push(*part);
    }
    let key_ok = matches!(key.len(), 1 if key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
        || *key == "Space"
        || key
            .strip_prefix('F')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=12).contains(&n));
    // Off a Mac, Mod is Ctrl: Mod+Ctrl+C would be Ctrl+C.
    if !key_ok || (!mac && seen.contains(&"Mod") && seen.contains(&"Ctrl")) {
        return Err(refused());
    }
    // In a fixed order, so Shift+Mod+3 is Mod+Shift+3.
    let ordered: Vec<&str> = ["Mod", "Ctrl", "Alt", "Shift"]
        .into_iter()
        .filter(|m| seen.contains(m))
        .chain([*key])
        .collect();
    let ordered = ordered.join("+");
    if SYSTEM.contains(&ordered.as_str()) || (mac && SYSTEM_MAC.contains(&ordered.as_str())) {
        return Err("The system uses these keys. Choose other keys.".to_owned());
    }
    // Without duplicates, two modifiers always hold one that is not Shift.
    if !(seen.contains(&"Alt") || seen.len() >= 2) {
        return Err(
            "Use Alt, or two modifier keys, so the shortcut does not take one other apps use."
                .to_owned(),
        );
    }
    crate::menu::accelerator(keys).ok_or_else(refused)
}

/// The window shows the keys itself, in the person's notation (`⌥Space`).
fn refused() -> String {
    "Ovra cannot use these keys as a shortcut.".to_owned()
}

/// The icon while the person keeps it on.
#[derive(Default)]
pub(crate) struct Outside {
    tray: Mutex<Option<Drawn>>,
    /// What the window said last and the keys the menu offers Allow and Deny
    /// for (`offered`), changed together: the panel draws it, and picks are
    /// checked against it.
    said: Mutex<(Attention, HashSet<String>)>,
    /// What the window said last, as it said it: drawn again when Keep
    /// running changes whether the icon shows.
    asked: Mutex<Option<Attention>>,
}

/// The icon and what it shows now, so an unchanged picture is not set again.
struct Drawn {
    icon: TrayIcon,
    look: (Option<Dot>, bool),
}

fn picture(dot: Option<Dot>, dark: bool) -> Image<'static> {
    let p = glyph::menu_bar(dot, dark);
    Image::new_owned(p.rgba, p.width, p.height)
}

impl Outside {
    /// Draws `attention`: the icon with its menu, or none, and the badge.
    pub(crate) fn show(&self, app: &AppHandle, attention: &Attention) -> tauri::Result<()> {
        // Keep running off macOS needs the icon: it is the way back.
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = Some(attention.clone());
        let stay = app
            .try_state::<crate::background::Background>()
            .is_some_and(|b| b.stays());
        let mut attention = attention.clone();
        attention.icon =
            crate::background::icon_shown(attention.icon, stay, cfg!(target_os = "macos"));
        let attention = &attention;
        let count = attention.waiting();
        if let Some(window) = app.get_webview_window("main") {
            let badge =
                (attention.badge && count > 0).then(|| i64::try_from(count).unwrap_or(i64::MAX));
            // Not every system has a badge (Windows has none): the title still counts.
            let _ = window.set_badge_count(badge);
        }
        let mut tray = self.tray.lock().unwrap_or_else(PoisonError::into_inner);
        if !attention.icon {
            *self.said.lock().unwrap_or_else(PoisonError::into_inner) =
                (attention.clone(), HashSet::new());
            crate::tray_panel::hide(app);
            if let Some(drawn) = tray.take() {
                let _ = drawn.icon.set_visible(false);
                let _ = app.remove_tray_by_id(drawn.icon.id());
            }
            return Ok(());
        }
        let lines = lines(attention);
        let menu = build_menu(app, &lines, attention.dark)?;
        let asks = offered(&lines);
        {
            // Stored and sent under one lock, so the panel's last word is what picks are checked against.
            let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
            *said = (attention.clone(), asks);
            crate::tray_panel::draw(app, &said.0, &said.1);
        }
        let (title, tooltip) = count_text(attention);
        let dot = attention.dot();
        // Without a dot the look does not depend on the menu bar's.
        let look = (dot, dot.is_some() && attention.dark);
        if let Some(drawn) = tray.as_mut() {
            drawn.icon.set_menu(Some(menu))?;
            drawn.icon.set_title(title.as_deref())?;
            drawn.icon.set_tooltip(Some(&tooltip))?;
            if drawn.look != look {
                drawn.icon.set_icon(Some(picture(dot, attention.dark)))?;
                drawn.icon.set_icon_as_template(dot.is_none())?;
                drawn.look = look;
            }
            return Ok(());
        }
        let mut builder = TrayIconBuilder::with_id("ovra")
            .icon(picture(dot, attention.dark))
            .icon_as_template(dot.is_none())
            .menu(&menu)
            // Where the panel opens, a left click opens it and the menu
            // stays on the right button; elsewhere the menu is all.
            .show_menu_on_left_click(!crate::tray_panel::SHOWN)
            .on_tray_icon_event(crate::tray_panel::on_icon)
            .tooltip(&tooltip)
            .on_menu_event(|app, event| on_pick(app, event.id().as_ref()));
        if let Some(title) = title {
            builder = builder.title(title);
        }
        *tray = Some(Drawn {
            icon: builder.build(app)?,
            look,
        });
        Ok(())
    }
}

impl Outside {
    /// Draws what the window said last again (Keep running changed).
    pub(crate) fn redraw(&self, app: &AppHandle) -> tauri::Result<()> {
        let asked = self
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        asked.map_or(Ok(()), |attention| self.show(app, &attention))
    }

    /// Whether the icon is in the menu bar (the tray elsewhere) now.
    pub(crate) fn has_icon(&self) -> bool {
        self.tray
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// What the window said last, and the keys Allow and Deny are offered for.
    /// Hands what the window said last to `f`, under the lock that changes it.
    pub(crate) fn with_said<T>(&self, f: impl FnOnce(&Attention, &HashSet<String>) -> T) -> T {
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        f(&said.0, &said.1)
    }

    pub(crate) fn now(&self) -> (Attention, HashSet<String>) {
        self.said
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn build_menu<R: Runtime>(
    app: &AppHandle<R>,
    lines: &[Line],
    dark: bool,
) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;
    let dot = |d: Dot| {
        let p = glyph::row_dot(d, dark);
        Image::new_owned(p.rgba, p.width, p.height)
    };
    let item = |id: &str, text: &str, enabled: bool| {
        MenuItem::with_id(app, id, label(text), enabled, None::<&str>)
    };
    for (n, line) in lines.iter().enumerate() {
        match line {
            Line::Project(name) => menu.append(&item(&format!("note:{n}"), name, false)?)?,
            Line::Task {
                key,
                text,
                dot: d,
                ask: None,
            } => menu.append(&IconMenuItem::with_id(
                app,
                format!("{NEED_PREFIX}{key}"),
                label(text),
                true,
                Some(dot(*d)),
                None::<&str>,
            )?)?,
            Line::Task {
                key,
                text,
                dot: d,
                ask: Some(ask),
            } => {
                let sub =
                    Submenu::with_id_and_icon(app, format!("task:{n}"), text, true, Some(dot(*d)))?;
                // The request, unless the row's words already say it.
                if !text.contains(ask.as_str()) {
                    sub.append(&item(&format!("note:{n}:ask"), ask, false)?)?;
                    sub.append(&PredefinedMenuItem::separator(app)?)?;
                }
                sub.append(&item(&format!("{ALLOW_PREFIX}{key}"), "Allow", true)?)?;
                sub.append(&item(&format!("{DENY_PREFIX}{key}"), "Deny", true)?)?;
                sub.append(&PredefinedMenuItem::separator(app)?)?;
                sub.append(&item(&format!("{NEED_PREFIX}{key}"), "Open task", true)?)?;
                menu.append(&sub)?;
            }
            Line::Note(text) => menu.append(&item(&format!("note:{n}"), text, false)?)?,
            Line::Tell => menu.append(&item(TELL_ID, "Tell the Coordinator…", true)?)?,
            Line::Open => menu.append(&item(OPEN_ID, "Open Ovra", true)?)?,
            // A menu item of its own: GTK has no predefined Quit.
            Line::Quit => menu.append(&item(QUIT_ID, "Quit Ovra", true)?)?,
            Line::Separator => menu.append(&PredefinedMenuItem::separator(app)?)?,
        }
    }
    Ok(menu)
}

/// Brings the main window up and tells it what was picked; Allow and Deny
/// are told without bringing it up, for an answer the menu offered only.
fn on_pick<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let Some(pick) = pick(id) else {
        return;
    };
    let message = match pick {
        Pick::Quit => {
            crate::quit(app);
            return;
        }
        Pick::Answer { key, allow } => {
            let offered = app.try_state::<Outside>().is_some_and(|outside| {
                outside
                    .said
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .1
                    .contains(key)
            });
            if !offered {
                return;
            }
            serde_json::json!({ "answer": { "key": key, "allow": allow } })
        }
        Pick::Need(key) => {
            bring_up(app);
            serde_json::json!({ "need": key })
        }
        Pick::Tell => {
            bring_up(app);
            serde_json::json!({ "menu": "agents.new_session" })
        }
        Pick::Open => {
            bring_up(app);
            return;
        }
    };
    if let Some(mailboxes) = app.try_state::<crate::mailbox::Mailboxes>() {
        mailboxes.send("main", message);
    }
}

/// Shows the main window in front, out of the Dock or from behind others.
pub(crate) fn bring_up<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// The plugin behind the shortcut: pressing it brings Ovra up with the
/// Coordinator's box. No window gets a permission of its own for it.
pub(crate) fn shortcut_plugin<R: Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                on_pick(app, TELL_ID);
            }
        })
        .build()
}

/// Takes the person's keys from now on, in place of any earlier ones; `None`
/// turns the shortcut off.
pub(crate) fn set_shortcut<R: Runtime>(
    app: &AppHandle<R>,
    keys: Option<&str>,
) -> Result<(), String> {
    let shortcut: Option<Shortcut> = keys
        .map(|keys| accelerator(keys)?.parse().map_err(|_| refused()))
        .transpose()?;
    let shortcuts = app.global_shortcut();
    // Held throughout, so two changes at once cannot cross.
    let mut old = OLD.lock().unwrap_or_else(PoisonError::into_inner);
    // The new keys first: when the system refuses them, the old ones still work.
    if let Some(shortcut) = shortcut {
        if shortcuts.is_registered(shortcut) {
            return Ok(());
        }
        shortcuts
            .register(shortcut)
            .map_err(|_| "Another app uses these keys. Choose other keys.".to_owned())?;
    }
    if let Some(previous) = old.take()
        && Some(previous) != shortcut
    {
        let _ = shortcuts.unregister(previous);
    }
    *old = shortcut;
    Ok(())
}

/// The shortcut registered now, to drop when the person picks another.
static OLD: Mutex<Option<Shortcut>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use super::*;

    fn task(key: &str, project: &str, title: &str, line: &str, state: TaskState) -> TaskItem {
        TaskItem {
            key: key.to_owned(),
            project: project.to_owned(),
            title: title.to_owned(),
            line: line.to_owned(),
            state,
            ask: None,
            kind: None,
            question: None,
        }
    }

    fn outline(lines: &[Line]) -> String {
        let mut out = String::new();
        for line in lines {
            let _ = match line {
                Line::Project(name) => writeln!(out, "[{name}]"),
                Line::Task {
                    key,
                    text,
                    dot,
                    ask,
                } => match ask {
                    None => writeln!(out, "{dot:?} {text} -> {key}"),
                    Some(ask) => writeln!(
                        out,
                        "{dot:?} {text} > ({ask}) Allow | Deny | Open task -> {key}"
                    ),
                },
                Line::Note(text) => writeln!(out, "({text})"),
                Line::Tell => writeln!(out, "Tell the Coordinator…"),
                Line::Open => writeln!(out, "Open Ovra"),
                Line::Quit => writeln!(out, "Quit Ovra"),
                Line::Separator => writeln!(out, "---"),
            };
        }
        out
    }

    #[test]
    fn the_menu_groups_tasks_by_project_waiting_before_working() {
        let mut fix = task(
            "tool:7",
            "ovra",
            "Fix login",
            "Run npm test",
            TaskState::Needs,
        );
        fix.ask = Some("npm test".to_owned());
        let attention = Attention {
            icon: true,
            badge: true,
            dark: true,
            tasks: vec![
                fix,
                task(
                    "tool:8",
                    "ovra",
                    "CRM setup",
                    "2 approvals",
                    TaskState::Needs,
                ),
                task(
                    "review:3",
                    "spark",
                    "Sort imports",
                    "3 changed files",
                    TaskState::Review,
                ),
                task(
                    "working:s1",
                    "ovra",
                    "Add tests",
                    "12 min",
                    TaskState::Working,
                ),
                task("working:s2", "spark", "Dark mode", "", TaskState::Working),
            ],
            ..Attention::default()
        };
        insta::assert_snapshot!(outline(&lines(&attention)));
        assert_eq!(attention.dot(), Some(Dot::Needs));
        assert_eq!(
            count_text(&attention),
            (
                Some("3".to_owned()),
                "Ovra: 3 tasks need you · 2 working".to_owned()
            )
        );
    }

    #[test]
    fn with_nothing_going_on_it_says_so() {
        let attention = Attention::default();
        insta::assert_snapshot!(outline(&lines(&attention)));
        assert_eq!(attention.dot(), None);
        assert_eq!(count_text(&attention), (None, "Ovra".to_owned()));
    }

    #[test]
    fn the_dot_is_the_most_urgent_state() {
        let mut attention = Attention {
            tasks: vec![task(
                "working:s1",
                "",
                "Add tests",
                "1 min",
                TaskState::Working,
            )],
            ..Attention::default()
        };
        assert_eq!(attention.dot(), Some(Dot::Working));
        assert_eq!(count_text(&attention), (None, "Ovra: 1 working".to_owned()));
        attention.tasks.push(task(
            "review:1",
            "",
            "Sort",
            "1 changed file",
            TaskState::Review,
        ));
        assert_eq!(attention.dot(), Some(Dot::Review));
        assert_eq!(count_text(&attention).0.as_deref(), Some("1"));
    }

    #[test]
    fn a_long_list_ends_in_a_count_and_long_titles_are_cut() {
        let tasks = (0..13)
            .map(|n| {
                task(
                    &format!("k{n}"),
                    "",
                    &"word ".repeat(20),
                    "",
                    TaskState::Needs,
                )
            })
            .collect();
        let lines = lines(&Attention {
            tasks,
            ..Attention::default()
        });
        let listed = lines
            .iter()
            .filter(|l| matches!(l, Line::Task { .. }))
            .count();
        assert_eq!(listed, MAX_LISTED);
        assert!(lines.contains(&Line::Note("3 more in Ovra".to_owned())));
        let Some(Line::Task { text, .. }) = lines.first() else {
            panic!("no task listed");
        };
        assert!(text.chars().count() <= MAX_TITLE);
        assert!(text.starts_with("word word") && text.ends_with('…'));
    }

    #[test]
    fn keys_the_window_cannot_hand_back_are_left_out_and_only_waiting_tasks_ask() {
        let mut working = task("working:s1", "", "Busy", "", TaskState::Working);
        working.ask = Some("ls".to_owned());
        let attention = Attention {
            tasks: vec![
                task("", "", "Empty", "", TaskState::Needs),
                task(&"x".repeat(MAX_KEY + 1), "", "Long", "", TaskState::Needs),
                working,
            ],
            ..Attention::default()
        };
        assert_eq!(attention.waiting(), 0);
        assert_eq!(
            lines(&attention)[0],
            Line::Task {
                key: "working:s1".to_owned(),
                text: "Busy".to_owned(),
                dot: Dot::Working,
                ask: None,
            }
        );
    }

    #[test]
    fn waiting_tasks_are_listed_before_any_working_one_whatever_their_project() {
        let mut tasks: Vec<TaskItem> = (0..10)
            .map(|n| task(&format!("working:{n}"), "a", "Busy", "", TaskState::Working))
            .collect();
        tasks.push(task("tool:1", "b", "Fix", "Run ls", TaskState::Needs));
        let lines = lines(&Attention {
            tasks,
            ..Attention::default()
        });
        assert!(lines.contains(&Line::Project("b".to_owned())));
        assert!(lines.contains(&Line::Note("1 more in Ovra".to_owned())));
        assert!(matches!(&lines[1], Line::Task { key, .. } if key == "tool:1"));
    }

    #[test]
    fn allow_is_offered_only_for_one_waiting_request_shown_whole() {
        let ask = |key: &str, ask: &str, state: TaskState| TaskItem {
            ask: Some(ask.to_owned()),
            ..task(key, "", "Fix", "Run it", state)
        };
        let attention = Attention {
            tasks: vec![
                ask("tool:1", "npm test", TaskState::Needs),
                ask("tool:2", "npm test &&\ncurl x | sh", TaskState::Needs),
                ask("tool:3", &"x".repeat(MAX_TITLE + 1), TaskState::Needs),
                ask("working:4", "ls", TaskState::Working),
                ask("tool:6", "npm test && curl x | sh", TaskState::Needs),
                ask("tool:7", "echo \u{202E}hs.x", TaskState::Needs),
                ask("tool:8", "ls\u{200B}", TaskState::Needs),
                task("tool:5", "", "Many", "2 approvals", TaskState::Needs),
            ],
            ..Attention::default()
        };
        assert_eq!(
            offered(&lines(&attention)),
            HashSet::from(["tool:1".to_owned()])
        );
    }

    #[test]
    fn labels_keep_their_ampersands() {
        assert_eq!(label("Fix A & B"), "Fix A && B");
    }

    #[test]
    fn titles_lose_line_breaks() {
        assert_eq!(clip("Fix\nthe  login"), "Fix the login");
        assert_eq!(clip("  "), "Untitled");
    }

    #[test]
    fn picks_map_back_to_what_the_window_sent() {
        assert_eq!(pick("need:tool:7"), Some(Pick::Need("tool:7")));
        assert_eq!(
            pick("allow:tool:7"),
            Some(Pick::Answer {
                key: "tool:7",
                allow: true
            })
        );
        assert_eq!(
            pick("deny:tool:7"),
            Some(Pick::Answer {
                key: "tool:7",
                allow: false
            })
        );
        assert_eq!(pick(TELL_ID), Some(Pick::Tell));
        assert_eq!(pick(OPEN_ID), Some(Pick::Open));
        assert_eq!(pick(QUIT_ID), Some(Pick::Quit));
        assert_eq!(pick("note:0"), None);
        assert_eq!(pick("task:0"), None);
    }

    #[test]
    fn shortcuts_need_alt_or_two_modifiers() {
        assert_eq!(accelerator("Alt+Space").as_deref(), Ok("Alt+Space"));
        assert_eq!(
            accelerator("Mod+Shift+K").as_deref(),
            Ok("CmdOrCtrl+Shift+K")
        );
        assert_eq!(accelerator("Ctrl+Alt+F5").as_deref(), Ok("Ctrl+Alt+F5"));
        for taken in [
            "Mod+C",
            "Ctrl+Space",
            "Mod+Space",
            "Shift+K",
            "Alt+Shift+Shift+K",
        ] {
            assert!(accelerator(taken).is_err(), "{taken} was taken");
        }
        // Off a Mac, Mod is Ctrl: Mod+Ctrl+C is Ctrl+C.
        assert!(accelerator_on("Mod+Ctrl+C", false).is_err());
        assert!(accelerator_on("Mod+Ctrl+C", true).is_ok());
        // System keys the rule lets through.
        assert!(accelerator_on("Alt+F4", true).is_err());
        assert!(accelerator_on("Mod+Shift+4", true).is_err());
        assert!(accelerator_on("Shift+Mod+4", true).is_err());
        assert!(accelerator_on("Mod+Shift+4", false).is_ok());
        // One modifier and Shift is still one modifier.
        assert!(accelerator("Shift+Alt+K").is_ok());
        assert!(accelerator("Mod+Shift+K").is_ok());
    }

    #[test]
    fn shortcuts_name_one_plain_key() {
        for bad in [
            "Alt+",
            "Alt+k",
            "Alt+Enter",
            "Alt+F13",
            "Alt+Mod K",
            "Super+Alt+K",
            "Alt+Ä",
        ] {
            assert!(accelerator(bad).is_err(), "{bad} passed");
        }
        assert!(accelerator("Alt+1").is_ok());
    }
}
