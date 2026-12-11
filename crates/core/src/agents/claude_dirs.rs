//! The folders the person's own Claude settings add to a project's
//! sessions (`permissions.additionalDirectories`): Claude Code works in
//! them as in the project itself, so Ovra's agents do too
//! (`docs/specs/claude-folders.md`). Read from the account's
//! `settings.json` and, once the person trusts the project, its
//! `.claude/settings.json` and `.claude/settings.local.json` in the main
//! checkout, as Claude reads them for any copy of the project.
//!
//! A folder Ovra would not keep as a folder rule (a hidden or system
//! folder, the home folder itself, a pattern) is left out, and so is one
//! that holds the project or lies inside it.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::Core;
use crate::path::RelPath;
use crate::protocol::fs::FileBody;
use crate::protocol::policy::{PolicyAction, PolicyRule};

const ACCOUNT_FILE: &str = "settings.json";
const PROJECT_FILES: [&str; 2] = [".claude/settings.json", ".claude/settings.local.json"];
/// Most folders kept from all the files together.
const MAX_FOLDERS: usize = 32;

/// A folder Claude's settings add, and whether the project's own trusted
/// settings name it (the account's apply to every project).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Added {
    pub(crate) dir: PathBuf,
    pub(crate) by_project: bool,
}

/// The folders Claude's settings add for the project at `root`: the
/// account's (`account`, its configuration folder), and the project's own
/// when `trusted`. `home` resolves `~/`; without it such an entry is left
/// out. A file that is missing or cannot be read adds none.
pub(crate) async fn of_project(
    core: &Core,
    account: Option<PathBuf>,
    home: Option<&Path>,
    root: &Path,
    trusted: bool,
) -> Vec<Added> {
    let mut files: Vec<(PathBuf, &str, bool)> = account
        .map(|a| (a, ACCOUNT_FILE, false))
        .into_iter()
        .collect();
    if trusted {
        files.extend(PROJECT_FILES.map(|file| (root.to_path_buf(), file, true)));
    }
    let mut out: Vec<Added> = Vec::new();
    for (folder, file, by_project) in files {
        let Some(text) = read(core, &folder, file).await else {
            continue;
        };
        for entry in entries(&text) {
            let Some(dir) = resolved(&entry, home, root) else {
                continue;
            };
            if !kept(&dir, root) || out.len() >= MAX_FOLDERS {
                continue;
            }
            match out.iter_mut().find(|a| a.dir == dir) {
                Some(seen) => seen.by_project |= by_project,
                None => out.push(Added { dir, by_project }),
            }
        }
    }
    out
}

/// The folders of `added` a session gets, given the projects behind the
/// wall between groups (ADR 0038), and `walled` without the ones the
/// project's own settings open. Only the project's own trusted settings
/// open a wall, and only for the walled project's whole folder: one the
/// account's settings name, a folder inside a walled project or one that
/// holds it, stays behind it and is left out.
pub(crate) fn through_wall(added: &[Added], walled: &mut Vec<PathBuf>) -> Vec<PathBuf> {
    // Whole projects first, so the order of the list changes nothing.
    for Added { dir, by_project } in added {
        if *by_project {
            walled.retain(|root| !same(root, dir));
        }
    }
    added
        .iter()
        .map(|a| a.dir.clone())
        .filter(|dir| !walled.iter().any(|root| crosses(root, dir)))
        .collect()
}

/// Whether `dir` and the walled folder `root` overlap: one holds the other.
pub(crate) fn crosses(root: &Path, dir: &Path) -> bool {
    crate::policy::inside(root, &dir.join("x")).is_some()
        || crate::policy::inside(dir, &root.join("x")).is_some()
}

/// Whether two folders are one, by their names.
fn same(a: &Path, b: &Path) -> bool {
    crate::policy::inside(a, &b.join("x")).as_deref() == Some("x")
}

/// The account's folder the runtime names, and the home folder it is in
/// when it is the default `~/.claude`.
pub(crate) fn account_and_home(
    runtime: &dyn crate::services::AgentRuntime,
    config_dir: Option<PathBuf>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let home = runtime
        .account_dir(None)
        .filter(|dir| dir.file_name().is_some_and(|n| n == ".claude"))
        .and_then(|dir| dir.parent().map(Path::to_path_buf));
    (runtime.account_dir(config_dir), home)
}

async fn read(core: &Core, folder: &Path, file: &str) -> Option<String> {
    let rel = RelPath::parse(file).ok()?;
    match core
        .fs_service()
        .read_file(folder.to_path_buf(), rel)
        .await
        .ok()?
        .body
    {
        FileBody::Text { text } => Some(text),
        _ => None,
    }
}

/// The text entries of `permissions.additionalDirectories` in a settings
/// file's `text`; none when it is not JSON or holds no such list.
fn entries(text: &str) -> Vec<String> {
    let Ok(json) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    json.pointer("/permissions/additionalDirectories")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// `entry` as a full path: `~/` from `home`, a relative one from the
/// project's `root`; `.` and `..` parts resolved by their names. A
/// trailing separator is dropped.
fn resolved(entry: &str, home: Option<&Path>, root: &Path) -> Option<PathBuf> {
    let entry = entry.trim();
    let path = if entry == "~" {
        home?.to_path_buf()
    } else if let Some(rest) = entry.strip_prefix("~/") {
        home?.join(rest)
    } else if entry.starts_with('~') || entry.is_empty() {
        return None;
    } else if Path::new(entry).is_absolute() {
        PathBuf::from(entry)
    } else {
        root.join(entry)
    };
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                if !clean.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            other => clean.push(other),
        }
    }
    Some(clean)
}

/// Whether Ovra keeps `dir` for a project at `root`: a folder a person's
/// folder rule could name, apart from the project.
fn kept(dir: &Path, root: &Path) -> bool {
    let text = dir.to_string_lossy();
    crate::policy::folders::refused(&rule(&text, PolicyAction::Auto, true)).is_none()
        && crate::policy::inside(dir, &root.join("x")).is_none()
        && crate::policy::inside(root, &dir.join("x")).is_none()
}

fn rule(folder: &str, action: PolicyAction, write: bool) -> PolicyRule {
    PolicyRule {
        tool: if write {
            crate::policy::folders::WRITE_FOLDER
        } else {
            crate::policy::folders::READ_FOLDER
        }
        .to_owned(),
        pattern: Some(folder.to_owned()),
        action,
        exact: false,
        from_approval: false,
        added_ms: None,
    }
}

/// `policy` with each of `dirs` read as a folder the person set to
/// "Read, ask before writing", and written unasked too where the level
/// edits the task's own files unasked (`quiet`): as Claude works in its
/// added folders as in the project. A person's own `deny` for a folder
/// inside still holds.
pub(crate) fn with_dirs(
    mut policy: crate::protocol::policy::Policy,
    dirs: &[PathBuf],
) -> crate::protocol::policy::Policy {
    let writes = policy.quiet;
    for dir in dirs {
        let text = dir.to_string_lossy();
        policy.rules.push(rule(&text, PolicyAction::Auto, false));
        if writes {
            policy.rules.push(rule(&text, PolicyAction::Auto, true));
        }
    }
    policy
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn entries_read_the_list_and_nothing_else() {
        assert_eq!(
            entries(r#"{"permissions":{"additionalDirectories":["/w/desk", 3, "../api"]}}"#),
            ["/w/desk", "../api"]
        );
        assert!(entries("{not json").is_empty());
        assert!(entries(r#"{"permissions":{"allow":["Bash(ls)"]}}"#).is_empty());
    }

    #[test]
    fn entries_resolve_from_home_and_the_project() {
        let root = Path::new("/Users/me/work/template");
        let home = Some(Path::new("/Users/me"));
        assert_eq!(
            resolved("~/work/desk", home, root),
            Some(PathBuf::from("/Users/me/work/desk"))
        );
        assert_eq!(
            resolved("../desk/", home, root),
            Some(PathBuf::from("/Users/me/work/desk"))
        );
        assert_eq!(resolved("~/x", None, root), None);
        assert_eq!(resolved("~other/x", home, root), None);
    }

    #[test]
    fn only_a_folder_a_rule_could_name_apart_from_the_project_is_kept() {
        let root = Path::new("/Users/me/work/template");
        assert!(kept(Path::new("/Users/me/work/desk"), root));
        // The project itself, a folder in it, a folder that holds it.
        assert!(!kept(root, root));
        assert!(!kept(&root.join("docs"), root));
        assert!(!kept(Path::new("/Users/me/work"), root));
        // The home folder, a hidden or system folder.
        assert!(!kept(Path::new("/Users/me"), root));
        assert!(!kept(Path::new("/Users/me/.ssh"), root));
        assert!(!kept(Path::new("/etc/x/y"), root));
    }

    #[test]
    fn an_added_folder_is_written_as_the_project_is_and_a_deny_inside_holds() {
        use crate::protocol::agents::{ToolCall, ToolKind};
        let call = |kind: ToolKind, path: &str| ToolCall {
            kind,
            paths: vec![path.to_owned()],
            ..ToolCall::default()
        };
        let work = Path::new("/w/template");
        let desk = PathBuf::from("/Users/me/work/desk");
        let mut person = crate::protocol::policy::Policy::default();
        person
            .rules
            .push(rule("/Users/me/work/desk/vault", PolicyAction::Deny, true));
        // Ask first: reads run, an edit there asks as one in the project.
        let asks = with_dirs(person.clone(), std::slice::from_ref(&desk));
        let edit = call(ToolKind::Edit, "/Users/me/work/desk/src/a.ts");
        assert_eq!(
            crate::policy::folders::decide(&asks, &edit, work, true),
            None
        );
        person.quiet = true;
        let policy = with_dirs(person, std::slice::from_ref(&desk));
        let decide = |kind, path: &str| {
            crate::policy::folders::decide(&policy, &call(kind, path), work, true).map(|d| d.0)
        };
        assert_eq!(
            decide(ToolKind::Edit, "/Users/me/work/desk/src/a.ts"),
            Some(PolicyAction::Auto)
        );
        assert_eq!(
            decide(ToolKind::Read, "/Users/me/work/desk/README.md"),
            Some(PolicyAction::Auto)
        );
        assert_eq!(
            decide(ToolKind::Edit, "/Users/me/work/desk/vault/k"),
            Some(PolicyAction::Deny)
        );
        // Its hidden folders stay the person's, as any folder rule's.
        assert_eq!(
            decide(ToolKind::Edit, "/Users/me/work/desk/.git/config"),
            None
        );
        assert_eq!(decide(ToolKind::Edit, "/Users/me/work/other/a"), None);
    }

    #[test]
    fn only_the_project_s_own_settings_open_a_wall_and_only_a_whole_project() {
        let added = |dir: &str, by_project: bool| Added {
            dir: PathBuf::from(dir),
            by_project,
        };
        let walls = || {
            vec![
                PathBuf::from("/w/desk"),
                PathBuf::from("/w/client"),
                PathBuf::from("/w/other"),
            ]
        };
        let mut walled = walls();
        let got = through_wall(
            &[
                added("/w/desk/", true),
                added("/w/client", false),
                added("/w/other/docs", true),
                added("/w/free", false),
                added("/w", false),
            ],
            &mut walled,
        );
        assert_eq!(got, [PathBuf::from("/w/desk/"), PathBuf::from("/w/free")]);
        assert_eq!(
            walled,
            [PathBuf::from("/w/client"), PathBuf::from("/w/other")]
        );
    }
}
