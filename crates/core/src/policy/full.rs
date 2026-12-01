//! Full access (ADR 0019, AC5): every call runs unasked except the
//! "Always asks" list, which holds at every level: keys and passwords, a
//! push (Ovra's own push asks for anything beyond the task's branch, and
//! `gh` and the like push with the person's login), Ovra's rules, data and
//! settings and the agents' own settings, and folders whose rules the
//! person made stricter than "Read and write". The person's deny and ask
//! rules decide first ([`super::decide`]).
//!
//! The checks are lexical, as every rule's are: they catch a path or a
//! glob the shell may expand to one, not one a variable or a script
//! builds. Full access is a level the person chose with a risk sentence.

use std::path::{Component, Path};

use crate::protocol::agents::{ToolCall, ToolKind};
use crate::protocol::policy::{Policy, PolicyAction};

/// The rule name full access decides by, in the activity log.
pub(crate) const FULL_ACCESS_RULE: &str = "full access";

/// Programs that push or change a forge with the person's own login.
const FORGE_PROGRAMS: [&str; 3] = ["gh", "hub", "glab"];

/// What full access keeps asking about, beyond the fixed list: the
/// project's folder rules and Ovra's data folder.
pub(crate) struct Guard<'a> {
    pub(crate) policy: &'a Policy,
    /// Ovra's own data: the project list, rules, sessions, secrets and
    /// the workers' copies (one of which may be the session's own).
    pub(crate) data_dir: Option<&'a Path>,
}

/// Whether full access runs `call` of `tool`, in a session working in
/// `work_dir`, without asking.
pub(crate) fn allows(guard: &Guard<'_>, tool: &str, call: &ToolCall, work_dir: &Path) -> bool {
    // Ovra's own push and key tools keep their own questions.
    if tool == super::PUSH_TOOL || tool == super::keys::KEY_TOOL {
        return false;
    }
    let changes = matches!(
        call.kind,
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move
    );
    let paths_ok = call.paths.iter().all(|p| {
        let path = Named {
            text: p,
            shell: false,
        };
        !always_asks(guard, work_dir, &path, changes)
    });
    match call.kind {
        ToolKind::Execute => call
            .command
            .as_deref()
            .is_some_and(|c| paths_ok && !always_asks_command(guard, work_dir, c)),
        ToolKind::Other => false,
        _ => paths_ok,
    }
}

/// A path a call names: a tool's path, or a word of a shell command,
/// where `*`, `?`, `[` and `{` are wildcards.
struct Named<'a> {
    text: &'a str,
    shell: bool,
}

impl Named<'_> {
    fn is_glob(&self) -> bool {
        self.shell && self.text.contains(['*', '?', '[', '{'])
    }

    /// Whether this may name `name`, one segment.
    fn fits(&self, segment: &str, name: &str) -> bool {
        let (segment, name) = (super::fold(segment), super::fold(name));
        if self.shell && segment.contains(['*', '?', '[', '{']) {
            super::may_match(&segment, &name)
        } else {
            segment == name
        }
    }

    /// Whether this (a relative one from `work_dir`) may name `folder` or
    /// a path in it. A leading `~` or variable may stand for any folders.
    fn reaches(&self, folder: &Path, work_dir: &Path) -> bool {
        let unix = self.text.replace('\\', "/");
        let target: Vec<String> = names(folder);
        if unix.starts_with(['~', '$', '%']) {
            let rest: Vec<&str> = unix
                .split('/')
                .skip(1)
                .filter(|s| !s.is_empty() && *s != ".")
                .collect();
            if rest.contains(&"..") {
                return true;
            }
            return (1..target.len()).any(|skip| {
                let below = &target[skip..];
                rest.len() >= below.len() && below.iter().zip(&rest).all(|(n, w)| self.fits(w, n))
            });
        }
        let full = work_dir.join(&unix);
        let mut parts: Vec<String> = Vec::new();
        for part in full.components() {
            match part {
                Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
                Component::ParentDir => {
                    parts.pop();
                }
                _ => {}
            }
        }
        parts.len() >= target.len() && target.iter().zip(&parts).all(|(n, w)| self.fits(w, n))
    }
}

fn names(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

/// A key or password file, an agent's own settings anywhere, Ovra's data
/// outside the session's own folder, or (for a change) one of Ovra's or
/// an agent's protected files in the folder, or a path in a folder whose
/// rules let agents read but not write there.
fn always_asks(guard: &Guard<'_>, work_dir: &Path, path: &Named<'_>, changes: bool) -> bool {
    let unix = path.text.replace('\\', "/");
    let bare = unix.strip_prefix("./").unwrap_or(&unix);
    let inside = (!bare.starts_with(['~', '$', '%']))
        .then(|| super::inside(work_dir, Path::new(bare)))
        .flatten();
    let named = inside.clone().unwrap_or_else(|| bare.to_owned());
    let protected = |p: &str| {
        if path.is_glob() {
            crate::protected::may_change(p)
        } else {
            crate::protected::changes(p, None)
        }
    };
    crate::context::may_name_secret(&named)
        || agent_state(path)
        || guard
            .data_dir
            .is_some_and(|data| path.reaches(data, work_dir) && inside.is_none())
        || (changes
            && (inside
                .as_deref()
                .is_some_and(|p| !p.is_empty() && protected(p))
                || read_only_folder(guard.policy, work_dir, path)))
}

/// Whether `path` may name a folder (or a path in it) that a folder rule
/// lets agents read but not write: "Read only" or "Read, ask before
/// writing". A "Read and write" folder in it frees a path inside that.
fn read_only_folder(policy: &Policy, work_dir: &Path, path: &Named<'_>) -> bool {
    let rules = || {
        policy.rules.iter().filter(|r| {
            r.tool == super::folders::READ_FOLDER || r.tool == super::folders::WRITE_FOLDER
        })
    };
    let writable = |folder: &str| {
        let write = |action: PolicyAction| {
            rules().any(|r| {
                r.tool == super::folders::WRITE_FOLDER
                    && r.action == action
                    && r.pattern.as_deref() == Some(folder)
            })
        };
        write(PolicyAction::Auto) && !write(PolicyAction::Deny)
    };
    rules()
        .filter_map(|r| r.pattern.as_deref())
        .filter(|folder| !writable(folder))
        .any(|folder| {
            path.reaches(Path::new(folder), work_dir)
                && !(!path.is_glob()
                    && rules()
                        .filter_map(|r| r.pattern.as_deref())
                        .filter(|w| writable(w))
                        .any(|w| {
                            super::folders::within(Path::new(folder), work_dir, w).is_some()
                                && super::folders::within(Path::new(w), work_dir, path.text)
                                    .is_some()
                        }))
        })
}

/// Whether `path` names an agent's own state folder or file anywhere.
fn agent_state(path: &Named<'_>) -> bool {
    path.text.replace('\\', "/").split('/').any(|seg| {
        let seg = seg.to_ascii_lowercase();
        crate::protected::AGENT_STATE_IN_HOME.iter().any(|state| {
            if !(path.shell && seg.contains(['*', '?', '[', '{'])) {
                return seg.starts_with(state);
            }
            // A name that starts with the state's: the glob's fixed start
            // and the state's name can be one another's start. Every
            // state's name starts with a dot, which `*` does not match.
            let head = &seg[..seg.find(['*', '?', '[', '{']).unwrap_or(seg.len())];
            seg.starts_with(['[', '{'])
                || (!head.is_empty() && (head.starts_with(state) || state.starts_with(head)))
        })
    })
}

/// A command that pushes, names a secret, an agent's settings, Ovra's
/// rules or data or a folder agents may not write, or leaves the folder
/// with `cd`: those still ask.
fn always_asks_command(guard: &Guard<'_>, work_dir: &Path, command: &str) -> bool {
    if super::offer::refused(command) == Some(crate::protocol::permissions::AlwaysRefused::Secret) {
        return true;
    }
    let words: Vec<String> = command
        .split(|c: char| {
            c.is_whitespace() || matches!(c, ';' | '&' | '|' | '<' | '>' | '(' | ')' | '`' | '=')
        })
        .filter(|w| !w.is_empty())
        .map(|w| {
            w.chars()
                .filter(|c| !matches!(c, '"' | '\'' | '\\'))
                .collect()
        })
        .collect();
    let programs = |w: &String| super::program(w);
    // Any git push: Ovra's own push asks beyond the task's branch. A
    // forge's own tool acts with the person's login.
    let git = words.iter().any(|w| programs(w).iter().any(|n| n == "git"));
    let pushes = git
        && words
            .iter()
            .any(|w| matches!(w.as_str(), "push" | "send-pack" | "http-push"));
    let forge = words.iter().any(|w| {
        programs(w)
            .iter()
            .any(|n| FORGE_PROGRAMS.contains(&n.as_str()))
    });
    // Relative paths after a `cd` are read from the session's folder: a
    // `cd` stays in it.
    let leaves = command
        .split([';', '&', '|', '(', ')', '`', '\n'])
        .any(|part| {
            let words: Vec<&str> = part.split_whitespace().collect();
            words.iter().enumerate().any(|(i, w)| {
                let w = w.trim_matches(['"', '\'']);
                if w == "popd" {
                    return true;
                }
                if !matches!(w, "cd" | "pushd" | "chdir") {
                    return false;
                }
                let Some(to) = words.get(i + 1).map(|t| t.trim_matches(['"', '\''])) else {
                    return true;
                };
                to.starts_with(['~', '$', '%', '-'])
                    || to.contains(['*', '?', '[', '{', '\\'])
                    || super::inside(work_dir, Path::new(to)).is_none()
            })
        });
    pushes
        || forge
        || leaves
        || words.iter().any(|w| {
            let word = Named {
                text: w,
                shell: true,
            };
            always_asks(guard, work_dir, &word, true)
        })
}

#[cfg(test)]
mod tests;
