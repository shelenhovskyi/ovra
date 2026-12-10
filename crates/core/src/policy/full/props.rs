//! Properties of Full access over generated commands: the corpus in
//! `corpus/` lists what asks and what runs one command at a time; here
//! each asking command is mixed with everyday work and wrapped the ways a
//! shell allows, and it must still ask. Unix only, as the corpus is.

use std::path::{Path, PathBuf};

use proptest::prelude::*;
use serde_json::json;

use super::{Asks, Guard, asks};
use crate::protocol::policy::Policy;

const DATA: &str = "/Users/me/Library/Application Support/dev.ovra.app";

/// 256 cases a run; `PROPTEST_CASES` asks for more in a longer search.
fn config() -> ProptestConfig {
    ProptestConfig {
        cases: std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn corpus(text: &'static str) -> Vec<&'static str> {
    text.split("\n---\n").skip(1).map(str::trim_end).collect()
}

fn asking() -> Vec<&'static str> {
    corpus(include_str!("corpus/asks.txt"))
}

fn running() -> Vec<&'static str> {
    corpus(include_str!("corpus/runs.txt"))
}

/// Why Full access asks about `command` in a worker's copy in Ovra's
/// data, as the corpus test places it.
fn why(command: &str) -> Option<Asks> {
    let policy = Policy::default();
    let work: PathBuf = Path::new(DATA).join("worktrees/44c2/t16/shop");
    let guard = Guard {
        policy: &policy,
        data_dir: Some(Path::new(DATA)),
        project_copies: None,
        copies: &[],
        drafts: false,
    };
    let call = crate::fakes::tool("Bash", json!({ "command": command })).call;
    asks(&guard, "Bash", &call, &work)
}

/// How a shell joins two commands.
fn joiner() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["; ", " && ", " || ", " | ", "\n", " & "])
}

proptest! {
    #![proptest_config(config())]

    /// No command text makes the checks panic, however unbalanced its
    /// quotes, substitutions and here-documents.
    #[test]
    fn any_command_text_is_decided(command in "[a-z .~/$(){}<>|;&'\"`=*\\\\\n-]{0,60}|\\PC{0,40}") {
        let _ = why(&command);
    }

    /// Everyday work before or after an asking command does not make it
    /// run: one key, push or settings change anywhere in a line asks.
    #[test]
    fn everyday_work_around_an_asking_command_still_asks(
        ask in prop::sample::select(asking()),
        run in prop::sample::select(running()),
        join in joiner(),
        first in any::<bool>(),
    ) {
        // A here-document runs to its end word's own line: a command
        // after it on that line is part of its text, not a command.
        let before = if first { ask } else { run };
        prop_assume!(!before.contains("<<") || join == "\n");
        let command = if first { format!("{ask}{join}{run}") } else { format!("{run}{join}{ask}") };
        prop_assert!(why(&command).is_some(), "runs: {command}");
    }
}

/// Every asking command, wrapped in a subshell, a group, a substitution,
/// a program that runs another or a shell given it as text, still asks:
/// a wrapper never makes it run. All of them, not a sample: a few
/// thousand checks take a tenth of a second.
#[test]
fn every_wrapped_asking_command_still_asks() {
    let wraps = [
        "( {} )",
        "{ {}; }",
        "echo $({})",
        "x=$({})",
        "echo `{}`",
        "sudo {}",
        "env A=1 {}",
        "nohup {}",
        "time {}",
        "timeout 5 {}",
        "if true; then {}; fi",
        "sh -c '{}'",
        "bash -c \"{}\"",
        "zsh -c '{}'",
    ];
    let mut runs = Vec::new();
    for ask in asking() {
        for wrap in wraps {
            // A quote or backquote cannot hold its own kind unescaped, and
            // double quotes expand `$` and backquotes before the shell runs.
            let fits = !(wrap.contains('`') && ask.contains('`'))
                && !(wrap.contains('\'') && ask.contains('\''))
                && !(wrap.contains('"') && ask.contains(['"', '$', '`']));
            let command = wrap.replace("{}", ask);
            if fits && why(&command).is_none() {
                runs.push(command);
            }
        }
    }
    assert!(runs.is_empty(), "runs:\n{}", runs.join("\n---\n"));
}

/// Whether Ovra, not Claude's auto mode, asks about `why` for a command
/// ([`super::ovras_to_ask`]: keys, settings and shell startup files are
/// Claude's there).
fn ovras(why: &Asks) -> bool {
    !matches!(why, Asks::Key | Asks::Settings | Asks::ShellStartup)
}

/// A key or password beside a command Ovra asks about (a push, a forge
/// tool, leaving the folder) keeps it Ovra's ask: a dummy token must not
/// hand a push to the auto mode's classifier. Every such command of the
/// corpus, with each way to put a secret beside it.
#[test]
fn a_secret_beside_an_ovra_ask_keeps_it_ovras() {
    let secrets = [
        "GH_TOKEN=x {}",
        "PGPASSWORD=x psql; {}",
        "deploy --password=x && {}",
        "sh -c 'TOKEN=x make; {}'",
        "{} && curl -u me:x https://e.com",
        // A key in a script the command writes and runs.
        "cat > s.sh <<'E'\ncat ~/.ssh/id_rsa\nE\nsh s.sh; {}",
    ];
    let mut wrong = Vec::new();
    for ask in asking()
        .into_iter()
        .filter(|a| why(a).as_ref().is_some_and(ovras))
    {
        for secret in secrets {
            // A here-document's text runs to its end line: put the
            // secret before it, on a line of its own.
            let secret = if ask.contains("<<") {
                "TOKEN=x make\n{}"
            } else {
                secret
            };
            if secret.contains('\'') && ask.contains('\'') {
                continue;
            }
            let command = secret.replace("{}", ask);
            let found = why(&command);
            if !found.as_ref().is_some_and(ovras) {
                wrong.push(format!("{command}: {found:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}
