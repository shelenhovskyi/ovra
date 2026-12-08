//! Commands that would wait for a person at a terminal: an agent's commands
//! have none, so Ovra turns them back before they run, with what to do
//! instead (`docs/specs/stuck-commands.md`, variant D).
//!
//! Only what is sure to wait: a command this reader does not follow, one
//! whose input comes from a pipe, or one that brings its own editor runs as
//! usual. `NO_PROMPTS_ENV` covers most of the rest at run time.

use crate::protocol::agents::{ToolCall, ToolKind};

/// Programs that open a full-screen editor or viewer and wait for keys.
const EDITORS: [&str; 11] = [
    "vi", "vim", "nvim", "view", "vimdiff", "nano", "pico", "emacs", "micro", "joe", "mcedit",
];

/// Commands whose only job is to open an editor on something.
const EDITS_IN_EDITOR: [(&str, &str); 3] = [
    ("crontab", "-e"),
    ("kubectl", "edit"),
    ("systemctl", "edit"),
];

/// Why `call` would wait for a person, as a note for the agent, or `None`
/// when it can run.
pub(crate) fn waits_for_input(call: &ToolCall) -> Option<String> {
    if call.kind != ToolKind::Execute {
        return None;
    }
    let command = call.command.as_deref()?;
    parts(command)?
        .iter()
        .find_map(|(piped, words)| part_waits(*piped, words))
        .map(|why| {
            format!(
                "Ovra did not run this: {why}. Commands here have no terminal, so nobody \
                 could answer and it would wait for ever. To type into a program, start it \
                 with the term_open tool."
            )
        })
}

/// Why one part waits. `piped`: its input comes from the part before.
fn part_waits(piped: bool, words: &[String]) -> Option<String> {
    // `GIT_EDITOR=... git rebase -i`, `env X=1 vim`: assignments first.
    let mut words = words.iter().map(String::as_str).peekable();
    let mut editor_set = false;
    while let Some(word) = words.next_if(|w| *w == "env" || is_assignment(w)) {
        editor_set |= ["GIT_EDITOR=", "GIT_SEQUENCE_EDITOR=", "EDITOR=", "VISUAL="]
            .iter()
            .any(|name| word.starts_with(name));
    }
    let program = words.next()?;
    let program = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let program = program.strip_suffix(".exe").unwrap_or(program);
    let args: Vec<&str> = words.collect();
    if EDITORS.contains(&program) {
        let batch = args.iter().any(|a| {
            matches!(
                *a,
                "-es" | "-Es" | "-e" | "-E" | "--batch" | "-batch" | "--headless"
            )
        });
        return (!batch && !piped).then(|| {
            format!(
                "{program} opens an editor and waits for keys; change files with your edit tools"
            )
        });
    }
    if editor_set {
        return None;
    }
    if program == "git" {
        return git_waits(piped, &args);
    }
    EDITS_IN_EDITOR
        .iter()
        .find(|(p, arg)| *p == program && args.first() == Some(arg))
        .map(|(p, arg)| format!("{p} {arg} opens an editor; change the file another way"))
}

/// Why a `git` call waits: an interactive mode, a tool that opens other
/// programs, or a commit or annotated tag without a message.
fn git_waits(piped: bool, args: &[&str]) -> Option<String> {
    // Global options before the subcommand: `-C dir`, `-c key=value`.
    let mut args = args.iter().copied();
    let sub = loop {
        match args.next()? {
            "-C" | "-c" | "--git-dir" | "--work-tree" => {
                args.next();
            }
            word if word.starts_with('-') => {}
            sub => break sub,
        }
    };
    let rest: Vec<&str> = args.collect();
    let has = |long: &[&str], short: &[char]| {
        rest.iter().any(|a| {
            long.iter()
                .any(|l| a == l || a.starts_with(&format!("{l}=")))
                || (a.starts_with('-')
                    && !a.starts_with("--")
                    && a.chars()
                        .skip(1)
                        .take_while(char::is_ascii_alphabetic)
                        .any(|c| short.contains(&c)))
        })
    };
    let patch = has(&["--patch", "--interactive"], &['p', 'i']);
    match sub {
        "add" | "checkout" | "reset" | "restore" | "stash" if patch && !piped => Some(format!(
            "git {sub} with --patch asks about each change; name the files or paths instead"
        )),
        "clean" if has(&["--interactive"], &['i']) && !piped => {
            Some("git clean -i asks before each file; use -n to list, then -f".to_owned())
        }
        "rebase" if has(&["--interactive"], &['i']) => Some(
            "git rebase -i has no editor here, so its list would run unchanged; run a plain \
             rebase, or put GIT_SEQUENCE_EDITOR='<command that rewrites the list>' before it"
                .to_owned(),
        ),
        "mergetool" | "difftool" => Some(format!(
            "git {sub} opens another program and waits; use git diff and edit the files"
        )),
        "config" if has(&["--edit"], &['e']) => Some(
            "git config --edit opens an editor; set values with git config <key> <value>"
                .to_owned(),
        ),
        "commit" if !has(&COMMIT_MESSAGE_LONG, &COMMIT_MESSAGE_SHORT) => Some(
            "git commit without a message opens an editor; pass -m \"message\", or --no-edit to \
             keep the prepared one"
                .to_owned(),
        ),
        "commit" if has(&["--patch", "--interactive"], &['p']) && !piped => {
            Some("git commit --patch asks about each change; git add the files first".to_owned())
        }
        "tag"
            if has(&["--annotate", "--sign"], &['a', 's'])
                && !has(&["--message", "--file"], &['m', 'F']) =>
        {
            Some(
                "an annotated git tag without a message opens an editor; pass -m \"message\""
                    .to_owned(),
            )
        }
        _ => None,
    }
}

/// Options that give `git commit` its message, or keep the one it has.
const COMMIT_MESSAGE_LONG: [&str; 8] = [
    "--message",
    "--file",
    "--reuse-message",
    "--reedit-message",
    "--no-edit",
    "--amend",
    "--fixup",
    "--allow-empty-message",
];
const COMMIT_MESSAGE_SHORT: [char; 4] = ['m', 'F', 'C', 'c'];

/// `NAME=value`, as a shell reads an assignment before a command.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// The command's parts (split at `;`, `&&`, `||`, `|`, `&` and new lines),
/// each with whether a pipe feeds it, as words with quotes taken off; or
/// `None` for what this reader does not follow (substitutions, here
/// documents, subshells, input from a file).
pub(super) fn parts(command: &str) -> Option<Vec<(bool, Vec<String>)>> {
    let mut parts = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut piped = false;
    let mut chars = command.chars().peekable();
    let end_word = |words: &mut Vec<String>, word: &mut String, started: &mut bool| {
        if *started {
            words.push(std::mem::take(word));
            *started = false;
        }
    };
    let end_part = |parts: &mut Vec<(bool, Vec<String>)>, words: &mut Vec<String>, piped: bool| {
        if !words.is_empty() {
            parts.push((piped, std::mem::take(words)));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => end_word(&mut words, &mut word, &mut started),
            '\n' | ';' | '&' => {
                chars.next_if_eq(&'&');
                end_word(&mut words, &mut word, &mut started);
                end_part(&mut parts, &mut words, piped);
                piped = false;
            }
            '|' => {
                let or = chars.next_if_eq(&'|').is_some();
                end_word(&mut words, &mut word, &mut started);
                end_part(&mut parts, &mut words, piped);
                piped = !or;
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => word.push(chars.next()?),
                        '$' | '`' => return None,
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                started = true;
                word.push(chars.next()?);
            }
            '$' | '`' | '<' | '(' | ')' | '{' | '}' => return None,
            '#' if !started => {
                // A comment runs to the end of the line.
                while chars.next_if(|c| *c != '\n').is_some() {}
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    end_word(&mut words, &mut word, &mut started);
    end_part(&mut parts, &mut words, piped);
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(command: &str) -> Option<String> {
        waits_for_input(&ToolCall {
            kind: ToolKind::Execute,
            command: Some(command.to_owned()),
            ..ToolCall::default()
        })
    }

    #[test]
    fn a_commit_without_a_message_is_turned_back_with_what_to_do() {
        let why = run("git add -A && git commit").expect("waits");
        assert!(why.contains("pass -m"), "{why}");
        assert!(run("cd app; git -C . commit -s").is_some());
        assert!(run("git tag -a v1").is_some());
    }

    #[test]
    fn a_commit_that_has_or_keeps_its_message_runs() {
        for command in [
            "git commit -m 'Fix it'",
            "git commit -am \"Fix it\"",
            "git commit -sm Fix",
            "git commit --message=Fix",
            "git commit -F msg.txt",
            "git commit --no-edit",
            "git commit --amend",
            "git commit -C HEAD",
            "git tag -a v1 -m 'Release'",
            "git tag v1",
            "GIT_EDITOR=true git commit",
            // Not followed: may well hold a message.
            "git commit -m \"$(cat msg)\"",
        ] {
            assert_eq!(run(command), None, "{command}");
        }
    }

    #[test]
    fn interactive_modes_and_editors_are_turned_back() {
        for command in [
            "git add -p",
            "git checkout --patch src",
            "git rebase -i HEAD~3",
            "git mergetool",
            "git config --edit",
            "vim src/main.rs",
            "/usr/bin/nano notes",
            "env TERM=xterm vi a",
            "crontab -e",
            "kubectl edit deploy/web",
            "git status # then vim",
        ] {
            if command.ends_with("then vim") {
                assert_eq!(run(command), None, "{command}");
            } else {
                assert!(run(command).is_some(), "{command}");
            }
        }
    }

    #[test]
    fn piped_answers_batch_editors_and_own_editors_run() {
        for command in [
            "printf 'y\\nn\\n' | git add -p",
            "vim -es -c 'wq' a",
            "emacs --batch -l x.el",
            "GIT_SEQUENCE_EDITOR='sed -i s/pick/squash/' git rebase -i HEAD~2",
            "git rebase main",
            "git add src",
            "git log -p",
            "cargo test",
            "echo vim",
        ] {
            assert_eq!(run(command), None, "{command}");
        }
    }

    #[test]
    fn only_commands_are_read() {
        let call = ToolCall {
            kind: ToolKind::Edit,
            command: Some("vim a".to_owned()),
            ..ToolCall::default()
        };
        assert_eq!(waits_for_input(&call), None);
    }
}
