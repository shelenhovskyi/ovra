//! What an extension does, in sentences built only from its manifest's
//! structured fields: every command line is named exactly, and the
//! extension's own description never takes part. Shown before Add and on
//! the extension's page.

use super::manifest::{AgentTool, Event, Manifest, Use};

/// One sentence per thing the extension brings, in the manifest's order:
/// languages, formatters, linters, screens, commands, background, agent
/// tools and server, log sources, side tab.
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
        let when_all = list(&b.events.iter().map(|e| when(*e)).collect::<Vec<_>>(), "or");
        let run = line(&b.run.interpreter, std::slice::from_ref(&b.run.entry));
        out.push(format!("Runs `{run}` {when_all}."));
        // What a sandbox holds it to; without one, the switch that lets it
        // run says it can reach any site.
        if b.hosts.is_empty() {
            out.push("In the sandbox it reaches no site.".into());
        }
        for event in b.events.iter().filter(|_| !b.hosts.is_empty()) {
            out.push(format!(
                "Sends {} to {} {}.",
                list(sent(*event), "and"),
                list(&b.hosts, "and"),
                when(*event)
            ));
        }
    }
    for t in &m.agent_tools {
        let when = if t.only_reads() {
            "without asking"
        } else {
            "when the task's access allows it"
        };
        let what = match &t.run {
            Some(run) => format!(
                "runs `{}` in the task's folder",
                agent_line(&run.program, &run.args)
            ),
            None => format!("runs a Python script that {}", python_reach(t)),
        };
        out.push(format!(
            "Gives agents the tool \"{}\". It {what} {when}.",
            t.name
        ));
    }
    if let Some(server) = &m.agent_server {
        out.push(format!(
            "Gives agents the tools of the MCP server `{}`, which runs with the agent's rights.",
            agent_line(&server.program, &server.args)
        ));
    }
    for l in &m.log_sources {
        out.push(format!(
            "Adds \"{}\" to Logs. It runs `{}` in the project's folder when you start it.",
            l.name,
            line(&l.run.program, &l.run.args)
        ));
    }
    if let Some(tab) = &m.side_tab {
        out.push(format!(
            "Adds the side tab \"{}\". It sees no file.",
            tab.title
        ));
    }
    out
}

/// What a Python tool's script reaches, from its `uses`.
fn python_reach(t: &AgentTool) -> String {
    let reads: Vec<String> = t
        .uses
        .iter()
        .filter_map(|u| match u {
            Use::ReadFiles => Some("the task's files"),
            Use::Logs => Some("the task's log"),
            Use::Settings => Some("this extension's settings (agents see them)"),
            Use::Http => None,
        })
        .map(Into::into)
        .collect();
    let mut parts = Vec::new();
    if !reads.is_empty() {
        parts.push(format!("reads {}", list(&reads, "and")));
    }
    if t.uses.contains(&Use::Http) {
        let hosts = list(&t.hosts, "and");
        parts.push(if reads.is_empty() {
            format!("fetches pages from {hosts}")
        } else {
            format!("can send what it reads to {hosts}")
        });
    }
    if parts.is_empty() {
        "sees only what the agent passes it".into()
    } else {
        parts.join(" and ")
    }
}

/// An agent tool's or server's line: an input reads as `<name>`, the
/// extension's folder as `<extension>`.
pub(super) fn agent_line(program: &str, args: &[String]) -> String {
    let args: Vec<String> = args
        .iter()
        .map(|a| {
            let a = a.replace(super::EXT_PLACEHOLDER, "<extension>");
            match a.strip_prefix("${").and_then(|r| r.strip_suffix('}')) {
                Some(name) => format!("<{name}>"),
                None => a,
            }
        })
        .collect();
    line(program, &args)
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

/// What an event tells the command, so the person knows what may leave.
fn sent(event: Event) -> &'static [&'static str] {
    match event {
        Event::FileSaved => &["the project's name", "the saved file's path"],
        Event::TaskStarted => &["the project's name", "the task's title"],
        Event::TaskEnded => &["the project's name", "the task's title", "how it ended"],
    }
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
