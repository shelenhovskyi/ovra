//! System notifications from the app itself, where the system offers more
//! than the page's `Notification`: on macOS, through the User Notifications
//! framework, so the system asks the person once, a newer notification of a
//! task replaces its older one, and a single request for approval carries
//! Allow once and Deny. The window decides what to say and when
//! (`ui/src/notify/`); the app only shows it, takes it back and hands what
//! the person pressed back to the main window as `{"notice": …}`. The window
//! answers the request itself, through the core, and only with a plain allow
//! or deny: a notification never adds a rule. Elsewhere this says
//! `unsupported` and the window uses the page's `Notification`.

// Showing, checking and pressing are macOS-only for now; elsewhere only the types are used.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

#[cfg(target_os = "macos")]
mod mac;

/// The longest tag or request id the window may hand over; real ones are far shorter.
const MAX_ID: usize = 200;
/// How long a title may be, in characters.
const MAX_TITLE: usize = 120;
/// How long a body may be, in characters.
const MAX_BODY: usize = 300;

/// What the window asks of the app's notifications.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum NoticeCall {
    /// Whether the person allows them: `granted`, `denied`, `default` (not asked yet) or `unsupported`.
    Permission,
    /// Asks the person, once: the system shows its own question.
    Request,
    Show(Notice),
    /// Takes back the notification shown with this tag, if it is still there.
    Close {
        tag: String,
    },
    /// Opens Ovra's page in the system's notification settings: where the
    /// person allows them after saying no, or after an older build was refused.
    Settings,
}

/// One notification. A later one with the same tag replaces it.
#[derive(Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct Notice {
    pub(crate) tag: String,
    pub(crate) title: String,
    pub(crate) body: String,
    /// Notifications with the same thread are grouped: one per task.
    #[serde(default)]
    pub(crate) thread: Option<String>,
    /// The one request for approval it is about: it then offers Allow once and Deny.
    #[serde(default)]
    pub(crate) ask: Option<String>,
}

/// What the person did with a notification, as the window hears it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Pressed {
    pub(crate) tag: String,
    /// The request it offered to answer, if any.
    pub(crate) ask: Option<String>,
    pub(crate) action: Action,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action {
    /// The notification itself: the window opens what it is about.
    Open,
    Allow,
    Deny,
}

/// The identifiers of the two buttons, as the system hands them back.
pub(crate) const ALLOW_ID: &str = "ovra.allow";
pub(crate) const DENY_ID: &str = "ovra.deny";
/// Between a notification's tag and its request in the system's identifier.
const SEP: char = '\u{1f}';

impl Notice {
    /// The notice with its ids checked and its words cut to size; `None` if an id is unusable.
    pub(crate) fn checked(self) -> Option<Self> {
        if !usable(&self.tag) || self.thread.as_deref().is_some_and(|t| !usable(t)) {
            return None;
        }
        if self.ask.as_deref().is_some_and(|a| !usable(a)) {
            return None;
        }
        Some(Self {
            title: clip(&self.title, MAX_TITLE),
            body: clip(&self.body, MAX_BODY),
            ..self
        })
    }

    /// The system's identifier: the tag, and the request, so a press on an older
    /// notification never answers a newer request.
    pub(crate) fn identifier(&self) -> String {
        match &self.ask {
            Some(ask) => format!("{}{SEP}{ask}", self.tag),
            None => self.tag.clone(),
        }
    }
}

fn usable(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID && !id.contains(SEP) && !id.chars().any(char::is_control)
}

fn clip(text: &str, max: usize) -> String {
    // A line break stays: a request's notification puts what it runs on a line of its own.
    let text: String = text
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    if text.chars().count() <= max {
        return text;
    }
    let mut cut: String = text.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

/// What a press means: `None` for a dismissal or an identifier the app did not make.
pub(crate) fn pressed(identifier: &str, action: &str) -> Option<Pressed> {
    let (tag, ask) = match identifier.split_once(SEP) {
        Some((tag, ask)) => (tag, Some(ask.to_owned())),
        None => (identifier, None),
    };
    if !usable(tag) {
        return None;
    }
    let action = match action {
        ALLOW_ID => Action::Allow,
        DENY_ID => Action::Deny,
        "com.apple.UNNotificationDefaultActionIdentifier" => Action::Open,
        _ => return None,
    };
    // A button without a request to answer is not one the app made.
    if action != Action::Open && ask.is_none() {
        return None;
    }
    Some(Pressed {
        tag: tag.to_owned(),
        ask,
        action,
    })
}

/// Tells the main window, bringing it up first when the notification itself was pressed.
pub(crate) fn hand_over<R: Runtime>(app: &AppHandle<R>, pressed: &Pressed) {
    if pressed.action == Action::Open
        && let Some(window) = app.get_webview_window("main")
    {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    if let Some(mailboxes) = app.try_state::<crate::mailbox::Mailboxes>() {
        mailboxes.send("main", serde_json::json!({ "notice": pressed }));
    }
}

/// Sets the notifications up at launch: on macOS the buttons, and who hears presses.
pub(crate) fn setup<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    mac::setup(app.clone());
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// Runs one call from the window; the answer is the permission for `Permission` and `Request`.
pub(crate) async fn run(call: NoticeCall) -> Result<Option<&'static str>, String> {
    #[cfg(target_os = "macos")]
    {
        mac::run(call).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(match call {
            NoticeCall::Permission | NoticeCall::Request => Some("unsupported"),
            NoticeCall::Show(_) | NoticeCall::Close { .. } | NoticeCall::Settings => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(tag: &str, ask: Option<&str>) -> Notice {
        Notice {
            tag: tag.to_owned(),
            title: "Fix login".to_owned(),
            body: "Wants to run npm test".to_owned(),
            thread: Some("s1".to_owned()),
            ask: ask.map(str::to_owned),
        }
    }

    #[test]
    fn the_window_says_what_to_do_in_json() {
        let call: NoticeCall = serde_json::from_str(
            r#"{"kind":"show","tag":"need:s1","title":"T","body":"B","ask":"p1"}"#,
        )
        .expect("show");
        assert_eq!(
            call,
            NoticeCall::Show(Notice {
                tag: "need:s1".to_owned(),
                title: "T".to_owned(),
                body: "B".to_owned(),
                thread: None,
                ask: Some("p1".to_owned()),
            })
        );
        let settings: NoticeCall =
            serde_json::from_str(r#"{"kind":"settings"}"#).expect("settings");
        assert_eq!(settings, NoticeCall::Settings);
        let close: NoticeCall =
            serde_json::from_str(r#"{"kind":"close","tag":"need:s1"}"#).expect("close");
        assert_eq!(
            close,
            NoticeCall::Close {
                tag: "need:s1".to_owned()
            }
        );
    }

    #[test]
    fn unusable_ids_are_refused_and_words_cut() {
        assert!(notice("", None).checked().is_none());
        assert!(notice(&"x".repeat(MAX_ID + 1), None).checked().is_none());
        assert!(notice("a\u{1f}b", None).checked().is_none());
        assert!(notice("t", Some("p\n1")).checked().is_none());
        let mut long = notice("t", None);
        let mut lines = notice("t", None);
        lines.body = "Wants to run a command:\n\u{7}npm test".to_owned();
        assert_eq!(
            lines.checked().expect("usable").body,
            "Wants to run a command:\nnpm test"
        );
        long.body = "word ".repeat(100);
        let long = long.checked().expect("usable");
        assert_eq!(long.body.chars().count(), MAX_BODY);
        assert!(long.body.ends_with('…'));
    }

    #[test]
    fn a_press_names_its_own_request_only() {
        let shown = notice("need:s1", Some("p7")).checked().expect("usable");
        let id = shown.identifier();
        assert_eq!(
            pressed(&id, ALLOW_ID),
            Some(Pressed {
                tag: "need:s1".to_owned(),
                ask: Some("p7".to_owned()),
                action: Action::Allow
            })
        );
        assert_eq!(
            pressed(&id, "com.apple.UNNotificationDefaultActionIdentifier").map(|p| p.action),
            Some(Action::Open)
        );
        // Dismissed, or a button on a notification that offered none.
        assert_eq!(
            pressed(&id, "com.apple.UNNotificationDismissActionIdentifier"),
            None
        );
        assert_eq!(pressed("need:s1", DENY_ID), None);
    }

    #[test]
    fn elsewhere_the_window_uses_the_page() {
        if cfg!(target_os = "macos") {
            return;
        }
        let answer = tauri::async_runtime::block_on(run(NoticeCall::Permission));
        assert_eq!(answer, Ok(Some("unsupported")));
    }
}
