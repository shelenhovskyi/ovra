//! The folders the sandbox kept a contained command out of
//! (`docs/specs/task-boundary.md`, "Crossing the boundary"), read from what
//! the command said and looked up on the computer: the core asks the
//! person for them. The agent writes the command and so its words: this
//! only proposes real folders beyond what the task already reaches, and
//! the agent hears the same whatever the lookup found.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use ovra_core::protocol::agents::BoundaryGrant;
use serde_json::Value;

/// The most paths one call's output proposes.
const MOST: usize = 8;
/// How much of a call's output is read.
const READ_BYTES: usize = 64 * 1024;

/// How the sandbox kept a command out, in the system's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// Reading or writing (macOS says both this way).
    Denied,
    /// Writing.
    ReadOnly,
    /// Not there at all: Linux hides what is outside the boundary.
    Hidden,
}

const MARKERS: [(&str, Refusal); 4] = [
    ("Operation not permitted", Refusal::Denied),
    ("Permission denied", Refusal::Denied),
    ("Read-only file system", Refusal::ReadOnly),
    ("No such file or directory", Refusal::Hidden),
];

/// What a session's contained commands already reach: its folder, the
/// home folder, and the profile's read and written folders.
pub(crate) struct Boundary<'a> {
    pub(crate) cwd: &'a Path,
    pub(crate) home: Option<&'a Path>,
    pub(crate) read: &'a [PathBuf],
    pub(crate) write: &'a [PathBuf],
}

/// The calls of a session whose command runs in the sandbox, by tool use
/// id, until their after-hook comes.
#[derive(Debug, Default)]
pub(crate) struct Contained(HashSet<String>);

impl Contained {
    /// Keeps the call a `PreToolUse` hook input `hook` names.
    pub(crate) fn started(&mut self, hook: &Value) {
        if let Some(id) = hook.get("tool_use_id").and_then(Value::as_str) {
            self.0.insert(id.to_owned());
        }
    }

    /// Forgets calls whose after-hook never came (an interrupted turn).
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// For the after-hook input `hook` of a contained call that says a
    /// path outside the session's folder was refused: the folders to ask
    /// for, maybe none. `None` for any other call.
    pub(crate) fn ended(
        &mut self,
        hook: &Value,
        within: &Boundary<'_>,
    ) -> Option<Vec<BoundaryGrant>> {
        let id = hook.get("tool_use_id").and_then(Value::as_str)?;
        if !self.0.remove(id) {
            return None;
        }
        wanted(hook, within)
    }
}

/// The folders to ask for after a contained call whose hook input is
/// `hook` (its `tool_response`, or `error` when it failed), or `None` when
/// it names no refused path outside the session's folder (decided by the
/// words alone, so the agent learns nothing of the computer from it).
/// Each refused path that is on this computer becomes its real folder;
/// one not made yet, its parent, to write. Never the whole disk, the home
/// folder or a folder holding it, the session's folder, one in it or one
/// holding it, nor what the task already reaches. Write only inside the
/// home folder and away from the profile's read-only folders (toolchains,
/// what runs as the person); otherwise read.
fn wanted(hook: &Value, within: &Boundary<'_>) -> Option<Vec<BoundaryGrant>> {
    let mut text = String::new();
    for key in ["tool_response", "error"] {
        if let Some(value) = hook.get(key) {
            gather(value, &mut text);
        }
    }
    let near = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
    let refused: Vec<_> = text
        .lines()
        .filter_map(refused)
        .filter(|(path, _)| !near(path, within.cwd))
        .collect();
    if refused.is_empty() {
        return None;
    }
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let cwd = real(within.cwd);
    let Some(home) = within.home.map(real) else {
        return Some(Vec::new());
    };
    let reads: Vec<PathBuf> = within.read.iter().map(|p| real(p)).collect();
    let writes: Vec<PathBuf> = within.write.iter().map(|p| real(p)).collect();
    let mut found: Vec<BoundaryGrant> = Vec::new();
    for (path, refusal) in refused {
        let Some((target, wrote)) = folder(&path, refusal) else {
            continue;
        };
        if target.parent().is_none()
            || near(&target, &cwd)
            || home.starts_with(&target)
            || writes.iter().any(|w| target.starts_with(w))
        {
            continue;
        }
        let write = wrote && target.starts_with(&home) && !reads.iter().any(|r| near(&target, r));
        if !write && reads.iter().any(|r| target.starts_with(r)) {
            continue;
        }
        let Some(shown) = target.to_str() else {
            continue;
        };
        if let Some(same) = found.iter_mut().find(|g| g.path == shown) {
            same.write |= write;
        } else if found.len() < MOST {
            found.push(BoundaryGrant {
                path: shown.to_owned(),
                write,
            });
        }
    }
    Some(found)
}

/// The strings in `value`, one per line, up to [`READ_BYTES`].
fn gather(value: &Value, out: &mut String) {
    match value {
        Value::String(s) => {
            let room = READ_BYTES.saturating_sub(out.len());
            let mut end = s.len().min(room);
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            out.push_str(&s[..end]);
            out.push('\n');
        }
        Value::Array(items) => items.iter().for_each(|v| gather(v, out)),
        Value::Object(map) => map.values().for_each(|v| gather(v, out)),
        _ => {}
    }
}

/// The path a line says the system refused, and how: the last quoted
/// absolute path, else the part before the refusal when it is a path
/// (`ls: /a b: Operation not permitted`), else that part's last word that
/// is one (`sh: 1: cannot create /a: Read-only file system`).
fn refused(line: &str) -> Option<(PathBuf, Refusal)> {
    let (at, refusal) = MARKERS
        .iter()
        .find_map(|(marker, refusal)| line.find(marker).map(|at| (at, *refusal)))?;
    let quoted = line
        .split([
            '\'', '"', '`', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}',
        ])
        .skip(1)
        .step_by(2)
        .filter(|s| s.starts_with('/'))
        .last();
    let path = quoted.or_else(|| {
        let before = line[..at].trim_end().strip_suffix(':')?;
        let part = before.rsplit(": ").next()?.trim();
        if part.starts_with('/') {
            Some(part)
        } else {
            part.split_whitespace().rfind(|w| w.starts_with('/'))
        }
    })?;
    let path = Path::new(path);
    if path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    Some((path.components().collect(), refusal))
}

/// The real folder to ask for `path`, looked up on this computer, and
/// whether the command wrote there.
fn folder(path: &Path, refusal: Refusal) -> Option<(PathBuf, bool)> {
    match std::fs::canonicalize(path) {
        Ok(real) => {
            let dir = if real.is_dir() {
                real
            } else {
                real.parent()?.to_path_buf()
            };
            Some((dir, refusal == Refusal::ReadOnly))
        }
        // Not made yet: the command writes it into its parent, unless the
        // sandbox only hid it (then it is not there for the person either).
        Err(_) if refusal != Refusal::Hidden => {
            let parent = std::fs::canonicalize(path.parent()?).ok()?;
            parent.is_dir().then_some((parent, true))
        }
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_refused_line_names_its_path_however_the_program_says_it() {
        let cases = [
            (
                "ls: cannot open directory '/srv/data': Permission denied",
                "/srv/data",
            ),
            (
                "ls: /Users/me/My Files: Operation not permitted",
                "/Users/me/My Files",
            ),
            (
                "/bin/sh: 1: cannot create /srv/out/a.txt: Read-only file system",
                "/srv/out/a.txt",
            ),
            (
                "PermissionError: [Errno 13] Permission denied: '/srv/x'",
                "/srv/x",
            ),
            (
                "mv: cannot move 'a' to '/srv/b/a': Permission denied",
                "/srv/b/a",
            ),
            ("cat: /srv//x/./y: No such file or directory", "/srv/x/y"),
        ];
        for (line, path) in cases {
            assert_eq!(
                refused(line).map(|(p, _)| p),
                Some(PathBuf::from(path)),
                "{line}"
            );
        }
        for line in [
            "error: tests failed",
            "cat: relative/x: Permission denied",
            "cat: '/srv/../etc/x': Permission denied",
        ] {
            assert_eq!(refused(line), None, "{line}");
        }
    }

    // Refusals are read from unix tools' words, and only contained commands (unix) say them.
    #[cfg(unix)]
    #[test]
    fn a_refused_path_asks_for_its_real_folder_beyond_what_the_task_reaches() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = tmp.path().canonicalize().unwrap_or_else(|e| panic!("{e}"));
        let home = root.join("home");
        let data = home.join("data");
        let cwd = home.join("project");
        let (srv, linked) = (root.join("srv"), root.join("linked"));
        let (cache, cargo) = (home.join(".cache"), home.join(".cargo"));
        for dir in [
            &data.join("sets"),
            &cwd,
            &srv,
            &linked,
            &cache.join("z"),
            &cargo.join("bin"),
        ] {
            std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
        }
        std::fs::write(data.join("a.csv"), "").unwrap_or_else(|e| panic!("{e}"));
        #[cfg(unix)]
        std::os::unix::fs::symlink(&linked, cache.join("x")).unwrap_or_else(|e| panic!("{e}"));
        let (read, write) = ([cargo.clone()], [cache.clone()]);
        let within = Boundary {
            cwd: &cwd,
            home: Some(&home),
            read: &read,
            write: &write,
        };
        let line = |p: &Path, says: &str| format!("x: {}: {says}", p.display());
        let (denied, read_only) = ("Permission denied", "Read-only file system");
        let lines = [
            line(&data.join("sets"), denied),
            line(&data.join("a.csv"), "Operation not permitted"),
            line(&data.join("new.txt"), read_only),
            // Not made, and nor is its parent: nothing to ask.
            line(&data.join("new/b.txt"), read_only),
            // Outside the home folder: read only.
            line(&srv.join("out.txt"), read_only),
            // Hidden and not there for the person either.
            line(&root.join("gone"), "No such file or directory"),
            // The session's folder, the home folder above it, the disk.
            line(&cwd.join("src/.env"), denied),
            line(&root, denied),
            "ls: /: Permission denied".to_owned(),
            // A link the agent made asks for where it leads.
            line(&cache.join("x/y.txt"), denied),
            // What the task already writes, or reads and must not write.
            line(&cache.join("z"), denied),
            line(&cargo.join("bin"), read_only),
        ];
        let hook = json!({"tool_response": {"stdout": "", "stderr": lines.join("\n")}});
        let grant = |p: &Path, write| BoundaryGrant {
            path: p.display().to_string(),
            write,
        };
        let mut expected = vec![
            grant(&data.join("sets"), false),
            grant(&data, true),
            grant(&srv, false),
        ];
        if cfg!(unix) {
            expected.push(grant(&linked, false));
        }
        assert_eq!(wanted(&hook, &within), Some(expected));
        // A failed call says it in `error`.
        let failed = json!({"error": format!("Exit code 1\n{}", line(&srv, denied))});
        assert_eq!(wanted(&failed, &within), Some(vec![grant(&srv, false)]));
        // Nothing refused outside the session's folder: nothing said.
        let inside =
            json!({"error": format!("error: tests failed\n{}", line(&cwd.join("a"), denied))});
        assert_eq!(wanted(&inside, &within), None);
        // The same words, whatever is on the computer, without a home.
        let homeless = Boundary {
            home: None,
            ..within
        };
        assert_eq!(wanted(&hook, &homeless), Some(Vec::new()));
    }

    #[test]
    fn only_a_contained_call_is_read_once_it_ends() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = tmp.path().canonicalize().unwrap_or_else(|e| panic!("{e}"));
        let within = Boundary {
            cwd: &root.join("project"),
            home: Some(&root.join("home")),
            read: &[],
            write: &[],
        };
        let hook = |id: &str| json!({"tool_use_id": id, "error": "ls: /opt/zz: Permission denied"});
        let mut contained = Contained::default();
        contained.started(&json!({"tool_use_id": "toolu_1"}));
        assert_eq!(contained.ended(&hook("toolu_2"), &within), None);
        assert!(contained.ended(&hook("toolu_1"), &within).is_some());
        // Once.
        assert_eq!(contained.ended(&hook("toolu_1"), &within), None);
        contained.started(&json!({"tool_use_id": "toolu_3"}));
        contained.clear();
        assert_eq!(contained.ended(&hook("toolu_3"), &within), None);
    }
}
