//! System notifications from the app itself, where the system offers more
//! than the page's `Notification`: on macOS, through the User Notifications
//! framework, so the system asks the person once, a newer notification of a
//! task replaces its older one, and a notification about one request or
//! question carries its buttons (Allow once and Deny, a question's options)
//! and, for a question, a Reply field. The window decides what to say and when
//! (`ui/src/notify/`); the app only shows it, takes it back and hands what
//! the person pressed back to the main window as `{"notice": …}`. The window
//! answers the request itself, through the core, and only with a plain allow
//! or deny or an answer in words: a notification never adds a rule. Elsewhere this says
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
/// The most buttons a notification carries: macOS shows about four.
const MAX_BUTTONS: usize = 4;
/// How long a button's label may be, in characters.
const MAX_LABEL: usize = 40;
/// How long a reply typed in a notification may be, in characters.
const MAX_REPLY: usize = 4000;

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
    /// The one request or question it is about: its buttons and reply answer it.
    #[serde(default)]
    pub(crate) ask: Option<String>,
    /// The buttons, in order; only with `ask`.
    #[serde(default)]
    pub(crate) buttons: Vec<Button>,
    /// Offers a Reply field; only with `ask`.
    #[serde(default)]
    pub(crate) reply: bool,
}

/// One button of a notification.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
pub(crate) struct Button {
    pub(crate) label: String,
    /// Says no (Deny): shown in red.
    #[serde(default)]
    pub(crate) destructive: bool,
}

/// What the person did with a notification, as the window hears it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Pressed {
    pub(crate) tag: String,
    /// The request it offered to answer, if any.
    pub(crate) ask: Option<String>,
    #[serde(flatten)]
    pub(crate) action: Action,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Action {
    /// The notification itself: the window opens what it is about.
    Open,
    /// The button at this place in the notice's `buttons`.
    Button { button: usize },
    /// Words typed in the Reply field.
    Reply { text: String },
}

/// The identifier of the button at a place: `ovra.button.<n>`.
pub(crate) const BUTTON_ID: &str = "ovra.button.";
/// The identifier of the Reply field.
pub(crate) const REPLY_ID: &str = "ovra.reply";
/// The system's identifier for a press on the notification itself.
pub(crate) const OPEN_ID: &str = "com.apple.UNNotificationDefaultActionIdentifier";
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
        let answers = self.ask.is_some();
        let buttons: Vec<Button> = if answers {
            self.buttons
                .into_iter()
                .take(MAX_BUTTONS)
                .map(|b| Button {
                    label: clip(&b.label.replace('\n', " "), MAX_LABEL),
                    ..b
                })
                .collect()
        } else {
            Vec::new()
        };
        // A press names a button by its place: one that would show empty
        // drops them all rather than shift the others to its place.
        let buttons = if buttons.iter().any(|b| b.label.trim().is_empty()) {
            Vec::new()
        } else {
            buttons
        };
        Some(Self {
            title: clip(&self.title, MAX_TITLE),
            body: clip(&self.body, MAX_BODY),
            buttons,
            reply: answers && self.reply,
            ..self
        })
    }

    /// The system's category for its buttons and reply, `None` when it has neither: one per
    /// set of buttons, so two notifications with the same buttons share it.
    pub(crate) fn category(&self) -> Option<String> {
        if self.buttons.is_empty() && !self.reply {
            return None;
        }
        let mut id = String::from("ovra.ask");
        for button in &self.buttons {
            id.push(SEP);
            id.push(if button.destructive { '-' } else { '+' });
            id.push_str(&button.label);
        }
        if self.reply {
            id.push(SEP);
            id.push_str(REPLY_ID);
        }
        Some(id)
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

/// What a press means: `None` for a dismissal or an identifier the app did
/// not make. `text` is what was typed, for the Reply field.
pub(crate) fn pressed(identifier: &str, action: &str, text: Option<String>) -> Option<Pressed> {
    let (tag, ask) = match identifier.split_once(SEP) {
        Some((tag, ask)) => (tag, Some(ask.to_owned())),
        None => (identifier, None),
    };
    if !usable(tag) {
        return None;
    }
    let action = if action == OPEN_ID {
        Action::Open
    } else if action == REPLY_ID {
        let text: String = text?.trim().chars().take(MAX_REPLY).collect();
        if text.is_empty() {
            return None;
        }
        Action::Reply { text }
    } else {
        let button = action.strip_prefix(BUTTON_ID)?.parse().ok()?;
        if button >= MAX_BUTTONS {
            return None;
        }
        Action::Button { button }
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
            buttons: vec![
                Button {
                    label: "Allow once".to_owned(),
                    destructive: false,
                },
                Button {
                    label: "Deny".to_owned(),
                    destructive: true,
                },
            ],
            reply: false,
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
                buttons: Vec::new(),
                reply: false,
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
            pressed(&id, "ovra.button.1", None),
            Some(Pressed {
                tag: "need:s1".to_owned(),
                ask: Some("p7".to_owned()),
                action: Action::Button { button: 1 }
            })
        );
        assert_eq!(
            pressed(&id, OPEN_ID, None).map(|p| p.action),
            Some(Action::Open)
        );
        assert_eq!(
            pressed(&id, REPLY_ID, Some("  Postgres \n".to_owned())).map(|p| p.action),
            Some(Action::Reply {
                text: "Postgres".to_owned()
            })
        );
        // Dismissed, an empty reply, a button the app never makes, or a button
        // on a notification that offered none.
        assert_eq!(
            pressed(&id, "com.apple.UNNotificationDismissActionIdentifier", None),
            None
        );
        assert_eq!(pressed(&id, REPLY_ID, Some(" ".to_owned())), None);
        assert_eq!(pressed(&id, "ovra.button.4", None), None);
        assert_eq!(pressed(&id, "ovra.button.x", None), None);
        assert_eq!(pressed("need:s1", "ovra.button.0", None), None);
    }

    #[test]
    fn the_buttons_come_in_order_and_name_their_category() {
        let shown = notice("need:s1", Some("p7")).checked().expect("usable");
        assert_eq!(
            shown.category().as_deref(),
            Some("ovra.ask\u{1f}+Allow once\u{1f}-Deny")
        );
        // Without a request to answer: no buttons, no reply, no category.
        let mut bare = notice("need:s1", None);
        bare.reply = true;
        let bare = bare.checked().expect("usable");
        assert_eq!(
            (bare.buttons.len(), bare.reply, bare.category()),
            (0, false, None)
        );
        // At most four, on one line each.
        let mut many = notice("need:s1", Some("q1"));
        many.reply = true;
        many.buttons = (0..6)
            .map(|n| Button {
                label: format!("Option\n{n}"),
                destructive: false,
            })
            .collect();
        let many = many.checked().expect("usable");
        assert_eq!(many.buttons.len(), MAX_BUTTONS);
        assert_eq!(many.buttons[0].label, "Option 0");
        assert!(many.category().is_some_and(|c| c.ends_with(REPLY_ID)));
        // A label that shows empty would shift the others: none are offered.
        let mut blank = notice("need:s1", Some("q1"));
        blank.buttons[0].label = "\u{1}".to_owned();
        assert!(blank.checked().expect("usable").buttons.is_empty());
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
