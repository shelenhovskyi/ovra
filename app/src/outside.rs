//! Ovra outside its window: the menu-bar icon (the tray elsewhere), the Dock
//! badge and the shortcut that brings Ovra up from any app. The window says
//! what waits for the person (`ovra_attention`) and which keys the person
//! chose (`ovra_global_shortcut`); the app only draws that and hands picks
//! back to the window: a need's key as `{"need": key}`, "Tell the
//! Coordinator" as the menu command `agents.new_session`.

use std::sync::{Mutex, PoisonError};

use serde::Deserialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// How many waiting things the icon's menu lists; the rest are one line.
const MAX_LISTED: usize = 8;
/// How long a listed title may be, in characters.
const MAX_TITLE: usize = 60;
/// The longest key the window may hand over; real keys are far shorter.
const MAX_KEY: usize = 200;

/// One thing that waits for the person, as the window lists it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct NeedItem {
    /// The window's key for it (`Need.key`), handed back when it is picked.
    pub(crate) key: String,
    /// The task's title and what waits, in one line.
    pub(crate) title: String,
}

/// What the window says about the person's work.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub(crate) struct Attention {
    /// Whether the person turned the menu-bar icon on (Settings > General).
    pub(crate) icon: bool,
    /// Whether the Dock (or taskbar) badge counts what waits.
    pub(crate) badge: bool,
    /// How many agents are working now.
    pub(crate) working: u32,
    /// Everything that waits, in the window's order.
    pub(crate) needs: Vec<NeedItem>,
}

/// One line of the icon's menu.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Line {
    /// Opens what waits; the id is `need:` and its key.
    Need {
        id: String,
        title: String,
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

/// The icon's menu for `attention`.
pub(crate) fn lines(attention: &Attention) -> Vec<Line> {
    let mut out = Vec::new();
    let needs: Vec<&NeedItem> = attention
        .needs
        .iter()
        .filter(|n| !n.key.is_empty() && n.key.len() <= MAX_KEY)
        .collect();
    if needs.is_empty() {
        out.push(Line::Note("Nothing needs you".to_owned()));
    } else {
        for need in needs.iter().take(MAX_LISTED) {
            out.push(Line::Need {
                id: format!("{NEED_PREFIX}{}", need.key),
                title: clip(&need.title),
            });
        }
        if needs.len() > MAX_LISTED {
            out.push(Line::Note(format!(
                "{} more in Ovra",
                needs.len() - MAX_LISTED
            )));
        }
    }
    out.push(Line::Separator);
    match attention.working {
        0 => {}
        1 => out.push(Line::Note("1 agent working".to_owned())),
        n => out.push(Line::Note(format!("{n} agents working"))),
    }
    out.push(Line::Tell);
    out.push(Line::Open);
    out.push(Line::Separator);
    out.push(Line::Quit);
    out
}

/// What the icon shows beside itself (macOS) and as its tooltip.
pub(crate) fn count_text(count: usize) -> (Option<String>, String) {
    match count {
        0 => (None, "Ovra".to_owned()),
        1 => (Some("1".to_owned()), "Ovra: 1 thing needs you".to_owned()),
        n => (Some(n.to_string()), format!("Ovra: {n} things need you")),
    }
}

/// `title` on one line, at most `MAX_TITLE` characters.
fn clip(title: &str) -> String {
    let one: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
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
    Tell,
    Open,
    Quit,
}

pub(crate) fn pick(id: &str) -> Option<Pick<'_>> {
    match id {
        TELL_ID => Some(Pick::Tell),
        OPEN_ID => Some(Pick::Open),
        QUIT_ID => Some(Pick::Quit),
        _ => id.strip_prefix(NEED_PREFIX).map(Pick::Need),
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
    tray: Mutex<Option<TrayIcon>>,
}

/// The menu-bar icon's own picture: a template image macOS tints for the
/// menu bar; other systems show it as it is.
const TRAY_ICON: &[u8] = include_bytes!("../icons/tray.png");

impl Outside {
    /// Draws `attention`: the icon with its menu, or none, and the badge.
    pub(crate) fn show(&self, app: &AppHandle, attention: &Attention) -> tauri::Result<()> {
        let count = attention
            .needs
            .iter()
            .filter(|n| !n.key.is_empty() && n.key.len() <= MAX_KEY)
            .count();
        if let Some(window) = app.get_webview_window("main") {
            let badge =
                (attention.badge && count > 0).then(|| i64::try_from(count).unwrap_or(i64::MAX));
            // Not every system has a badge (Windows has none): the title still counts.
            let _ = window.set_badge_count(badge);
        }
        let mut tray = self.tray.lock().unwrap_or_else(PoisonError::into_inner);
        if !attention.icon {
            if let Some(icon) = tray.take() {
                let _ = icon.set_visible(false);
                let _ = app.remove_tray_by_id(icon.id());
            }
            return Ok(());
        }
        let menu = build_menu(app, &lines(attention))?;
        let (title, tooltip) = count_text(count);
        if let Some(icon) = tray.as_ref() {
            icon.set_menu(Some(menu))?;
            icon.set_title(title.as_deref())?;
            icon.set_tooltip(Some(&tooltip))?;
            return Ok(());
        }
        let mut builder = TrayIconBuilder::with_id("ovra")
            .icon(tauri::image::Image::from_bytes(TRAY_ICON)?)
            .icon_as_template(true)
            .menu(&menu)
            .tooltip(&tooltip)
            .on_menu_event(|app, event| on_pick(app, event.id().as_ref()));
        if let Some(title) = title {
            builder = builder.title(title);
        }
        *tray = Some(builder.build(app)?);
        Ok(())
    }
}

fn build_menu<R: Runtime>(app: &AppHandle<R>, lines: &[Line]) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;
    for (n, line) in lines.iter().enumerate() {
        match line {
            Line::Need { id, title } => {
                menu.append(&MenuItem::with_id(app, id, title, true, None::<&str>)?)?;
            }
            Line::Note(text) => {
                menu.append(&MenuItem::with_id(
                    app,
                    format!("note:{n}"),
                    text,
                    false,
                    None::<&str>,
                )?)?;
            }
            Line::Tell => menu.append(&MenuItem::with_id(
                app,
                TELL_ID,
                "Tell the Coordinator…",
                true,
                None::<&str>,
            )?)?,
            Line::Open => {
                menu.append(&MenuItem::with_id(
                    app,
                    OPEN_ID,
                    "Open Ovra",
                    true,
                    None::<&str>,
                )?)?;
            }
            // A menu item of its own: GTK has no predefined Quit.
            Line::Quit => {
                menu.append(&MenuItem::with_id(
                    app,
                    QUIT_ID,
                    "Quit Ovra",
                    true,
                    None::<&str>,
                )?)?;
            }
            Line::Separator => menu.append(&PredefinedMenuItem::separator(app)?)?,
        }
    }
    Ok(menu)
}

/// Brings the main window up and tells it what was picked.
fn on_pick<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let Some(pick) = pick(id) else {
        return;
    };
    if pick == Pick::Quit {
        app.exit(0);
        return;
    }
    bring_up(app);
    let message = match pick {
        Pick::Need(key) => serde_json::json!({ "need": key }),
        Pick::Tell => serde_json::json!({ "menu": "agents.new_session" }),
        Pick::Open | Pick::Quit => return,
    };
    if let Some(mailboxes) = app.try_state::<crate::mailbox::Mailboxes>() {
        mailboxes.send("main", message);
    }
}

/// Shows the main window in front, out of the Dock or from behind others.
fn bring_up<R: Runtime>(app: &AppHandle<R>) {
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

    fn need(key: &str, title: &str) -> NeedItem {
        NeedItem {
            key: key.to_owned(),
            title: title.to_owned(),
        }
    }

    fn outline(lines: &[Line]) -> String {
        let mut out = String::new();
        for line in lines {
            let _ = match line {
                Line::Need { id, title } => writeln!(out, "{title} -> {id}"),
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
    fn the_menu_lists_what_waits_then_the_agents_then_the_ways_in() {
        let attention = Attention {
            icon: true,
            badge: true,
            working: 2,
            needs: vec![
                need("tool:7", "Fix login · Wants to run npm test"),
                need("review:3", "Sort imports · 3 changed files"),
            ],
        };
        insta::assert_snapshot!(outline(&lines(&attention)));
    }

    #[test]
    fn with_nothing_waiting_it_says_so_and_skips_the_agents() {
        insta::assert_snapshot!(outline(&lines(&Attention::default())));
    }

    #[test]
    fn a_long_list_ends_in_a_count_and_long_titles_are_cut() {
        let needs = (0..11)
            .map(|n| need(&format!("k{n}"), &"word ".repeat(20)))
            .collect();
        let attention = Attention {
            working: 1,
            needs,
            ..Attention::default()
        };
        let lines = lines(&attention);
        let listed = lines
            .iter()
            .filter(|l| matches!(l, Line::Need { .. }))
            .count();
        assert_eq!(listed, MAX_LISTED);
        assert!(lines.contains(&Line::Note("3 more in Ovra".to_owned())));
        assert!(lines.contains(&Line::Note("1 agent working".to_owned())));
        let Some(Line::Need { title, .. }) = lines.first() else {
            panic!("no need listed");
        };
        assert!(title.chars().count() <= MAX_TITLE);
        assert!(title.starts_with("word word") && title.ends_with('…'));
    }

    #[test]
    fn keys_the_window_cannot_hand_back_are_left_out() {
        let attention = Attention {
            needs: vec![need("", "Empty"), need(&"x".repeat(MAX_KEY + 1), "Long")],
            ..Attention::default()
        };
        assert_eq!(
            lines(&attention)[0],
            Line::Note("Nothing needs you".to_owned())
        );
    }

    #[test]
    fn titles_lose_line_breaks() {
        assert_eq!(clip("Fix\nthe  login"), "Fix the login");
        assert_eq!(clip("  "), "Untitled");
    }

    #[test]
    fn the_count_shows_beside_the_icon_only_when_something_waits() {
        assert_eq!(count_text(0), (None, "Ovra".to_owned()));
        assert_eq!(count_text(1).0.as_deref(), Some("1"));
        assert_eq!(count_text(4).1, "Ovra: 4 things need you");
    }

    #[test]
    fn picks_map_back_to_what_the_window_sent() {
        assert_eq!(pick("need:tool:7"), Some(Pick::Need("tool:7")));
        assert_eq!(pick(TELL_ID), Some(Pick::Tell));
        assert_eq!(pick(OPEN_ID), Some(Pick::Open));
        assert_eq!(pick(QUIT_ID), Some(Pick::Quit));
        assert_eq!(pick("note:0"), None);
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
