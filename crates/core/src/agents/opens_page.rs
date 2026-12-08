//! A command that opens a page of the work in a browser outside Ovra
//! (`open page.html`, `xdg-open http://localhost:5173`): the person looks
//! at Ovra, so an agent with Ovra's tools shows it in their Preview with
//! `open_in_ui` instead (owner 2026-12-08: "show it in Preview" opened the
//! system browser). Ovra turns such a command back before it runs.

use super::prompts::parts;
use crate::protocol::agents::{ToolCall, ToolKind};

/// Programs that hand a file or link to the system's browser.
const OPENERS: [&str; 5] = ["open", "xdg-open", "gio", "start", "explorer"];

/// What to do instead, when `call` would open a page of the work in a
/// browser outside Ovra; `None` for anything else.
pub(super) fn opens_page(call: &ToolCall) -> Option<String> {
    if call.kind != ToolKind::Execute {
        return None;
    }
    let command = call.command.as_deref()?;
    parts(command)?
        .iter()
        .any(|(_, words)| part_opens(words))
        .then(|| {
            "Ovra did not run this: it opens the page in a browser outside Ovra, where the person \
             does not look. Show it in their Preview in Ovra with open_in_ui: `path` for an .html \
             file, `server_id` for a dev server (server_start); check a page yourself with \
             browser_open."
                .to_owned()
        })
}

fn part_opens(words: &[String]) -> bool {
    let mut words = words.iter().map(String::as_str);
    let Some(program) = words.next() else {
        return false;
    };
    let program = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let program = program.strip_suffix(".exe").unwrap_or(program);
    if !OPENERS.contains(&program) {
        return false;
    }
    let args: Vec<&str> = words.collect();
    // `gio copy a.html b.html` handles files; only `gio open` opens them.
    if program == "gio" && args.first() != Some(&"open") {
        return false;
    }
    if program == "open" && !opens_in_browser(&args) {
        return false;
    }
    args.into_iter().any(is_page)
}

/// Whether macOS `open` with `args` opens in a browser: not in an app named
/// with `-a` that is no browser, a text editor (`-e`, `-t`) or Finder (`-R`).
fn opens_in_browser(args: &[&str]) -> bool {
    const BROWSERS: [&str; 8] = [
        "safari", "chrome", "chromium", "firefox", "edge", "brave", "arc", "opera",
    ];
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match *arg {
            "-e" | "-t" | "-R" => return false,
            "-a" | "-b" => {
                let app = args
                    .next()
                    .map(|a| a.to_ascii_lowercase())
                    .unwrap_or_default();
                if !BROWSERS.iter().any(|b| app.contains(b)) {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

/// An `.html` file or a link to this computer's own servers.
fn is_page(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        let file = lower.strip_prefix("file://").unwrap_or(&lower);
        return file.ends_with(".html") || file.ends_with(".htm");
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(v6),
        None => host.split(':').next().unwrap_or(host),
    };
    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "::1") || host.ends_with(".localhost")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(command: &str) -> Option<String> {
        opens_page(&ToolCall {
            kind: ToolKind::Execute,
            command: Some(command.to_owned()),
            ..ToolCall::default()
        })
    }

    #[test]
    fn pages_and_local_servers_opened_in_a_browser_are_turned_back_to_preview() {
        for command in [
            "open slides/variant-1.html",
            "open -a 'Google Chrome' out/index.HTM",
            "cd site && npm run build && open dist/index.html",
            "xdg-open http://localhost:5173/",
            "/usr/bin/open http://127.0.0.1:8080/a?b",
            "open \"http://[::1]:3000\"",
            "start file:///C:/site/index.html",
            "gio open http://app.localhost:4000",
        ] {
            let why = run(command).unwrap_or_else(|| panic!("{command} runs"));
            assert!(why.contains("open_in_ui"), "{why}");
        }
    }

    #[test]
    fn other_opens_and_pages_read_any_other_way_run() {
        for command in [
            "open .",
            "open -a Xcode App.xcodeproj",
            "open https://example.com/page.html",
            "xdg-open https://docs.rs",
            "cat index.html",
            "curl http://localhost:5173/",
            "echo open index.html",
            "open -a 'Visual Studio Code' index.html",
            "open -R site/index.html",
            "open -e page.html",
            "gio copy a.html b.html",
        ] {
            assert_eq!(run(command), None, "{command}");
        }
    }
}
