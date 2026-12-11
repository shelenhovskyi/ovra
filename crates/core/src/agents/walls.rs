//! The wall between groups of projects (ADR 0038, amendments 2026-12-10
//! and 2026-12-11): an agent reads a project on another side of it
//! unasked, as any folder outside its own, but a change there asks the
//! person, at every level, Bypass included, unless the person allowed
//! changes in that project: a `WriteFolder` `auto` rule ("Read and write"
//! in Settings > Access > Folders, or "Always allow" on the card).
//!
//! Lexical, as the policy's folder rules are: a link, or a path a shell
//! builds, is the sandbox's to keep. Claude's own `ask` rules for the same
//! folders (passed at launch, [`crate::services::AgentSpec::walled`]) send
//! its file tools' changes there to Ovra whatever the person's own Claude
//! settings allow.

use std::path::Path;

use crate::protocol::agents::ToolKind;
use crate::protocol::policy::{Policy, PolicyAction, PolicyRule};

use super::ToolRequest;

/// The walled folders `request`, a call made in `cwd`, may change: a
/// file tool's edit, delete or move there; a command that names one (by a
/// full, relative or home path, after any `cd` before it) and neither only
/// reads nor copies out of them; another server's tool that names one and
/// does not read by its name. Ovra's own tools keep to their project
/// themselves.
pub(crate) fn changed<'w>(walled: &'w [String], cwd: &Path, request: &ToolRequest) -> Vec<&'w str> {
    if walled.is_empty()
        || request
            .name
            .starts_with(crate::orchestration::IDE_TOOL_PREFIX)
    {
        return Vec::new();
    }
    let call = &request.call;
    let by_paths = |paths: &[String]| -> Vec<&'w str> {
        walled
            .iter()
            .filter(|root| paths.iter().any(|path| places(root, cwd, path)))
            .map(String::as_str)
            .collect()
    };
    match call.kind {
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => by_paths(&call.paths),
        ToolKind::Execute => {
            let command = call.command.as_deref().unwrap_or_default();
            let mut roots = in_command(walled, cwd, command);
            for root in by_paths(&call.paths) {
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
            let reads = || {
                roots.iter().all(|root| {
                    crate::policy::reads::read_paths(Path::new(root), command).is_some()
                })
            };
            if roots.is_empty() || reads() || copies_out(walled, cwd, command) {
                Vec::new()
            } else {
                roots
            }
        }
        ToolKind::Other => {
            if crate::policy::full::mcp_name_reads(&request.name) {
                return Vec::new();
            }
            let mut texts = Vec::new();
            strings(&request.input, &mut texts);
            walled
                .iter()
                .filter(|root| {
                    texts.iter().any(|text| {
                        names(&crate::policy::fold(text), &crate::policy::fold(root))
                            || places(root, cwd, text)
                    })
                })
                .map(String::as_str)
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Whether `path`, written in `cwd`, is in `root` or may be: a path a
/// variable ends (`../x/$E/a`) by the part before it.
fn places(root: &str, cwd: &Path, path: &str) -> bool {
    let built = path.contains(['$', '%']);
    let path = path.split(['$', '%']).next().unwrap_or_default();
    if path.is_empty() {
        return false;
    }
    let folder = Path::new(root);
    crate::policy::folders::within(folder, cwd, path).is_some()
        || from_home(root, path)
        // What a variable adds may lead into it from a folder holding it.
        || built && clean(&cwd.join(path)).is_some_and(|start| {
            crate::policy::as_written(&start, &folder.join("x")).is_some()
        })
}

/// `path` with its `.` and `..` taken out, as written; `None` past the root.
fn clean(path: &Path) -> Option<std::path::PathBuf> {
    let mut out = std::path::PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    Some(out)
}

/// The folders a command's `cd`s may lead to that are followed one by one.
const MAX_HERES: usize = 16;

/// The walled folders `command`, run in `cwd`, names: its words, split
/// where the shell would split them, quotes and backslashes taken out (a
/// short option's glued value too: `-C../x`), each placed from every folder
/// the `cd`s before it may lead to. A `cd` in brackets, after `||` or in a
/// pipe may not last, so no folder is ever dropped; after one Ovra cannot
/// follow (home, `-`, a variable) any relative word may name any of them.
fn in_command<'w>(walled: &'w [String], cwd: &Path, command: &str) -> Vec<&'w str> {
    // `;`, `|`, `&`, brackets and backquotes end a command, so a bare `cd`
    // before one goes home; `<`, `>` and `=` part words.
    let mut spaced = String::with_capacity(command.len() * 2);
    for c in command.chars() {
        match c {
            ';' | '|' | '&' | '(' | ')' | '`' | '{' | '}' | '\n' => spaced.push_str(" ; "),
            '<' | '>' | '=' => spaced.push(' '),
            '\'' | '"' | '\\' => {}
            c => spaced.push(c),
        }
    }
    let text = crate::policy::fold(&spaced);
    let mut found: Vec<&'w str> = walled
        .iter()
        .filter(|root| names(&text, &crate::policy::fold(root)))
        .map(String::as_str)
        .collect();
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let mut heres: Vec<Option<std::path::PathBuf>> = vec![Some(cwd.to_path_buf())];
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        if matches!(word, "cd" | "pushd" | "popd") {
            let next = words
                .get(i + 1)
                .filter(|w| !w.starts_with('-') && **w != ";");
            let known = next.filter(|dir| {
                word != "popd"
                    && !dir.starts_with('~')
                    && !dir.contains(['$', '%'])
                    && !dir.contains(['*', '?', '['])
            });
            let more: Vec<Option<std::path::PathBuf>> = match known {
                Some(dir) => heres
                    .iter()
                    .map(|here| here.as_ref().map(|h| h.join(dir)))
                    .collect(),
                None => vec![None],
            };
            for here in more {
                if !heres.contains(&here) {
                    heres.push(here);
                }
            }
            // Each `cd` may double the folders: past a few, the command
            // may stand anywhere (only asks more).
            if heres.len() > MAX_HERES {
                heres = vec![Some(cwd.to_path_buf()), None];
            }
            i += if next.is_some() { 2 } else { 1 };
            continue;
        }
        // A short option's glued value (`-C../x`, `-o/w/x`) is a path too.
        let glued = word
            .strip_prefix('-')
            .filter(|rest| !rest.starts_with('-') && rest.len() > 1)
            .map(|rest| &rest[1..]);
        for root in walled {
            let hit = [Some(word), glued].into_iter().flatten().any(|w| {
                let relative =
                    !Path::new(w).is_absolute() && !w.starts_with('~') && !w.starts_with('-');
                heres.iter().any(|here| match here {
                    Some(here) => places(root, here, w),
                    // Where the command stands is unknown: a relative word
                    // may be anywhere.
                    None => places(root, cwd, w) || relative && w != ";",
                })
            });
            if hit && !found.contains(&root.as_str()) {
                found.push(root);
            }
        }
        i += 1;
    }
    found
}

/// Whether the person's rules let agents change `root` unasked: a
/// `WriteFolder` `auto` rule for that very folder, that counts (`counts`,
/// [`crate::policy::counts_auto`]), and no `WriteFolder` `deny` around it
/// or inside it. A rule for a folder that holds it is not for this
/// project: it never opens the wall.
pub(crate) fn allowed(policy: &Policy, root: &str, counts: bool) -> bool {
    counts
        && policy.rules.iter().any(|r| {
            r.tool == crate::policy::folders::WRITE_FOLDER
                && r.action == PolicyAction::Auto
                && crate::policy::folders::refused(r).is_none()
                && r.pattern.as_deref().is_some_and(|f| same(f, root))
        })
        && !refused_there(policy, root)
}

/// Whether a `WriteFolder` `deny` of the person's holds `root` or a
/// folder in it: no rule of "Always allow" would let a change there.
fn refused_there(policy: &Policy, root: &str) -> bool {
    let holds = |outer: &str, inner: &str| {
        crate::policy::folders::within(Path::new(outer), Path::new("/"), inner).is_some()
    };
    policy.rules.iter().any(|r| {
        r.tool == crate::policy::folders::WRITE_FOLDER
            && r.action == PolicyAction::Deny
            && r.pattern
                .as_deref()
                .is_some_and(|f| holds(f, root) || holds(root, f))
    })
}

/// Whether two folders are one, as written.
fn same(a: &str, b: &str) -> bool {
    let a = Path::new(a);
    let b = Path::new(b);
    crate::policy::folders::within(a, Path::new("/"), &b.to_string_lossy())
        .is_some_and(|rel| rel.is_empty())
}

/// What "Always allow" on the card offers: changes anywhere in `root`
/// unasked ("Read and write" for that project's folder), when a rule for
/// it can be kept and no rule of the person refuses changes there.
pub(crate) fn always(policy: &Policy, root: &str) -> Option<PolicyRule> {
    let rule = PolicyRule {
        tool: crate::policy::folders::WRITE_FOLDER.to_owned(),
        pattern: Some(root.to_owned()),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    };
    (crate::policy::folders::refused(&rule).is_none() && !refused_there(policy, root))
        .then_some(rule)
}

/// Whether `path`, written from the home folder (`~/Projects/tgym/a`),
/// may be in `root`: some end of `root`'s path, whole names, starts it.
/// Ovra does not know the home folder; a false match only asks.
fn from_home(root: &str, path: &str) -> bool {
    let Some(rest) = path.strip_prefix("~/") else {
        return false;
    };
    let root = crate::policy::fold(root);
    let rest = crate::policy::fold(rest);
    let names: Vec<&str> = root
        .trim_end_matches('/')
        .split('/')
        .filter(|n| !n.is_empty())
        .collect();
    (0..names.len()).any(|i| {
        let end = names[i..].join("/");
        rest.strip_prefix(&end)
            .is_some_and(|after| after.is_empty() || after.starts_with('/'))
    })
}

/// Options of `cp` that only copy: an allowlist, as `policy/reads.rs`
/// keeps, since one unknown option may write elsewhere (`-t`, `--backup`).
const CP_SHORT: &str = "rRapPLHnvf";
const CP_LONG: [&str; 7] = [
    "--recursive",
    "--archive",
    "--no-clobber",
    "--verbose",
    "--force",
    "--dereference",
    "--no-dereference",
];

/// Whether `command`, run in `cwd`, is one `cp` out of the walled
/// folders: plain words, options that only copy, and a destination (the
/// last word) in none of them.
fn copies_out(walled: &[String], cwd: &Path, command: &str) -> bool {
    if command.contains([
        ';', '|', '&', '<', '>', '$', '`', '\n', '(', ')', '\'', '"', '\\', '=', '{', '}', '*',
        '?', '[',
    ]) {
        return false;
    }
    let words: Vec<&str> = command.split_whitespace().collect();
    let Some((&"cp", args)) = words.split_first() else {
        return false;
    };
    let only_copies = args.iter().filter(|a| a.starts_with('-')).all(|a| {
        CP_LONG.contains(a)
            || a.strip_prefix('-').is_some_and(|flags| {
                !flags.is_empty()
                    && !flags.starts_with('-')
                    && flags.chars().all(|c| CP_SHORT.contains(c))
            })
    });
    let operands: Vec<&str> = args
        .iter()
        .copied()
        .filter(|a| !a.starts_with('-'))
        .collect();
    let Some(destination) = operands.last().filter(|_| operands.len() >= 2) else {
        return false;
    };
    only_copies
        && !destination.starts_with('~')
        && !walled.iter().any(|root| places(root, cwd, destination))
}

/// Why the card asks.
pub(crate) fn reason(root: &str) -> String {
    format!(
        "This changes {root}, a project in another group: agents here read it, but ask \
         before changing it. Always allow lets them change it unasked."
    )
}

/// Every string in `value`, decoded (a Windows path's `\\` as one).
fn strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => out.push(text.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|v| strings(v, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

/// Whether `text` holds the folder `root` written out in full, as itself
/// or the start of a longer path (`/w/api` in `cat /w/api/x`, not in
/// `/w/apis`).
fn names(text: &str, root: &str) -> bool {
    let root = root.trim_end_matches(['/', '\\']);
    if root.is_empty() {
        return false;
    }
    text.match_indices(root).any(|(at, _)| {
        text[at + root.len()..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.')))
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::protocol::agents::ToolCall;

    fn request(name: &str, kind: ToolKind, paths: &[&str], command: Option<&str>) -> ToolRequest {
        ToolRequest {
            name: name.into(),
            input: serde_json::json!({ "command": command, "file_path": paths.first() }),
            call: ToolCall {
                kind,
                paths: paths.iter().map(|p| (*p).to_owned()).collect(),
                command: command.map(Into::into),
                url: None,
            },
            written: None,
        }
    }

    #[test]
    fn another_group_s_folder_is_read_and_its_changes_found() {
        let walled = [
            "/Users/h/Projects/tgym".to_owned(),
            "/Users/h/Projects/api".to_owned(),
        ];
        let cwd = Path::new("/Users/h/Projects/spark/ios");
        let found = |r: &ToolRequest| changed(&walled, cwd, r);
        let changes = |r: &ToolRequest| !found(r).is_empty();
        let bash = |c: &str| request("Bash", ToolKind::Execute, &[], Some(c));
        // A file tool's change there, by a full, relative or home path.
        for (name, kind, path) in [
            ("Edit", ToolKind::Edit, "/Users/h/Projects/tgym/app.rs"),
            ("Write", ToolKind::Edit, "../../tgym/new.rs"),
            ("Write", ToolKind::Edit, "~/Projects/tgym/new.rs"),
            ("Write", ToolKind::Edit, "/Users/h/Projects/./tgym//a.rs"),
            ("Delete", ToolKind::Delete, "/Users/h/Projects/tgym"),
            ("Move", ToolKind::Move, "/Users/h/Projects/tgym/a"),
        ] {
            assert!(
                changes(&request(name, kind, &[path], None)),
                "{name} {path}"
            );
        }
        // A command that names it however written, and is no read or copy
        // out: a change.
        for command in [
            "rm -rf /Users/h/Projects/tgym/src",
            "rm -rf ../../tgym/src",
            "cd ../.. && rm -rf tgym",
            "cd && rm -rf Projects/tgym",
            "rm -rf ~/Projects/tgym",
            "rm -rf /Users/h/Projects//tgym",
            "sed -i s/a/b/ /Users/h/Projects/tgym/a.rs",
            "cat x > /Users/h/Projects/tgym/a",
            "cp a.rs /Users/h/Projects/tgym/a.rs",
            "cp -t /Users/h/Projects/tgym a.rs",
            "cp --backup=t /Users/h/Projects/tgym/a /tmp/b",
            "rsync -a /Users/h/Projects/tgym/ /tmp/t",
            "rsync -e \"sh -c 'rm -rf /Users/h/Projects/tgym'\" /Users/h/Projects/tgym/src host:/tmp",
            "git clone -c core.fsmonitor=x /Users/h/Projects/tgym /tmp/t",
            "(cd sub && make); rm -rf ../../tgym/src",
            "cd missing || rm -rf ../../tgym/src",
            "echo cd x; rm -rf ../../tgym/src",
            "cd x | true; rm -rf ../../tgym/src",
            "rm -rf ../../tg''ym/src",
            "rm -rf /Users/h/Projects/tg\\ym/src",
            "tar -xf a.tar -C../../tgym",
            "sort -o/Users/h/Projects//tgym/x a",
            "cp x ../../tgym/$E/src/main.rs",
            "touch ../../tgym/a%b",
            "cd ../../$E; rm -rf src",
            "cp x ../../$P/main.rs",
        ] {
            assert!(changes(&bash(command)), "{command}");
        }
        // Every project a call changes, not only the first.
        assert_eq!(
            found(&bash("cp /Users/h/Projects/tgym/x /Users/h/Projects/api/x")),
            ["/Users/h/Projects/tgym", "/Users/h/Projects/api"]
        );
        assert_eq!(
            found(&request(
                "Move",
                ToolKind::Move,
                &["/Users/h/Projects/tgym/a", "/Users/h/Projects/api/a"],
                None
            )),
            ["/Users/h/Projects/tgym", "/Users/h/Projects/api"]
        );
        // An ACP command's places count as its words do.
        assert!(changes(&request(
            "acp:execute",
            ToolKind::Execute,
            &["/Users/h/Projects/tgym"],
            Some("make clean")
        )));
        // Another server's tool that names it, unless its name reads.
        let mut mcp = request("mcp__fs__write_file", ToolKind::Other, &[], None);
        mcp.input = serde_json::json!({"path": "/Users/h/Projects/tgym/src"});
        assert!(changes(&mcp));
        mcp.name = "mcp__fs__read_file".into();
        assert!(!changes(&mcp));
        // Reads, searches, reading commands and copies out go on.
        assert!(!changes(&request(
            "Read",
            ToolKind::Read,
            &["/Users/h/Projects/tgym/app.rs"],
            None
        )));
        assert!(!changes(&request(
            "Grep",
            ToolKind::Search,
            &["../../tgym"],
            None
        )));
        for command in [
            "cat /Users/h/Projects/tgym/README.md",
            "ls -la /Users/h/Projects/tgym",
            "cp -R /Users/h/Projects/tgym /tmp/tgym-copy",
            "cp -a /Users/h/Projects/tgym/src ../copy",
            "ls /Users/h/Projects/tgym-old",
            "cargo test",
        ] {
            assert!(!changes(&bash(command)), "{command}");
        }
        // A file that only names the folder in its text is no change of it.
        let mut write = request("Write", ToolKind::Edit, &["docs/a.md"], None);
        write.input = serde_json::json!({"file_path": "docs/a.md", "content": "see /Users/h/Projects/tgym/x"});
        assert!(!changes(&write));
        // A longer name, Ovra's own tools, and nothing walled go on.
        assert!(!changes(&request(
            "Edit",
            ToolKind::Edit,
            &["/Users/h/Projects/tgym-old/a"],
            None
        )));
        assert!(!changes(&request(
            "mcp__ovra__start_task",
            ToolKind::Other,
            &["/Users/h/Projects/tgym"],
            None
        )));
        assert!(
            changed(
                &[],
                cwd,
                &request("Edit", ToolKind::Edit, &["/Users/h/Projects/tgym/a"], None)
            )
            .is_empty()
        );
    }

    #[test]
    fn a_long_chain_of_cds_stays_quick_and_still_finds_the_change() {
        let walled = ["/Users/h/Projects/tgym".to_owned()];
        let cwd = Path::new("/Users/h/Projects/spark/ios");
        let cds: Vec<String> = (0..40).map(|i| format!("cd d{i}")).collect();
        let command = format!("{}; rm -rf ../../tgym/src", cds.join("; "));
        let call = request("Bash", ToolKind::Execute, &[], Some(&command));
        assert_eq!(changed(&walled, cwd, &call), ["/Users/h/Projects/tgym"]);
    }

    #[test]
    fn only_a_counting_write_rule_for_that_very_project_lets_changes_run() {
        let root = "/Users/h/Projects/tgym";
        let rule = |pattern: &str, action| PolicyRule {
            tool: crate::policy::folders::WRITE_FOLDER.to_owned(),
            pattern: Some(pattern.to_owned()),
            action,
            exact: false,
            from_approval: true,
            added_ms: None,
        };
        let policy = |rules: Vec<PolicyRule>| Policy {
            rules,
            ..Policy::default()
        };
        let offered = always(&Policy::default(), root).expect("kept");
        let mine = policy(vec![offered]);
        assert!(allowed(&mine, root, true));
        // Not where auto rules do not count.
        assert!(!allowed(&mine, root, false));
        // A folder holding it, one inside it, or none: not for this project.
        for other in ["/Users/h/Projects", "/Users/h/Projects/tgym/docs"] {
            assert!(
                !allowed(&policy(vec![rule(other, PolicyAction::Auto)]), root, true),
                "{other}"
            );
        }
        assert!(!allowed(&Policy::default(), root, true));
        // A deny there, around it or inside it wins, and nothing is offered.
        for deny in [root, "/Users/h/Projects", "/Users/h/Projects/tgym/src"] {
            let mut both = mine.clone();
            both.rules.push(rule(deny, PolicyAction::Deny));
            assert!(!allowed(&both, root, true), "{deny}");
            assert_eq!(always(&both, root), None, "{deny}");
        }
    }
}
