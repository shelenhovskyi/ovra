//! What the person watching a page sees of an agent's step on it (Follow,
//! `docs/specs/watch-agent.md`): a short caption and where the step lands,
//! sent as `browser.acting` just before the step runs.

use super::lock;
use crate::Core;
use crate::protocol::browser::{BrowserEvent, MouseButton, PageId, Spot};
use crate::services::{Located, PageAction, ToolCaller};

/// The most characters of a name from the page a caption shows.
const NAME_CHARS: usize = 40;
/// The most characters of an address a caption shows.
const URL_CHARS: usize = 60;

/// Tells the person watching what the agent is about to do on `page`.
/// Finding the element costs a round trip to the browser, so only a page
/// the person watches gets it; the step runs either way.
pub(super) async fn announce(core: &Core, caller: &ToolCaller, page: &PageId, action: &PageAction) {
    let Some((verb, target)) = step(action) else {
        return;
    };
    let state = core.browser_state();
    let watched = lock(&state.state)
        .sessions
        .get(&caller.session)
        .is_some_and(|p| p.watched.contains(page));
    // Steps whose own act scrolls the element into view may scroll it
    // first. Choosing never scrolls and typing's focus only may, so
    // locating them must not: watching never changes what the page sees.
    let scroll = !matches!(action, PageAction::Type { .. } | PageAction::Select { .. });
    let found = match target {
        Some(target) if watched => state.browser.locate(page, target, scroll).await.ok(),
        _ => None,
    };
    core.emit(BrowserEvent::Acting {
        page: page.clone(),
        session: caller.session.clone(),
        caption: caption(&verb, action, found.as_ref()),
        at: found.map(|f| Spot { x: f.x, y: f.y }),
    });
}

/// The verb of a step the person sees, and the element it acts on; `None`
/// for steps that show nothing (waits, outlines, the viewport's size).
fn step(action: &PageAction) -> Option<(String, Option<&str>)> {
    Some(match action {
        PageAction::Navigate { url } => (format!("Opens {}", cut(short_url(url), URL_CHARS)), None),
        PageAction::Back => ("Goes back".into(), None),
        PageAction::Forward => ("Goes forward".into(), None),
        PageAction::Reload => ("Reloads the page".into(), None),
        PageAction::Click {
            target,
            button,
            double,
            ..
        } => {
            let verb = match (button, double) {
                (_, true) => "Double-clicks",
                (MouseButton::Right, _) => "Right-clicks",
                (MouseButton::Middle, _) => "Middle-clicks",
                (MouseButton::Left, _) => "Clicks",
            };
            (verb.into(), Some(target))
        }
        PageAction::Type { target, .. } => ("Types into".into(), Some(target)),
        PageAction::Press { key } => (format!("Presses {}", cut(key, NAME_CHARS)), None),
        PageAction::Hover { target } => ("Points at".into(), Some(target)),
        PageAction::Tap { target } => ("Taps".into(), Some(target)),
        PageAction::Scroll { target, .. } => ("Scrolls".into(), target.as_deref()),
        PageAction::Drag { from, .. } => ("Drags".into(), Some(from)),
        PageAction::Select { target, .. } => ("Chooses in".into(), Some(target)),
        PageAction::WaitFor { .. } | PageAction::Point { .. } | PageAction::Emulate(_) => {
            return None;
        }
    })
}

fn caption(verb: &str, action: &PageAction, found: Option<&Located>) -> String {
    let name = found.map(|f| one_line(&f.name)).filter(|n| !n.is_empty());
    match (name, action) {
        (Some(name), _) => format!("{verb} {}", cut(&name, NAME_CHARS)),
        // "Types into" needs a what.
        (None, PageAction::Type { .. }) => "Types".into(),
        (None, PageAction::Select { .. }) => "Chooses an option".into(),
        (None, PageAction::Hover { .. }) => "Points".into(),
        (None, PageAction::Drag { .. }) => "Drags an element".into(),
        (None, _) => verb.to_owned(),
    }
}

/// `host/path` of an address, without its scheme, credentials, query or
/// fragment.
fn short_url(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let rest = &rest[..end];
    let host_end = rest.find('/').unwrap_or(rest.len());
    let rest = rest[..host_end]
        .rfind('@')
        .map_or(rest, |at| &rest[at + 1..]);
    rest.trim_end_matches('/')
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max - 1).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(target: &str) -> PageAction {
        PageAction::Click {
            target: target.into(),
            button: MouseButton::Left,
            double: false,
            modifiers: 0,
        }
    }

    fn located(name: &str) -> Located {
        Located {
            x: 1,
            y: 2,
            name: name.into(),
        }
    }

    #[test]
    fn captions_name_the_element_on_one_short_line() {
        let said = |action: PageAction, found: Option<Located>| {
            let (verb, _) = step(&action).expect("a step that shows");
            caption(&verb, &action, found.as_ref())
        };
        assert_eq!(
            said(click("e1"), Some(located("Sign\n  in"))),
            "Clicks Sign in"
        );
        assert_eq!(said(click("e1"), None), "Clicks");
        let long = "a".repeat(80);
        assert_eq!(
            said(click("e1"), Some(located(&long))).chars().count(),
            "Clicks ".len() + NAME_CHARS
        );
        let typed = PageAction::Type {
            target: "e2".into(),
            text: "secret".into(),
            submit: false,
        };
        assert_eq!(
            said(typed.clone(), Some(located("Email"))),
            "Types into Email"
        );
        assert_eq!(said(typed, None), "Types");
        let open = PageAction::Navigate {
            url: "http://localhost:5173/login/?next=%2F#top".into(),
        };
        assert_eq!(said(open, None), "Opens localhost:5173/login");
        let secret = PageAction::Navigate {
            url: "https://user:token@example.com/a@b".into(),
        };
        assert_eq!(said(secret, None), "Opens example.com/a@b");
        assert_eq!(
            said(
                PageAction::Press {
                    key: "Enter".into()
                },
                None
            ),
            "Presses Enter"
        );
        assert!(
            step(&PageAction::Point {
                target: None,
                note: String::new()
            })
            .is_none()
        );
    }
}
