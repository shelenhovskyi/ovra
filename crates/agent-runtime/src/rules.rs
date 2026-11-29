//! The instruction files `claude` reads when it starts, for the session
//! passport: what Ovra finds on disk where Claude Code looks for them, not a
//! list the CLI reports.

use std::path::{Path, PathBuf};

/// The most rule files a passport lists.
const MAX_RULES: usize = 50;

/// Rule files for a session in `cwd`: the account's own `CLAUDE.md` first
/// (shown from `~/` when it is under `home`), then the folder's. The
/// project's `.claude/rules` load only with its own settings
/// (`project_settings`: a trusted project, not research).
pub(crate) fn files(
    cwd: &Path,
    config_dir: Option<&Path>,
    home: Option<&Path>,
    project_settings: bool,
) -> Vec<String> {
    let mut found = Vec::new();
    let account = config_dir
        .map(Path::to_path_buf)
        .or_else(|| home.map(|h| h.join(".claude")));
    if let Some(file) = account
        .map(|dir| dir.join("CLAUDE.md"))
        .filter(|f| f.is_file())
    {
        found.push(match home.and_then(|h| file.strip_prefix(h).ok()) {
            Some(rest) => format!("~/{}", slashed(rest)),
            None => file.display().to_string(),
        });
    }
    let has = |name: &str| cwd.join(name).is_file();
    // Claude reads `AGENTS.md` only when there is no `CLAUDE.md`.
    let agents_md = !has("CLAUDE.md");
    for name in ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"] {
        if has(name) {
            found.push(name.to_owned());
        }
    }
    if agents_md && has("AGENTS.md") {
        found.push("AGENTS.md".to_owned());
    }
    if project_settings {
        let mut rules = Vec::new();
        markdown_under(&cwd.join(".claude/rules"), cwd, &mut rules, 0);
        rules.sort();
        found.extend(rules);
    }
    found.truncate(MAX_RULES);
    found
}

fn slashed(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// `.md` files under `dir`, a few levels deep, relative to `root`.
fn markdown_under(dir: &Path, root: &Path, out: &mut Vec<String>, depth: u32) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_RULES {
            return;
        }
        let path: PathBuf = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() && depth < 4 {
            markdown_under(&path, root, out, depth + 1);
        } else if kind.is_file()
            && path.extension().is_some_and(|e| e == "md")
            && let Ok(rest) = path.strip_prefix(root)
        {
            out.push(slashed(rest));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::files;

    fn write(root: &std::path::Path, name: &str) {
        let path = root.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        std::fs::write(path, "rules").unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn lists_the_account_file_and_the_folders_own() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let cwd = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        write(home.path(), ".claude/CLAUDE.md");
        for name in [
            "CLAUDE.md",
            "AGENTS.md",
            ".claude/rules/b.md",
            ".claude/rules/x/a.md",
            ".claude/rules/c.txt",
        ] {
            write(cwd.path(), name);
        }
        assert_eq!(
            files(cwd.path(), None, Some(home.path()), true),
            [
                "~/.claude/CLAUDE.md",
                "CLAUDE.md",
                ".claude/rules/b.md",
                ".claude/rules/x/a.md"
            ]
        );
        // Untrusted or research: no `.claude/rules`; another account's folder.
        write(home.path(), ".claude-work/CLAUDE.md");
        let work = home.path().join(".claude-work");
        assert_eq!(
            files(cwd.path(), Some(&work), Some(home.path()), false),
            ["~/.claude-work/CLAUDE.md", "CLAUDE.md"]
        );
        // `AGENTS.md` counts only without a `CLAUDE.md`.
        std::fs::remove_file(cwd.path().join("CLAUDE.md")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            files(cwd.path(), Some(&work), None, false)
                .last()
                .map(String::as_str),
            Some("AGENTS.md")
        );
    }
}
