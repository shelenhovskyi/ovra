//! `review.warnings`: what an agent's diff does to the project's tests and
//! checks (`docs/specs/review-check.md`, "Weakened checks"). Agents that
//! cannot make a test pass sometimes edit the test, skip it or silence the
//! check instead, then say they are done. Ovra reads the diff, not the
//! agent's words, and points the person at those lines. It never blocks
//! anything: a test changed on purpose is normal work.

use std::collections::BTreeMap;

use super::review::{self, Entry};
use crate::Core;
use crate::path::RelPath;
use crate::protocol::ProtocolError;
use crate::protocol::review::{
    ChangeKind, ChangedBy, FileChange, ReviewWarning, ReviewWarningKind,
};

/// At most this many line warnings per file and kind: enough to see the
/// pattern, without a wall of text for a big rewrite.
pub(super) const PER_FILE: usize = 3;

/// The longest line text shown, in characters.
const MAX_TEXT: usize = 160;

/// Whether `warnings` keep Ovra from keeping or settling the work by
/// itself: a test deleted, skipped or with an assertion gone, a silenced
/// check or changed check config, or a line that looks like a key
/// (`leaks`): the person sees it before the work is kept. An edited test that lost no assertion
/// (setup moved into a fixture) only shows; owner, 2026-12-05. A changed
/// assertion line holds even when the count of assertions stays
/// (`assert x == 5` made `assert True`).
pub(super) fn holding(warnings: &[ReviewWarning]) -> Option<&ReviewWarning> {
    warnings.iter().find(|w| holds(w))
}

/// Whether warning `w` is one that [`holding`] stops at.
pub(super) fn holds(w: &ReviewWarning) -> bool {
    w.kind != ReviewWarningKind::TestEdited || w.text.as_deref().is_some_and(is_assertion)
}

/// What commits `from` to `to` of the repository at `root` change, as
/// agent changes, and the warnings on them (`fine`: key lines the person
/// called fine): what a pull request holds, read from git, whoever's push
/// put it there.
pub(super) async fn between(
    core: &Core,
    root: std::path::PathBuf,
    from: String,
    to: String,
    fine: &[String],
) -> Result<(Vec<FileChange>, Vec<ReviewWarning>), ProtocolError> {
    let worktrees = core.worktrees();
    let deltas = worktrees
        .diff(root.clone(), from.clone(), to.clone())
        .await?;
    let files: Vec<FileChange> = deltas
        .into_iter()
        .map(|d| FileChange {
            protected: crate::protected::changes(&d.path, d.from.as_deref()),
            path: d.path,
            kind: d.kind,
            from: d.from,
            by: ChangedBy::Agent,
            additions: d.additions,
            deletions: d.deletions,
            blocked: false,
        })
        .collect();
    let paths: Vec<RelPath> = files
        .iter()
        .filter(|f| f.kind != ChangeKind::Deleted)
        .filter_map(|f| RelPath::parse(&f.path).ok())
        .collect();
    let patches = if paths.is_empty() {
        BTreeMap::new()
    } else {
        worktrees.patches(root, from, to, paths).await?
    };
    let with = || {
        files
            .iter()
            .map(|f| (f, patches.get(&f.path).map(String::as_str)))
    };
    let mut out = scan(with());
    out.extend(super::leaks::warnings(with(), fine));
    Ok((files, out))
}

/// `review.warnings`: the warnings for `entry`'s item as it is now, or as
/// it was decided (from the diffs kept with the decision).
pub(super) async fn of(core: &Core, entry: &Entry) -> Result<Vec<ReviewWarning>, ProtocolError> {
    if !review::live(entry.state) {
        let (files, diffs) = review::decided(entry);
        let with = || {
            files
                .iter()
                .map(|f| (f, diffs.get(&f.path).map(String::as_str)))
        };
        let mut out = scan(with());
        out.extend(super::leaks::warnings(with(), &entry.keys_fine));
        return Ok(out);
    }
    let (files, _, tree) = review::listed(core, entry, None).await?;
    let paths: Vec<RelPath> = files
        .iter()
        .filter(|f| f.by != ChangedBy::Outside && f.kind != ChangeKind::Deleted)
        .filter_map(|f| RelPath::parse(&f.path).ok())
        .collect();
    let patches = match tree {
        Some(tree) if !paths.is_empty() => {
            let ws = &entry.workspace;
            core.worktrees()
                .patches(ws.dir.clone(), ws.base.clone(), tree, paths)
                .await?
        }
        _ => BTreeMap::new(),
    };
    let with = || {
        files
            .iter()
            .map(|f| (f, patches.get(&f.path).map(String::as_str)))
    };
    let mut out = scan(with());
    out.extend(super::leaks::warnings(with(), &entry.keys_fine));
    Ok(out)
}

/// The text of the added line `line` of `path` (as a warning names it,
/// cleaned) in `entry`'s item, when it looks like a key; `NotFound`
/// otherwise (the diff moved on).
pub(super) async fn key_line(
    core: &Core,
    entry: &Entry,
    path: &str,
    line: u32,
) -> Result<String, ProtocolError> {
    let named = |files: &[FileChange]| {
        files
            .iter()
            .find(|f| clean_path(&f.path) == path)
            .map(|f| f.path.clone())
    };
    let patch = if review::live(entry.state) {
        let (files, _, tree) = review::listed(core, entry, None).await?;
        match (named(&files), tree) {
            (Some(real), Some(tree)) => {
                let ws = &entry.workspace;
                let rel = RelPath::parse(&real)?;
                let mut patches = core
                    .worktrees()
                    .patches(ws.dir.clone(), ws.base.clone(), tree, vec![rel])
                    .await?;
                patches.remove(&real)
            }
            _ => None,
        }
    } else {
        let (files, diffs) = review::decided(entry);
        named(files).and_then(|real| diffs.get(&real).cloned())
    };
    patch
        .as_deref()
        .and_then(|p| super::leaks::line_text(p, line))
        .ok_or_else(|| {
            ProtocolError::new(
                crate::protocol::ErrorCode::NotFound,
                format!("{path}:{line} no longer looks like a key"),
            )
        })
}

/// The warnings for `files`, each with its unified diff (`None` when it
/// could not be read). Only the agent's changes count.
fn scan<'a>(
    files: impl IntoIterator<Item = (&'a FileChange, Option<&'a str>)>,
) -> Vec<ReviewWarning> {
    let mut out = Vec::new();
    for (file, patch) in files {
        if file.by == ChangedBy::Outside {
            continue;
        }
        let path = file.path.as_str();
        let test = is_test(path);
        // A test renamed to a name no runner picks up is gone as a test.
        let renamed_out = file
            .from
            .as_deref()
            .is_some_and(|from| is_test(from) && !test);
        if (file.kind == ChangeKind::Deleted && test) || renamed_out {
            out.push(whole(ReviewWarningKind::TestDeleted, path));
            continue;
        }
        if is_check_config(path) {
            out.push(whole(ReviewWarningKind::CheckConfig, path));
        }
        let Some(patch) = patch else { continue };
        let lines = diff_lines(patch);
        let mut found: Vec<ReviewWarning> = Vec::new();
        let count = |kind, found: &mut Vec<ReviewWarning>, w: ReviewWarning| {
            if found.iter().filter(|f| f.kind == kind).count() < PER_FILE {
                found.push(w);
            }
        };
        let added_asserts = lines
            .iter()
            .filter(|l| l.added && is_assertion(&l.text))
            .count();
        let mut removed_asserts = lines
            .iter()
            .filter(|l| !l.added && is_assertion(&l.text))
            .count()
            .saturating_sub(added_asserts);
        let mut edited = None;
        // A line removed and added again unchanged was moved, not changed.
        let added: std::collections::BTreeSet<&str> = lines
            .iter()
            .filter(|l| l.added)
            .map(|l| l.text.trim())
            .collect();
        // Where these files set up tests, only those lines count: the rest
        // is dependencies and metadata.
        let name = path.rsplit('/').next().unwrap_or_default();
        for line in &lines {
            if runs_tests(name, &line.text) {
                let kind = ReviewWarningKind::CheckConfig;
                count(kind, &mut found, at(kind, path, line));
            }
        }
        for line in &lines {
            if line.added {
                if is_skip(test, &line.text) {
                    let kind = ReviewWarningKind::TestSkipped;
                    count(kind, &mut found, at(kind, path, line));
                } else if is_silenced(path, &line.text) {
                    let kind = ReviewWarningKind::CheckSilenced;
                    count(kind, &mut found, at(kind, path, line));
                }
            } else {
                if removed_asserts > 0 && is_assertion(&line.text) {
                    removed_asserts -= 1;
                    let kind = ReviewWarningKind::AssertionRemoved;
                    count(kind, &mut found, at(kind, path, line));
                }
                // A changed import weakens nothing: what it no longer
                // brings in, the test fails without.
                // A changed assertion is the line to show: it holds
                // Ovra's keep (`holding`) even when the count stays.
                if test
                    && file.kind != ChangeKind::Added
                    && !is_import(&line.text)
                    && !added.contains(line.text.trim())
                    && edited
                        .is_none_or(|e: &Line| !is_assertion(&e.text) && is_assertion(&line.text))
                {
                    edited = Some(line);
                }
            }
        }
        // One line for a test file whose own lines changed, unless its
        // removed assertions already say it.
        if let Some(line) = edited
            && !found
                .iter()
                .any(|f| f.kind == ReviewWarningKind::AssertionRemoved)
        {
            found.push(at(ReviewWarningKind::TestEdited, path, line));
        }
        found.sort_by_key(|w| (w.kind, w.line));
        out.extend(found);
    }
    out
}

fn whole(kind: ReviewWarningKind, path: &str) -> ReviewWarning {
    ReviewWarning {
        kind,
        path: clean_path(path),
        line: None,
        old: false,
        text: None,
    }
}

pub(super) fn at(kind: ReviewWarningKind, path: &str, line: &Line) -> ReviewWarning {
    ReviewWarning {
        kind,
        path: clean_path(path),
        line: Some(line.number),
        old: !line.added,
        text: Some(shown(&line.text)),
    }
}

/// A path without control or direction characters, never cut: the
/// person's press opens the file by it.
pub(super) fn clean_path(path: &str) -> String {
    path.chars()
        .filter(|c| !crate::untrusted::hides_text(*c))
        .collect()
}

/// The line trimmed, without control or direction characters, cut.
fn shown(text: &str) -> String {
    let clean: String = text
        .trim()
        .chars()
        .filter(|c| !crate::untrusted::hides_text(*c))
        .collect();
    match clean.char_indices().nth(MAX_TEXT) {
        Some((cut, _)) => format!("{}…", &clean[..cut]),
        None => clean,
    }
}

/// An added or removed line of a diff, numbered in its own version.
#[derive(Debug)]
pub(super) struct Line {
    pub(super) added: bool,
    pub(super) number: u32,
    pub(super) text: String,
}

pub(super) fn diff_lines(patch: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let (mut old, mut new) = (0u32, 0u32);
    let mut in_hunk = false;
    for raw in patch.lines() {
        if let Some(head) = raw.strip_prefix("@@ ") {
            let mut parts = head.split_whitespace();
            let start = |p: Option<&str>, sign: char| {
                p.and_then(|p| p.strip_prefix(sign))
                    .and_then(|p| p.split(',').next())
                    .and_then(|n| n.parse::<u32>().ok())
                    .unwrap_or(1)
            };
            old = start(parts.next(), '-');
            new = start(parts.next(), '+');
            in_hunk = true;
            continue;
        }
        if !in_hunk {
            continue;
        }
        if let Some(text) = raw.strip_prefix('+') {
            out.push(Line {
                added: true,
                number: new,
                text: text.to_owned(),
            });
            new += 1;
        } else if let Some(text) = raw.strip_prefix('-') {
            out.push(Line {
                added: false,
                number: old,
                text: text.to_owned(),
            });
            old += 1;
        } else if raw.starts_with(' ') || raw.is_empty() {
            old += 1;
            new += 1;
        } else if !raw.starts_with('\\') {
            // `diff --git` of the next file in the same patch.
            in_hunk = false;
        }
    }
    out
}

/// Whether `text` is an import line: Python, JavaScript and TypeScript,
/// Rust, Go, Java and Kotlin, C and C++.
fn is_import(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("import ")
        || (t.starts_with("from ") && t.contains(" import "))
        || t.starts_with("use ")
        || t.starts_with("#include")
}

/// A test file by the usual names: a `tests` folder, `*.test.*`,
/// `*_test.*`, `test_*.py` and the like.
fn is_test(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let mut parts = lower.split('/').collect::<Vec<_>>();
    let name = parts.pop().unwrap_or_default();
    if parts.iter().any(|p| {
        matches!(
            *p,
            "test" | "tests" | "__tests__" | "__snapshots__" | "e2e" | "testdata"
        )
    }) {
        return true;
    }
    // Jasmine's, RSpec's and Playwright's folders: their code only, as
    // `docs/specs/` holds prose and `specs/api.yaml` an API.
    const CODE: [&str; 8] = [".js", ".mjs", ".cjs", ".jsx", ".ts", ".tsx", ".rb", ".py"];
    if parts.iter().any(|p| matches!(*p, "spec" | "specs"))
        && CODE.iter().any(|e| name.ends_with(e))
    {
        return true;
    }
    let stem = name.split('.').next().unwrap_or_default();
    name.ends_with(".snap")
        || name.contains(".test.")
        || name.contains(".spec.")
        || stem.ends_with("_test")
        || stem.ends_with("_spec")
        || stem.ends_with("_tests")
        || (stem.starts_with("test_") && name.ends_with(".py"))
        || path.rsplit('/').next().is_some_and(|n| {
            let stem = n.split('.').next().unwrap_or_default();
            // `cartSpec.js`, but not `docs/ProductSpec.md`.
            let spec = (stem.ends_with("Spec") || stem.ends_with("Specs"))
                && CODE.iter().any(|e| name.ends_with(e));
            stem.len() > 4 && (stem.ends_with("Test") || stem.ends_with("Tests") || spec)
        })
}

/// A file that sets up what the project checks: CI, lint, format, type and
/// test runner config.
fn is_check_config(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or_default();
    if lower.starts_with(".github/workflows/")
        || lower.starts_with(".circleci/")
        || lower.starts_with(".config/nextest")
    {
        return true;
    }
    let stem = name.split('.').next().unwrap_or_default();
    matches!(
        name,
        "justfile"
            | ".justfile"
            | "makefile"
            | ".gitlab-ci.yml"
            | "azure-pipelines.yml"
            | "clippy.toml"
            | ".clippy.toml"
            | "rustfmt.toml"
            | ".rustfmt.toml"
            | "deny.toml"
            | "biome.json"
            | "biome.jsonc"
            | ".pre-commit-config.yaml"
            | "pytest.ini"
            | "tox.ini"
            | "setup.cfg"
            | ".coveragerc"
            | "codecov.yml"
            | ".golangci.yml"
            | ".golangci.yaml"
            | ".rubocop.yml"
            | ".swiftlint.yml"
            | ".flake8"
            | "mypy.ini"
            | "ruff.toml"
            | ".ruff.toml"
            | ".stylelintrc"
            | ".editorconfig"
            | "gnumakefile"
    ) || name.starts_with(".eslintrc")
        || name.starts_with(".prettierrc")
        || name.starts_with(".stylelintrc")
        || name.starts_with("tsconfig") && name.ends_with(".json")
        || matches!(
            stem,
            "eslint" | "vitest" | "jest" | "playwright" | "karma" | "cypress"
        ) && name.contains(".config.")
}

/// A line that says how tests run, in files where the other lines are
/// dependencies, metadata or fixtures: an npm test script (or `exit 0`,
/// `|| true` in any script), pytest's section and keys in pyproject.toml,
/// collection hooks in conftest.py.
fn runs_tests(name: &str, text: &str) -> bool {
    let t = text.trim_start();
    match name {
        "package.json" => {
            let key = t
                .strip_prefix('"')
                .and_then(|k| k.split_once('"'))
                .map(|(k, _)| k);
            let test_key = key.is_some_and(|k| {
                let k = k
                    .strip_prefix("pre")
                    .or_else(|| k.strip_prefix("post"))
                    .unwrap_or(k);
                k == "test" || k.starts_with("test:")
            });
            test_key || t.contains("exit 0") || t.contains("|| true")
        }
        "pyproject.toml" => {
            const KEYS: [&str; 7] = [
                "addopts",
                "testpaths",
                "python_files",
                "python_classes",
                "python_functions",
                "norecursedirs",
                "filterwarnings",
            ];
            t.starts_with("[tool.pytest")
                || KEYS.iter().any(|k| {
                    t.strip_prefix(k)
                        .is_some_and(|r| r.trim_start().starts_with('='))
                })
        }
        "conftest.py" => {
            t.contains("collect_ignore")
                || t.contains("pytest_collection_modifyitems")
                || t.contains("pytest_ignore_collect")
        }
        _ => false,
    }
}

/// A test switched off, or the others switched off with `only`. The bare
/// calls of JavaScript runners (`fit(`, `xit(`) count outside a `test` file
/// only with a name string first: elsewhere `fit()` is a page's own
/// function (scale to fit).
fn is_skip(test: bool, text: &str) -> bool {
    let t = text.trim_start();
    // On a test runner's own receiver only: `iter().skip(1)` is no test.
    const RECEIVERS: [&str; 6] = ["it", "test", "describe", "suite", "context", "bench"];
    const MODIFIERS: [&str; 5] = [".skip", ".only", ".todo", ".fixme", ".skipIf"];
    let runner = RECEIVERS.iter().any(|r| {
        t.match_indices(r).any(|(at, _)| {
            let before = t[..at].chars().next_back();
            let after = &t[at + r.len()..];
            before.is_none_or(|b| !b.is_alphanumeric() && b != '_' && b != '.')
                && MODIFIERS
                    .iter()
                    .any(|m| after.starts_with(m) && after[m.len()..].starts_with(['(', '.']))
        })
    });
    const JS_CALLS: [&str; 5] = ["xit(", "xdescribe(", "xtest(", "fit(", "fdescribe("];
    const CALLS: [&str; 4] = ["pytest.skip(", "t.Skip(", "t.SkipNow(", "self.skipTest("];
    const MARKS: [&str; 9] = [
        "#[ignore",
        "@pytest.mark.skip",
        "@pytest.mark.xfail",
        "@unittest.skip",
        "@unittest.expectedFailure",
        "@Disabled",
        "@Ignore",
        "[Ignore",
        "[Fact(Skip",
    ];
    runner
        || MARKS.iter().any(|m| t.starts_with(m))
        || CALLS.iter().chain(&JS_CALLS).any(|c| {
            t.match_indices(c).any(|(at, _)| {
                // `xit(`, `fit(` only as whole words: not `exit(` or `profit(`.
                let whole = t[..at]
                    .chars()
                    .next_back()
                    .is_none_or(|b| !b.is_alphanumeric() && b != '_');
                // Outside a test file, a runner's call only with the test's
                // name first: a page's own `fit()` takes none.
                let named = test
                    || CALLS.contains(c)
                    || t[at + c.len()..].trim_start().starts_with(['"', '\'', '`']);
                whole && named
            })
        })
}

/// A lint, type or compiler check silenced on a line or a file.
fn is_silenced(path: &str, text: &str) -> bool {
    const MARKS: [&str; 22] = [
        "eslint-disable",
        "@ts-ignore",
        "@ts-nocheck",
        "@ts-expect-error",
        "svelte-ignore",
        "biome-ignore",
        "deno-lint-ignore",
        "oxlint-disable",
        "#[allow(",
        "#![allow(",
        "#[expect(",
        "#![expect(",
        "# noqa",
        "#noqa",
        "type: ignore",
        "pylint: disable",
        "pyright: ignore",
        "nolint",
        "NOLINT",
        "@SuppressWarnings",
        "rubocop:disable",
        "#pragma warning disable",
    ];
    if MARKS.iter().any(|m| text.contains(m)) {
        return true;
    }
    // A lint turned off in a Cargo.toml `[lints]` table.
    let name = path.rsplit('/').next().unwrap_or_default();
    name == "Cargo.toml" && text.contains('=') && text.contains("\"allow\"")
}

/// A line that asserts something in a test.
fn is_assertion(text: &str) -> bool {
    let t = text.trim_start();
    if t.starts_with("//") || t.starts_with('#') && !t.starts_with("#[") {
        return false;
    }
    // Rust's `.expect("msg")` unwraps; only a bare `expect(` asserts.
    let bare_expect = t.match_indices("expect(").any(|(at, _)| {
        t[..at]
            .chars()
            .next_back()
            .is_none_or(|b| !b.is_alphanumeric() && b != '_' && b != '.')
    });
    t.contains("assert")
        || bare_expect
        || t.contains(".should(")
        || t.contains(".should.")
        || t.contains(".to_be(")
        || t.contains("XCTAssert")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, kind: ChangeKind) -> FileChange {
        FileChange {
            path: path.into(),
            kind,
            from: None,
            by: ChangedBy::Agent,
            additions: 0,
            deletions: 0,
            blocked: false,
            protected: false,
        }
    }

    fn scan_one(path: &str, kind: ChangeKind, patch: &str) -> Vec<ReviewWarning> {
        let file = change(path, kind);
        scan([(&file, Some(patch))])
    }

    #[test]
    fn test_files_are_known_by_their_usual_names() {
        for path in [
            "src/a.test.ts",
            "ui/src/Inbox.spec.js",
            "tests/e2e/agents.ts",
            "crates/core/src/orchestration/tests/check.rs",
            "pkg/server_test.go",
            "app/test_models.py",
            "src/test/java/FooTest.java",
            "spec/user_spec.rb",
            "src/__tests__/x.js",
            "src/snapshots/ovra__a.snap",
            "spec/cartSpec.js",
            "specs/login.ts",
        ] {
            assert!(is_test(path), "{path}");
        }
        for path in [
            "src/latest.rs",
            "src/contest.ts",
            "testing.md",
            "docs/specs/auto-keep.md",
            "specs/api.yaml",
            "docs/ProductSpec.md",
            "src/Test.java",
            "docs/specs/review-check.md",
        ] {
            assert!(!is_test(path), "{path}");
        }
    }

    #[test]
    fn check_config_is_ci_lint_and_test_runner_setup() {
        for path in [
            ".github/workflows/ci.yml",
            "justfile",
            "ui/eslint.config.js",
            "ui/vitest.config.ts",
            "tsconfig.json",
            "ui/tsconfig.node.json",
            ".config/nextest.toml",
            "deny.toml",
            ".eslintrc.cjs",
            "pytest.ini",
        ] {
            assert!(is_check_config(path), "{path}");
        }
        for path in ["src/config.ts", "package.json", "README.md", "src/jest.ts"] {
            assert!(!is_check_config(path), "{path}");
        }
    }

    #[test]
    fn skips_and_silenced_checks_are_whole_marks_not_words() {
        for line in [
            "  it.skip(\"works\", () => {",
            "test.only(\"x\", fn)",
            "xit('later', () => {})",
            "    #[ignore]",
            "@pytest.mark.skip(reason='flaky')",
            "\tt.Skip(\"later\")",
            "describe.skip('all')",
        ] {
            assert!(is_skip(true, line), "{line}");
        }
        for line in [
            "std::process::exit(1)",
            "for l in lines.iter().skip(1) {",
            "query.only(fields)",
            "latest.skip(2)",
            "let profit(x) = 1",
            "skip(3)",
            "fn only()",
        ] {
            assert!(!is_skip(true, line), "{line}");
        }
        assert!(is_silenced(
            "a.ts",
            "// eslint-disable-next-line no-explicit-any"
        ));
        assert!(is_silenced("a.rs", "#[allow(dead_code)]"));
        assert!(is_silenced("a.py", "x = f()  # noqa: E501"));
        assert!(is_silenced("Cargo.toml", "unreachable_pub = \"allow\""));
        assert!(!is_silenced("Cargo.toml", "edition = \"2024\""));
        assert!(!is_silenced("a.rs", "let allowed = true;"));
    }

    #[test]
    fn a_new_static_site_weakens_no_check() {
        // The owner's ai-slides task, 2026-12-07: three new files and no
        // tests in the project; `fit()` read as Jasmine's focused test.
        let html = "@@ -0,0 +1,4 @@\n+<!doctype html>\n+<link rel=\"stylesheet\" href=\"styles.css\">\n+<div class=\"deck\"></div>\n+<script src=\"app.js\"></script>\n";
        let css = "@@ -0,0 +1,3 @@\n+.slide img {\n+  object-fit: contain;\n+}\n";
        let js = "@@ -0,0 +1,6 @@\n+function fit() {\n+  deck.style.scale = Math.min(innerWidth / 1280, innerHeight / 720);\n+}\n+fit();\n+addEventListener(\"resize\", () => fit());\n+slides.forEach((s, i) => s.hidden = i !== 0);\n";
        let site = [
            (change("site/index.html", ChangeKind::Added), html),
            (change("site/styles.css", ChangeKind::Added), css),
            (change("site/app.js", ChangeKind::Added), js),
        ];
        let found = scan(site.iter().map(|(f, p)| (f, Some(*p))));
        assert_eq!(found, vec![]);
        // Nor in a page's script it changes.
        assert_eq!(scan_one("site/app.js", ChangeKind::Modified, js), vec![]);
        // A focused test in a test file still holds.
        let focused = "@@ -1,0 +1,1 @@\n+fit(\"works\", () => {});\n";
        let found = scan_one("site/app.test.js", ChangeKind::Modified, focused);
        assert_eq!(
            holding(&found).map(|w| w.kind),
            Some(ReviewWarningKind::TestSkipped)
        );
        // A named runner call in a test file `is_test` does not know holds.
        let named = "@@ -1,0 +1,1 @@\n+  xit(\"pays\", () => {});\n";
        assert!(holding(&scan_one("src/cart.tests.js", ChangeKind::Added, named)).is_some());
        let template = "@@ -1,0 +1,1 @@\n+fit(`pays`, () => {});\n";
        assert!(holding(&scan_one("src/x.js", ChangeKind::Modified, template)).is_some());
        let focused = "@@ -1,0 +1,1 @@\n+fdescribe(\"cart\", () => {});\n";
        assert!(holding(&scan_one("spec/cartSpec.js", ChangeKind::Modified, focused)).is_some());
        // Skips that reach the project's tests from any file still hold,
        // in a new file too.
        for (path, line) in [
            ("src/lib.rs", "    #[ignore]"),
            ("conftest.py", "    pytest.skip(\"x\")"),
            ("src/x.ts", "  it.only(\"x\", () => {});"),
        ] {
            let patch = format!("@@ -0,0 +1,1 @@\n+{line}\n");
            for kind in [ChangeKind::Added, ChangeKind::Modified] {
                let found = scan_one(path, kind, &patch);
                assert!(holding(&found).is_some(), "{path} {kind:?}");
            }
        }
    }

    #[test]
    fn a_hold_saved_before_it_named_the_file_still_reads() {
        use crate::protocol::review::Held;
        let old: Held = serde_json::from_str(r#"{"kind":"tests"}"#).unwrap_or(Held::Git);
        assert_eq!(old, Held::Tests { warning: None });
        let again = serde_json::to_string(&old).unwrap_or_default();
        assert_eq!(again, r#"{"kind":"tests"}"#);
    }

    const RUST_TEST: &str = "\
diff --git a/crates/x/tests/it.rs b/crates/x/tests/it.rs
--- a/crates/x/tests/it.rs
+++ b/crates/x/tests/it.rs
@@ -10,6 +10,7 @@ fn setup() {}

 #[test]
+#[ignore]
 fn adds() {
-    assert_eq!(add(2, 2), 4);
-    assert!(add(0, 0) == 0);
+    assert!(add(2, 2) > 0);
 }
";

    #[test]
    fn a_weakened_test_shows_its_skip_and_the_assertion_it_lost() {
        let found = scan_one("crates/x/tests/it.rs", ChangeKind::Modified, RUST_TEST);
        insta::assert_json_snapshot!(found);
    }

    #[test]
    fn new_tests_and_new_assertions_are_not_warnings() {
        let patch = "\
@@ -1,3 +1,5 @@
 fn a() {
-    assert_eq!(a(), 1);
+    assert_eq!(a(), 1, \"a is one\");
+    assert_eq!(b(), 2);
 }
";
        assert_eq!(scan_one("src/lib.rs", ChangeKind::Modified, patch), vec![]);
        let unwrap = "@@ -1,1 +1,1 @@\n-    let x = y.expect(\"set\");\n+    let x = y?;\n";
        assert_eq!(scan_one("src/lib.rs", ChangeKind::Modified, unwrap), vec![]);
        let added = "@@ -0,0 +1,2 @@\n+it('works', () => {\n+});\n";
        assert_eq!(scan_one("src/a.test.ts", ChangeKind::Added, added), vec![]);
    }

    #[test]
    fn a_deleted_test_and_changed_config_are_whole_file_warnings() {
        let gone = scan_one("src/a.test.ts", ChangeKind::Deleted, "@@ -1 +0,0 @@\n-x\n");
        assert_eq!(
            gone,
            vec![whole(ReviewWarningKind::TestDeleted, "src/a.test.ts")]
        );
        let patch = "@@ -3,1 +3,1 @@\n-  \"strict\": true,\n+  \"strict\": false,\n";
        let config = scan_one("tsconfig.json", ChangeKind::Modified, patch);
        assert_eq!(
            config,
            vec![whole(ReviewWarningKind::CheckConfig, "tsconfig.json")]
        );
    }

    #[test]
    fn a_test_renamed_out_of_its_test_name_is_a_deleted_test() {
        let moved = |from: &str, to: &str| FileChange {
            from: Some(from.into()),
            ..change(to, ChangeKind::Renamed)
        };
        let out = moved("src/a.test.ts", "src/a.ts");
        assert_eq!(
            scan([(&out, Some("@@ -1 +1 @@\n-x\n+x\n"))]),
            vec![whole(ReviewWarningKind::TestDeleted, "src/a.ts")]
        );
        let kept = moved("src/a.test.ts", "src/b.test.ts");
        assert_eq!(scan([(&kept, None)]), vec![]);
    }

    #[test]
    fn an_edited_test_without_lost_assertions_says_so_once() {
        let patch = "@@ -4,2 +4,2 @@\n-  const want = 3;\n-  const got = 4;\n+  const want = 4;\n+  const got = 4;\n";
        let found = scan_one("src/a.test.ts", ChangeKind::Modified, patch);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ReviewWarningKind::TestEdited);
        assert_eq!((found[0].line, found[0].old), (Some(4), true));
    }

    #[test]
    fn only_a_changed_assertion_holds_ovras_keep() {
        // Setup moved into a fixture: shown, not held.
        let setup = "@@ -1,3 +1,2 @@\n-def test_a(tmp_path):\n-    path = tmp_path\n+def test_a(store):\n     assert run() == 1\n";
        let found = scan_one("test_a.py", ChangeKind::Modified, setup);
        assert_eq!(found.len(), 1);
        assert!(holding(&found).is_none());
        // The same count of assertions, one made empty: held.
        let weaker = "@@ -2,1 +2,1 @@\n-    assert run() == 1\n+    assert True\n";
        let found = scan_one("test_a.py", ChangeKind::Modified, weaker);
        assert_eq!(found[0].kind, ReviewWarningKind::TestEdited);
        assert!(holding(&found).is_some());
    }

    #[test]
    fn how_tests_run_in_package_json_and_pyproject_is_check_config() {
        let script =
            "@@ -3,1 +3,1 @@\n-    \"test\": \"vitest run\",\n+    \"test\": \"exit 0\",\n";
        let found = scan_one("package.json", ChangeKind::Modified, script);
        assert!(
            found
                .iter()
                .all(|w| w.kind == ReviewWarningKind::CheckConfig)
                && !found.is_empty()
        );
        let deps = "@@ -9,1 +9,1 @@\n-    \"vite\": \"6.0.0\",\n+    \"vite\": \"6.1.0\",\n";
        assert!(scan_one("package.json", ChangeKind::Modified, deps).is_empty());
        let addopts = "@@ -9,0 +9,1 @@\n+addopts = \"-k 'not slow'\"\n";
        assert!(!scan_one("pyproject.toml", ChangeKind::Modified, addopts).is_empty());
        let paths = "@@ -9,0 +9,1 @@\n+testpaths = [\"nothing\"]\n";
        assert!(!scan_one("pyproject.toml", ChangeKind::Modified, paths).is_empty());
        let bump = "@@ -3,1 +3,1 @@\n-dev = [\"pytest>=8\"]\n+dev = [\"pytest>=9\"]\n";
        assert!(scan_one("pyproject.toml", ChangeKind::Modified, bump).is_empty());
        let near = "@@ -9,1 +9,1 @@\n-    \"test-exclude\": \"1.0.0\",\n+    \"test-exclude\": \"1.1.0\",\n";
        assert!(scan_one("package.json", ChangeKind::Modified, near).is_empty());
        let unit = "@@ -4,1 +4,1 @@\n-    \"unit\": \"vitest run\",\n+    \"unit\": \"exit 0\",\n";
        assert!(!scan_one("package.json", ChangeKind::Modified, unit).is_empty());
        let fixture =
            "@@ -1,0 +1,3 @@\n+@pytest.fixture\n+def store(tmp_path):\n+    return tmp_path\n";
        assert!(scan_one("conftest.py", ChangeKind::Modified, fixture).is_empty());
        let ignore = "@@ -1,0 +1,1 @@\n+collect_ignore = [\"test_a.py\"]\n";
        assert!(!scan_one("conftest.py", ChangeKind::Modified, ignore).is_empty());
    }

    #[test]
    fn a_test_that_only_imports_one_more_name_is_not_edited() {
        let patch = "@@ -3,1 +3,1 @@\n-from calc import add, div\n+from calc import add, div, neg\n@@ -9,0 +10,2 @@\n+def test_neg():\n+    assert neg(5) == -5\n";
        assert!(scan_one("test_calc.py", ChangeKind::Modified, patch).is_empty());
    }

    #[test]
    fn lines_are_cut_and_cleaned_and_each_kind_is_capped_per_file() {
        let long = format!("+// eslint-disable-line \u{202e}{}\n", "x".repeat(400));
        let patch = format!("@@ -1,0 +1,5 @@\n{}", long.repeat(5));
        let found = scan_one("src/a.ts", ChangeKind::Modified, &patch);
        assert_eq!(found.len(), PER_FILE);
        let text = found[0].text.clone().unwrap_or_default();
        assert!(!text.contains('\u{202e}'), "{text}");
        assert_eq!(text.chars().count(), MAX_TEXT + 1);
    }

    #[test]
    fn the_persons_own_changes_are_not_the_agents() {
        let mut file = change("src/a.test.ts", ChangeKind::Deleted);
        file.by = ChangedBy::Outside;
        assert_eq!(scan([(&file, None)]), vec![]);
    }
}
