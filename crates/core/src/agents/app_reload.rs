//! Flutter and React Native in an agent's terminal (`app_reload`,
//! `app_devtools`; `docs/specs/agent-terminals.md`): the keys `flutter run`
//! and Metro take, and the links they print, so the agent need not know
//! them. Built on the `term_*` terminals: the same owner and take-over rules.

use std::time::Duration;

use super::term_tools::answer;
use crate::Core;
use crate::protocol::terminals::TerminalId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::ToolCaller;

type Result<T> = std::result::Result<T, ProtocolError>;

/// How long a reload may take before the answer says it did not see it end.
const RELOAD_WAIT: Duration = Duration::from_secs(30);
/// How often a wait looks at the screen.
const POLL: Duration = Duration::from_millis(100);
/// Output after the end line (a summary, errors) gets this long to arrive.
const AFTER_END: Duration = Duration::from_millis(500);
/// Rows read back for markers and links.
const HISTORY: usize = 1_000;
/// Lines of the screen before a key press that mark where new output starts.
const ANCHOR: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum App {
    Flutter,
    ReactNative,
}

impl App {
    /// What the terminal runs, from the whole words of its command.
    fn of(command: &str) -> Option<Self> {
        let words: Vec<String> = command
            .split(|c: char| c.is_whitespace() || matches!(c, '/' | ';' | '&' | '|'))
            .map(str::to_lowercase)
            .collect();
        let has = |word: &str| words.iter().any(|w| w == word);
        if has("flutter") {
            Some(Self::Flutter)
        } else if has("expo") || has("react-native") || has("metro") {
            Some(Self::ReactNative)
        } else {
            None
        }
    }

    /// The key for a hot reload, or a full restart.
    fn key(self, full: bool) -> &'static str {
        match (self, full) {
            (Self::Flutter, false) => "r",
            (Self::Flutter, true) => "R",
            // Fast Refresh applies saved code by itself; `r` reloads all.
            (Self::ReactNative, _) => "r",
        }
    }

    /// Whether `line` ends a reload: `Some(true)` when it worked,
    /// `Some(false)` when it failed. Metro's "Reloading" and a `BUNDLE`
    /// progress bar start one, so they do not count.
    fn ends(self, line: &str) -> Option<bool> {
        let any = |words: &[&str]| words.iter().any(|w| line.contains(w));
        match self {
            Self::Flutter if any(&["Reloaded ", "Restarted application"]) => Some(true),
            Self::Flutter
                if any(&[
                    "Hot reload was rejected",
                    "Hot restart failed",
                    "Lost connection to device",
                ]) =>
            {
                Some(false)
            }
            Self::ReactNative if any(&["Bundling failed", "No apps connected"]) => Some(false),
            Self::ReactNative
                if any(&["Bundled"]) || (line.contains("BUNDLE") && any(&["100.0%", "done"])) =>
            {
                Some(true)
            }
            _ => None,
        }
    }

    /// Words of the lines that hold a debugger or DevTools link.
    fn links(self) -> &'static [&'static str] {
        match self {
            Self::Flutter => &["VM Service", "DevTools", "Debugger"],
            Self::ReactNative => &["Metro", "Waiting on", "DevTools", "debugger"],
        }
    }
}

/// How a reload went, as the screen showed it.
enum Outcome {
    Ended,
    Failed,
    Exited,
    Unseen,
}

impl Core {
    /// `app_reload`: a hot reload (or with `full`, a restart) of the app
    /// the caller's terminal runs, answered once its output says it ended.
    pub async fn app_reload(
        &self,
        caller: &ToolCaller,
        id: &TerminalId,
        full: bool,
    ) -> Result<String> {
        let terminal = self.typeable(caller, id, None)?;
        let app = App::of(&terminal.command).ok_or_else(not_an_app)?;
        let service = self.terminal_service();
        let before = service.screen(id, HISTORY)?.text;
        service.input(id, app.key(full))?;
        let deadline = tokio::time::Instant::now() + RELOAD_WAIT;
        let mut outcome = Outcome::Unseen;
        while tokio::time::Instant::now() < deadline {
            tokio::time::sleep(POLL).await;
            let screen = service.screen(id, HISTORY)?;
            if let Some(worked) = since(&before, &screen.text)
                .iter()
                .find_map(|line| app.ends(line))
            {
                outcome = if worked {
                    Outcome::Ended
                } else {
                    Outcome::Failed
                };
                break;
            }
            if !screen.running {
                outcome = Outcome::Exited;
                break;
            }
        }
        if matches!(outcome, Outcome::Ended | Outcome::Failed) {
            tokio::time::sleep(AFTER_END).await;
        }
        let screen = service.screen(id, 0)?;
        let done = match (outcome, app, full) {
            (Outcome::Unseen, _, _) => "Pressed it, but saw no end of it in 30 s",
            (Outcome::Exited, _, _) => "The app ended",
            (Outcome::Failed, _, _) => "The reload failed",
            (Outcome::Ended, App::Flutter, false) => "Hot reloaded",
            (Outcome::Ended, App::Flutter, true) => "Restarted",
            (Outcome::Ended, App::ReactNative, _) => "Reloaded",
        };
        Ok(answer(id, &screen, done))
    }

    /// `app_devtools`: the debugger and DevTools links the app in the
    /// caller's terminal printed, the latest of each kind.
    pub async fn app_devtools(&self, caller: &ToolCaller, id: &TerminalId) -> Result<String> {
        let terminal = self.own_terminal(caller, id)?;
        let app = App::of(&terminal.command).ok_or_else(not_an_app)?;
        let text = self.terminal_service().screen(id, HISTORY)?.text;
        let mut seen = Vec::new();
        let mut lines = Vec::new();
        for line in text.lines().rev().filter(|line| line.contains("http")) {
            let Some(word) = app.links().iter().find(|word| line.contains(*word)) else {
                continue;
            };
            if !seen.contains(word) {
                seen.push(word);
                lines.push(line.trim());
            }
        }
        if lines.is_empty() {
            return Ok("It printed no debugger or DevTools link yet.".to_owned());
        }
        lines.reverse();
        Ok(format!(
            "Its debugger and DevTools links:\n{}",
            crate::untrusted::untrusted("terminal", &lines.join("\n"))
        ))
    }
}

/// The lines of `now` that came after `before`. Both are the last rows of
/// one terminal, so `before`'s complete lines sit in `now` at the same
/// row or higher, as far up as the output since scrolled them; its last
/// line may since have grown. Without them in sight, all of `now` is new.
fn since<'a>(before: &str, now: &'a str) -> Vec<&'a str> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = now.lines().collect();
    let complete = &old[..old.len().saturating_sub(1)];
    let anchor = &complete[complete.len().saturating_sub(ANCHOR)..];
    let mut lines = if anchor.is_empty() {
        new[complete.len().min(new.len())..].to_vec()
    } else {
        let highest = complete.len() - anchor.len();
        match (0..=highest.min(new.len().saturating_sub(anchor.len())))
            .rev()
            .find(|&at| new.get(at..at + anchor.len()) == Some(anchor))
        {
            Some(at) => new[at + anchor.len()..].to_vec(),
            None => return new,
        }
    };
    // Only what was added to the old last line is new.
    if let (Some(last), Some(first)) = (old.last(), lines.first_mut()) {
        *first = first.strip_prefix(last).unwrap_or(first);
    }
    lines
}

fn not_an_app() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::BadRequest,
        "this terminal runs no Flutter or React Native app: start one with term_open \
         (flutter run, npx expo start, npx react-native start)",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_tells_the_app_and_its_keys() {
        assert_eq!(App::of("fvm flutter run -d ios"), Some(App::Flutter));
        assert_eq!(App::of("npx expo start"), Some(App::ReactNative));
        assert_eq!(
            App::of("./node_modules/.bin/react-native start"),
            Some(App::ReactNative)
        );
        assert_eq!(App::of("python3"), None);
        assert_eq!(App::of("export X=1; python3"), None);
        assert_eq!(App::Flutter.key(true), "R");
        assert_eq!(App::ReactNative.key(false), "r");
    }

    #[test]
    fn a_reload_ends_on_its_last_line_not_its_first() {
        assert_eq!(
            App::Flutter.ends("Reloaded 2 of 812 libraries in 410ms."),
            Some(true)
        );
        assert_eq!(App::Flutter.ends("Hot reload was rejected:"), Some(false));
        assert_eq!(App::Flutter.ends("Performing hot reload..."), None);
        assert_eq!(App::ReactNative.ends("\u{203a} Reloading apps"), None);
        assert_eq!(
            App::ReactNative.ends("ERROR  TypeError: x is undefined"),
            None
        );
        assert_eq!(
            App::ReactNative.ends("iOS Bundling failed 12ms"),
            Some(false)
        );
        let progress = "BUNDLE  ./index.js \u{2591}\u{2591} 10.0% (12/300)";
        assert_eq!(App::ReactNative.ends(progress), None);
        let done = "BUNDLE  ./index.js \u{2593}\u{2593} 100.0% (300/300), done.";
        assert_eq!(App::ReactNative.ends(done), Some(true));
        let bundled = "iOS Bundled 300ms index.js (812 modules)";
        assert_eq!(App::ReactNative.ends(bundled), Some(true));
    }

    #[test]
    fn only_lines_after_the_old_screen_are_new() {
        let before = "Reloaded 1 of 9 libraries\na\nb\nc\nd\ne\n> ";
        // Output since scrolled the top off; the old end line is not new.
        let now = "b\nc\nd\ne\n> r\nPerforming hot reload...";
        assert_eq!(since(before, now), ["r", "Performing hot reload..."]);
        // The same lines again further down are new, not the old ones.
        let again = "Reloaded 1 of 9 libraries\na\nb\nc\nd\ne\n> r\nb\nc\nd\ne";
        assert_eq!(since(before, again), ["r", "b", "c", "d", "e"]);
        // All of it scrolled away: everything is new.
        assert_eq!(since(before, "x\ny"), ["x", "y"]);
        assert_eq!(since("", "x"), ["x"]);
        // An end line the cursor sat after is old, what followed it new.
        assert_eq!(since("a\nReloaded 1", "a\nReloaded 1R"), ["R"]);
    }
}
