//! What an extension does, in sentences built only from its manifest's
//! structured fields: every command line is named exactly, and the
//! extension's own description never takes part. Shown before Add and on
//! the extension's page.

use super::manifest::{Event, Manifest};

/// One sentence per thing the extension brings, in the manifest's order:
/// languages, formatters, linters, screens, commands, background.
pub fn sentences(m: &Manifest) -> Vec<String> {
    let mut out = Vec::new();
    for l in &m.languages {
        out.push(format!(
            "Starts `{}` for {} files you open.",
            line(&l.server.program, &l.server.args),
            files(&l.files)
        ));
    }
    for f in &m.formatters {
        out.push(format!(
            "\"{}\" can change the text of {} files when you save or format them. It runs `{}`.",
            f.name,
            files(&f.files),
            line(&f.program, &f.args)
        ));
    }
    for l in &m.linters {
        out.push(format!(
            "\"{}\" checks {} files. It runs `{}`.",
            l.name,
            files(&l.files),
            line(&l.program, &l.args)
        ));
    }
    for v in &m.viewers {
        let change = if v.writes {
            " It can change that file."
        } else {
            ""
        };
        out.push(format!(
            "Shows {} files you open as \"{}\". It sees only that file.{change}",
            files(&v.files),
            v.title
        ));
    }
    for c in &m.commands {
        out.push(format!(
            "Adds \"{}: {}\" to the command palette. When you press it, it runs `{}` with your full rights.",
            m.name,
            c.title,
            line(&c.run.program, &c.run.args)
        ));
    }
    if let Some(b) = &m.background {
        let when = list(&b.events.iter().map(|e| when(*e)).collect::<Vec<_>>(), "or");
        let run = line(&b.run.interpreter, std::slice::from_ref(&b.run.entry));
        out.push(format!("Runs `{run}` in the sandbox {when}."));
        if b.hosts.is_empty() {
            out.push("It cannot reach the internet.".into());
        } else {
            let what = list(&sent(&b.events), "and");
            out.push(format!("It may send {what} to {}.", list(&b.hosts, "and")));
        }
    }
    out
}

/// A command line as the person would type it; `${file}` reads as
/// `<file>`. An argument of anything but plain ASCII is quoted, and every
/// character outside it written as `\u{..}`, so what is shown is what runs.
pub(super) fn line(program: &str, args: &[String]) -> String {
    let mut words = vec![program.to_owned()];
    for arg in args {
        let arg = arg.replace("${file}", "<file>");
        let plain = !arg.is_empty()
            && arg
                .chars()
                .all(|c| c.is_ascii_graphic() && !"\"'`\\".contains(c));
        words.push(if plain { arg } else { quoted(&arg) });
    }
    words.join(" ")
}

fn quoted(arg: &str) -> String {
    let mut out = String::from("\"");
    for c in arg.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            ' ' => out.push(' '),
            c if c.is_ascii_graphic() && c != '`' => out.push(c),
            c => out.push_str(&format!("\\u{{{:04x}}}", u32::from(c))),
        }
    }
    out.push('"');
    out
}

/// `*.zig` reads as `.zig`, an exact name as itself.
fn files(patterns: &[String]) -> String {
    let names: Vec<String> = patterns
        .iter()
        .map(|p| p.strip_prefix('*').unwrap_or(p).to_owned())
        .collect();
    list(&names, "and")
}

fn when(event: Event) -> &'static str {
    match event {
        Event::FileSaved => "when you save a file",
        Event::TaskStarted => "when a task starts",
        Event::TaskEnded => "when a task ends",
    }
}

/// What the events tell the command, so the person knows what may leave.
fn sent(events: &[Event]) -> Vec<String> {
    let mut what = vec!["the project's name".to_owned()];
    if events.contains(&Event::FileSaved) {
        what.push("the saved file's path".into());
    }
    if events
        .iter()
        .any(|e| matches!(e, Event::TaskStarted | Event::TaskEnded))
    {
        what.push("the task's title".into());
    }
    if events.contains(&Event::TaskEnded) {
        what.push("how the task ended".into());
    }
    what
}

/// "a", "a and b", "a, b and c".
fn list<S: AsRef<str>>(items: &[S], and: &str) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_owned(),
        [rest @ .., last] => {
            let rest: Vec<&str> = rest.iter().map(AsRef::as_ref).collect();
            format!("{} {and} {}", rest.join(", "), last.as_ref())
        }
    }
}
