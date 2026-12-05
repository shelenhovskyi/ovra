//! The check Ovra finds itself when the person defined none in
//! `.ovra/check.json` (owner, 2026-12-05): the project's own test entry
//! point, read from the main checkout's files. It runs like the person's
//! check, in the agent's pod, and gets no more than the agent has. Only a
//! real failure holds Ovra's keep: a runner that is missing or cannot run
//! there says "Not run" (`could_not_run`).

use std::path::Path;

use crate::path::RelPath;
use crate::protocol::fs::{EntryKind, FileBody};
use crate::services::FsService;

/// npm's placeholder for a project without tests.
const NPM_PLACEHOLDER: &str = "no test specified";

/// The project's test command, from the first match in this order: a
/// `test` recipe in a justfile or Makefile, `scripts.test` in package.json,
/// Cargo.toml, go.mod, then pytest's files or test modules.
pub(super) async fn command(fs: &dyn FsService, root: &Path) -> Option<Vec<String>> {
    let listing = fs
        .list_dir(root.to_path_buf(), RelPath::root())
        .await
        .ok()?;
    let has = |name: &str| listing.entries.iter().any(|e| e.name == name);
    let read = |name: &'static str| async move {
        let path = RelPath::parse(name).ok()?;
        match fs.read_file(root.to_path_buf(), path).await.ok()?.body {
            FileBody::Text { text } => Some(text),
            _ => None,
        }
    };
    let words = |w: &[&str]| Some(w.iter().map(|s| (*s).to_owned()).collect());
    for name in ["justfile", "Justfile", ".justfile"] {
        if has(name) && read_recipe(read(name).await.as_deref()) {
            return words(&["just", "test"]);
        }
    }
    for name in ["Makefile", "makefile", "GNUmakefile"] {
        if has(name) && read_recipe(read(name).await.as_deref()) {
            return words(&["make", "test"]);
        }
    }
    if has("package.json") && npm_test(read("package.json").await.as_deref()) {
        return words(&["npm", "test", "--silent"]);
    }
    if has("Cargo.toml") {
        return words(&["cargo", "test", "--quiet"]);
    }
    if has("go.mod") {
        return words(&["go", "test", "./..."]);
    }
    let pytest_config = has("pytest.ini") || has("conftest.py") || {
        let mut named = false;
        for name in ["pyproject.toml", "setup.cfg", "tox.ini"] {
            if has(name) && read(name).await.is_some_and(|t| t.contains("pytest")) {
                named = true;
                break;
            }
        }
        named
    };
    let test_module = listing.entries.iter().any(|e| {
        e.kind == EntryKind::File
            && e.name.ends_with(".py")
            && (e.name.starts_with("test_") || e.name.ends_with("_test.py"))
    }) || has("tests") && python_tests(fs, root).await;
    (pytest_config || test_module).then(|| {
        ["python3", "-m", "pytest", "-q"]
            .map(str::to_owned)
            .to_vec()
    })
}

/// Whether a justfile or Makefile has a recipe named `test`.
fn read_recipe(text: Option<&str>) -> bool {
    text.is_some_and(|t| {
        t.lines().any(|line| {
            let line = line.trim_end();
            // `test:`, `test: build`, `test *args:`; not `test := …`.
            line.strip_prefix("test").is_some_and(|rest| {
                let rest = rest.trim_start();
                rest.starts_with(':') && !rest.starts_with(":=")
                    || rest.starts_with('*') && rest.contains(':')
            })
        })
    })
}

/// Whether package.json has a `test` script other than npm's placeholder.
fn npm_test(text: Option<&str>) -> bool {
    let Some(json) = text.and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok()) else {
        return false;
    };
    json.pointer("/scripts/test")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|s| !s.trim().is_empty() && !s.contains(NPM_PLACEHOLDER))
}

/// Whether `tests/` holds a Python test module.
async fn python_tests(fs: &dyn FsService, root: &Path) -> bool {
    let Ok(path) = RelPath::parse("tests") else {
        return false;
    };
    fs.list_dir(root.to_path_buf(), path)
        .await
        .is_ok_and(|l| l.entries.iter().any(|e| e.name.ends_with(".py")))
}

/// Whether a found check's failure says its runner could not run here
/// rather than that tests failed: a missing program or module, or pytest's
/// "no tests collected".
pub(super) fn could_not_run(command: &[String], code: i32, log: &[String]) -> bool {
    let program = command.first().map(String::as_str).unwrap_or_default();
    let pytest = command.get(2).is_some_and(|w| w == "pytest");
    if pytest && code == 5 {
        return true;
    }
    // Only the runner itself missing, said of the runner: a test's own
    // missing file, module or program is a real failure.
    log.iter().rev().take(5).any(|line| {
        let line = line.to_ascii_lowercase();
        pytest && line.contains(": no module named pytest")
            || program == "cargo" && line.starts_with("error: no such command")
            || said_of(&line, program, ": command not found")
            || said_of(&line, program, ": not found")
    })
}

/// Whether `line` says `what` right after `program` as a whole name: at
/// the line's start or after a space or `/`, so `cmake: not found` is not
/// `make`'s and `pnpm: not found` is not `npm`'s.
fn said_of(line: &str, program: &str, what: &str) -> bool {
    let needle = format!("{program}{what}");
    line.match_indices(&needle).any(|(at, _)| {
        line[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c == ' ' || c == '/')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_recipe_is_found_but_not_a_variable() {
        assert!(read_recipe(Some(
            "build:\n\tcargo build\n\ntest: build\n\tcargo test\n"
        )));
        assert!(read_recipe(Some(
            "test *args:\n    cargo nextest run {{args}}\n"
        )));
        assert!(!read_recipe(Some("test := \"x\"\ntests:\n\techo\n")));
        assert!(!read_recipe(None));
    }

    #[test]
    fn npms_placeholder_is_no_test() {
        assert!(npm_test(Some(r#"{"scripts": {"test": "vitest run"}}"#)));
        assert!(!npm_test(Some(
            r#"{"scripts": {"test": "echo \"Error: no test specified\" && exit 1"}}"#
        )));
        assert!(!npm_test(Some(r#"{"name": "x"}"#)));
    }

    #[test]
    fn a_missing_runner_is_not_a_failure() {
        let pytest: Vec<String> = ["python3", "-m", "pytest", "-q"]
            .map(str::to_owned)
            .to_vec();
        let log = |l: &str| vec![l.to_owned()];
        assert!(could_not_run(
            &pytest,
            1,
            &log("/usr/bin/python3: No module named pytest")
        ));
        assert!(could_not_run(&pytest, 5, &log("no tests ran in 0.01s")));
        assert!(!could_not_run(
            &pytest,
            1,
            &log("1 failed, 3 passed in 0.10s")
        ));
        let npm: Vec<String> = ["npm", "test"].map(str::to_owned).to_vec();
        // A 127 from inside the run (a tool a recipe calls) is a failure.
        assert!(!could_not_run(&npm, 127, &[]));
        assert!(could_not_run(&npm, 1, &log("bash: npm: command not found")));
        assert!(could_not_run(&npm, 1, &log("/bin/sh: 1: npm: not found")));
        let make: Vec<String> = ["make", "test"].map(str::to_owned).to_vec();
        assert!(!could_not_run(
            &make,
            2,
            &log("/bin/sh: 1: cmake: not found")
        ));
        assert!(!could_not_run(&npm, 1, &log("sh: 1: pnpm: not found")));
        // Said by a test or a tool it runs: a real failure.
        assert!(!could_not_run(&npm, 1, &log("sh: 1: vitest: not found")));
        assert!(!could_not_run(
            &pytest,
            1,
            &log("E   ModuleNotFoundError: No module named 'yaml'")
        ));
    }
}
