//! `.ovra/worktree.json`: the steps that prepare a worker's new worktree
//! (`docs/specs/worktree-setup.md`), checked as the spec says. `.ovra` is
//! protected, so only the person changes it.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::Deserialize;

use crate::path::RelPath;

/// The paths of the copy the steps name as a program or an argument
/// (`sh .ovra/setup.sh`, `./scripts/setup`, `--require=./x.js`): what a
/// change of may make the setup do something else. Options without `=`
/// and the setup file itself are no paths; a word that names nothing in the
/// copy is left for whoever reads the paths.
pub(crate) fn named_paths(steps: &[SetupDef]) -> BTreeSet<RelPath> {
    let mut named = BTreeSet::new();
    for word in steps.iter().flat_map(|s| s.command.iter()) {
        let word = match word.strip_prefix('-') {
            Some(option) => match option.split_once('=') {
                Some((_, value)) => value,
                None => continue,
            },
            None => word.as_str(),
        };
        let word = word.strip_prefix("./").unwrap_or(word);
        if word.is_empty() || word == FILE {
            continue;
        }
        if let Ok(path) = RelPath::parse(word) {
            named.insert(path);
        }
    }
    named
}

/// Where a project defines its worktree setup.
pub(crate) const FILE: &str = ".ovra/worktree.json";

/// A step's time limit when the file gives none.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);

/// The longest a step may be given.
const MAX_TIMEOUT: Duration = Duration::from_secs(3600);

/// More steps than this in one file is a mistake, not a project.
const MAX_STEPS: usize = 32;

/// One step: a program and its arguments, run without a shell in the
/// worktree's root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SetupDef {
    pub(crate) command: Vec<String>,
    pub(crate) timeout: Duration,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    setup: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    command: Vec<String>,
    /// Seconds.
    timeout: Option<u64>,
}

/// Parses and checks the file's text: the steps in order, or why the file
/// cannot be used, in words for people.
pub(crate) fn parse(text: &str) -> Result<Vec<SetupDef>, String> {
    let file: File = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
    if file.setup.len() > MAX_STEPS {
        return Err(format!("{FILE}: more than {MAX_STEPS} setup steps"));
    }
    file.setup
        .into_iter()
        .enumerate()
        .map(|(i, step)| check(step).map_err(|why| format!("{FILE}: setup[{i}]: {why}")))
        .collect()
}

fn check(step: Step) -> Result<SetupDef, String> {
    match step.command.first() {
        None => return Err("the command is empty".to_owned()),
        Some(program) if program.is_empty() => return Err("the program is empty".to_owned()),
        Some(_) if step.command.iter().any(|a| a.contains('\0')) => {
            return Err("the command contains a NUL byte".to_owned());
        }
        Some(_) => {}
    }
    let timeout = match step.timeout {
        None => DEFAULT_TIMEOUT,
        Some(0) => return Err("the timeout must be at least 1 second".to_owned()),
        Some(secs) if secs > MAX_TIMEOUT.as_secs() => {
            return Err(format!(
                "the timeout must be at most {} seconds",
                MAX_TIMEOUT.as_secs()
            ));
        }
        Some(secs) => Duration::from_secs(secs),
    };
    Ok(SetupDef {
        command: step.command,
        timeout,
    })
}

/// Lockfiles at a project's root and the step that installs from each,
/// first match per tool family: what an agent in a fresh copy would run
/// first anyway. pnpm also gets its global virtual store where copies
/// cannot clone `node_modules` (not on a Mac, whose APFS always can), so
/// each copy's `node_modules` is links into one store.
const LOCKFILES: [(&str, &[&str]); 6] = [
    (
        "pnpm-lock.yaml",
        &["pnpm", "install", "--frozen-lockfile", "--prefer-offline"],
    ),
    (
        "package-lock.json",
        &["npm", "ci", "--prefer-offline", "--no-audit", "--no-fund"],
    ),
    ("yarn.lock", &["yarn", "install"]),
    ("bun.lock", &["bun", "install", "--frozen-lockfile"]),
    ("uv.lock", &["uv", "sync", "--frozen"]),
    ("Podfile.lock", &["pod", "install"]),
];

/// pnpm's switch for its global virtual store (pnpm 10.12 and later;
/// older versions ignore it).
const PNPM_GLOBAL_STORE: &str = "--config.enable-global-virtual-store=true";

/// The steps Ovra suggests for a project whose root holds the files
/// `names` (tracked or untracked, not ignored). JavaScript gets one step:
/// a project has one package manager.
pub(crate) fn suggest(names: &[&str], clones: bool) -> Vec<Vec<String>> {
    let mut steps = Vec::new();
    let mut javascript = false;
    for (lockfile, command) in LOCKFILES {
        if !names.contains(&lockfile) {
            continue;
        }
        let js = matches!(command[0], "pnpm" | "npm" | "yarn" | "bun");
        if js && std::mem::replace(&mut javascript, true) {
            continue;
        }
        let mut step: Vec<String> = command.iter().map(|&a| a.to_owned()).collect();
        if command[0] == "pnpm" && !clones {
            step.push(PNPM_GLOBAL_STORE.to_owned());
        }
        steps.push(step);
    }
    steps
}

/// `steps` as the text of [`FILE`], which [`parse`] reads back.
pub(crate) fn text(steps: &[Vec<String>]) -> String {
    let setup: Vec<_> = steps
        .iter()
        .map(|command| serde_json::json!({ "command": command }))
        .collect();
    let file = serde_json::json!({ "setup": setup });
    let mut text = serde_json::to_string_pretty(&file).unwrap_or_default();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_suggested_from_lockfiles_one_per_family() {
        let lines = |names: &[&str], clones| -> Vec<String> {
            suggest(names, clones).iter().map(|s| s.join(" ")).collect()
        };
        assert_eq!(
            lines(&["README.md", "Cargo.lock"], true),
            Vec::<String>::new()
        );
        assert_eq!(
            lines(&["package-lock.json", "pnpm-lock.yaml", "uv.lock"], true),
            [
                "pnpm install --frozen-lockfile --prefer-offline",
                "uv sync --frozen"
            ]
        );
        assert_eq!(
            lines(&["pnpm-lock.yaml"], false),
            [
                "pnpm install --frozen-lockfile --prefer-offline --config.enable-global-virtual-store=true"
            ]
        );
        assert_eq!(
            lines(&["Podfile.lock", "yarn.lock"], false),
            ["yarn install", "pod install"]
        );
        let steps = suggest(&["package-lock.json", "uv.lock"], true);
        let back: Vec<_> = parse(&text(&steps))
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.command)
            .collect();
        assert_eq!(back, steps);
    }

    #[test]
    fn steps_keep_their_order_and_get_the_default_timeout() {
        let text = r#"{"setup": [
            {"command": ["pnpm", "install", "--frozen-lockfile"]},
            {"command": ["sh", ".ovra/setup.sh"], "timeout": 900}
        ]}"#;
        let steps = parse(text).unwrap_or_default();
        let summary: Vec<_> = steps
            .iter()
            .map(|s| (s.command.join(" "), s.timeout.as_secs()))
            .collect();
        assert_eq!(
            summary,
            [
                ("pnpm install --frozen-lockfile".to_owned(), 600),
                ("sh .ovra/setup.sh".to_owned(), 900)
            ]
        );
        assert_eq!(parse("{}"), Ok(Vec::new()));
    }

    #[test]
    fn a_broken_file_says_what_is_wrong() {
        for (text, why) in [
            (
                r#"{"setup": [{"command": []}]}"#,
                "setup[0]: the command is empty",
            ),
            (
                r#"{"setup": [{"command": ["x"], "timeout": 3601}]}"#,
                "setup[0]: the timeout must be at most 3600 seconds",
            ),
            (
                r#"{"setup": [{"command": ["x"]}, {"command": [""]}]}"#,
                "setup[1]: the program is empty",
            ),
            (
                r#"{"setup": [{"command": ["x"], "shell": true}]}"#,
                "unknown field",
            ),
            ("not json", "expected"),
        ] {
            let err = parse(text).err().unwrap_or_default();
            assert!(err.starts_with(FILE) && err.contains(why), "{text}: {err}");
        }
    }
}
