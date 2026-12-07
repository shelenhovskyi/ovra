//! Branch merges a task asks for (`docs/specs/task-git.md`): the merge
//! commit of two branches, the commit of conflicts an agent resolved in its
//! worktree, and moving a local branch to it.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{BranchMerge, MergeOutcome, Resolve, Result};

use crate::git::{self, Git, TempIndex};
use crate::pick;

fn conflict(what: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, what)
}

/// The commit of local branch `name`.
fn local(root: &Path, name: &str) -> Result<String> {
    git::commit_id(root, &format!("refs/heads/{name}")).map_err(|_| {
        ProtocolError::new(
            ErrorCode::NotFound,
            format!("there is no local branch {name}"),
        )
    })
}

/// The commit of `name`: a local branch, else a remote one (`origin/x`).
fn branch(root: &Path, name: &str) -> Result<String> {
    local(root, name)
        .or_else(|_| git::commit_id(root, &format!("refs/remotes/{name}")))
        .map_err(|_| ProtocolError::new(ErrorCode::NotFound, format!("there is no branch {name}")))
}

/// Whether commit `old` is in the history of `new`.
fn holds(root: &Path, old: &str, new: &str) -> Result<bool> {
    let out = Git::new(root, "merge-base")
        .args(["--is-ancestor", old, new])
        .output()?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(git::internal(format!(
            "git merge-base: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))),
    }
}

pub(crate) fn merge(
    root: &Path,
    into: &str,
    from: &str,
    message: &str,
    stop: &AtomicBool,
) -> Result<BranchMerge> {
    at_top(root)?;
    let ours = local(root, into)?;
    let theirs = branch(root, from)?;
    let done = |outcome| BranchMerge {
        into: ours.clone(),
        from: theirs.clone(),
        outcome,
    };
    if holds(root, &theirs, &ours)? {
        return Ok(done(MergeOutcome::UpToDate));
    }
    let (tree, conflicts) = pick::merge_tree(root, None, &ours, &theirs, stop)?;
    if conflicts.is_empty() {
        let commit = pick::commit_tree(root, &tree, &[&ours, &theirs], message, None, stop)?;
        return Ok(done(MergeOutcome::Commit(commit)));
    }
    let whole = pick::unmarked(root, &tree, &conflicts)?;
    Ok(done(MergeOutcome::Conflicts {
        tree,
        conflicts,
        whole,
    }))
}

/// The mode and blob of `path` in `tree`; `None` where it has no blob.
fn entry(root: &Path, tree: &str, path: &str) -> Result<Option<(String, String)>> {
    // `<mode> <type> <id>\t<path>`.
    let listed = Git::new(root, "ls-tree")
        .args(["-z", tree, "--", path])
        .run()?;
    let listed = String::from_utf8_lossy(&listed);
    let Some((meta, _)) = listed.trim_end_matches('\0').split_once('\t') else {
        return Ok(None);
    };
    let mut meta = meta.split(' ');
    match (meta.next(), meta.next(), meta.next()) {
        (Some(mode), Some("blob"), Some(id)) => Ok(Some((mode.to_owned(), id.to_owned()))),
        (Some(_), Some(_), Some(_)) => Err(conflict(format!(
            "{path} is not a file in the resolved worktree"
        ))),
        _ => Err(git::internal(format!("git ls-tree printed {listed:?}"))),
    }
}

/// Whether `text` still holds a line git's conflict markers start.
fn marked(text: &[u8]) -> bool {
    text.split(|b| *b == b'\n')
        .any(|line| line.starts_with(b"<<<<<<<") || line.starts_with(b">>>>>>>"))
}

pub(crate) fn commit_resolved(root: &Path, resolve: &Resolve, stop: &AtomicBool) -> Result<String> {
    at_top(root)?;
    let Resolve {
        tree,
        resolved,
        paths,
        parents,
        message,
    } = resolve;
    let mut entries = String::new();
    let mut still = Vec::new();
    for path in paths {
        let path = path.as_str();
        // Each entry ends in NUL: a name may hold no record of its own.
        if path.contains(['\n', '\r', '\0']) {
            return Err(conflict(format!("{path:?} is not a name Ovra commits")));
        }
        let Some((mode, id)) = entry(root, resolved, path)? else {
            entries.push_str(&format!("0 {}\t{path}\0", "0".repeat(40)));
            continue;
        };
        // A plain file keeps the merge's mode (a resolution never makes a
        // file runnable); a link only as the merge had it, same target.
        let was = entry(root, tree, path)?;
        let mode = match (mode.as_str(), &was) {
            ("100644" | "100755", Some((m, _))) if m == "100755" => "100755",
            ("100644" | "100755", _) => "100644",
            ("120000", Some((m, before))) if m == "120000" && *before == id => "120000",
            _ => {
                return Err(conflict(format!(
                    "{path} is not a plain file in the resolved worktree"
                )));
            }
        };
        let text = Git::new(root, "cat-file").args(["blob", &id]).run()?;
        if marked(&text) {
            still.push(path.to_owned());
        }
        entries.push_str(&format!("{mode} {id}\t{path}\0"));
    }
    if !still.is_empty() {
        return Err(conflict(format!(
            "these files still hold conflict markers: {}",
            still.join(", ")
        )));
    }
    let index = TempIndex::empty(root)?;
    Git::without_hooks(root, "read-tree")
        .index(&index)
        .arg(tree)
        .run()?;
    Git::without_hooks(root, "update-index")
        .index(&index)
        .args(["-z", "--index-info"])
        .input(entries)
        .run()?;
    let merged = Git::without_hooks(root, "write-tree")
        .index(&index)
        .text()?;
    let parents: Vec<&str> = parents.iter().map(String::as_str).collect();
    pick::commit_tree(root, &merged, &parents, message, None, stop)
}

/// The worktrees of `root`'s repository by the branch they have checked
/// out: `(path, refs/heads/...)`.
fn checked_out(root: &Path) -> Result<Vec<(PathBuf, String)>> {
    let out = Git::new(root, "worktree")
        .args(["list", "--porcelain", "-z"])
        .run()?;
    let mut found = Vec::new();
    let mut path = None;
    for field in git::fields(&out) {
        if let Some(p) = field.strip_prefix("worktree ") {
            path = Some(PathBuf::from(p));
        } else if let (Some(b), Some(p)) = (field.strip_prefix("branch "), &path) {
            found.push((p.clone(), b.to_owned()));
        }
    }
    Ok(found)
}

fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Ovra checks what a merge changes from the project's folder: one below
/// its repository's top would miss files above it.
fn at_top(root: &Path) -> Result<()> {
    if git::dirs(root)?.prefix.is_empty() {
        return Ok(());
    }
    Err(conflict(
        "merging branches needs the project at the top of its repository",
    ))
}

pub(crate) fn advance(root: &Path, branch: &str, old: &str, new: &str) -> Result<()> {
    at_top(root)?;
    if local(root, branch)? != old {
        return Err(conflict(format!(
            "{branch} moved meanwhile; nothing changed"
        )));
    }
    if !holds(root, old, new)? {
        return Err(conflict(format!(
            "the new commit does not hold {branch}'s head; nothing changed"
        )));
    }
    let name = format!("refs/heads/{branch}");
    let top = git::dirs(root)?.top;
    let holder = checked_out(root)?
        .into_iter()
        .find(|(_, b)| *b == name)
        .map(|(p, _)| p);
    match holder {
        Some(path) if same(&path, &top) => {
            // The person's own checkout: git keeps their uncommitted
            // changes, or refuses before it touches a file.
            let on = Git::new(root, "symbolic-ref").args(["-q", "HEAD"]).text();
            if on.ok().as_deref() != Some(name.as_str()) {
                return Err(conflict(format!(
                    "the project folder left {branch} meanwhile; nothing changed"
                )));
            }
            let out = Git::without_hooks(root, "merge")
                .args(["--ff-only", "--no-autostash", "--no-stat", "--quiet", new])
                .output()?;
            if !out.status.success() {
                let why = String::from_utf8_lossy(&out.stderr);
                return Err(conflict(format!(
                    "{branch} is checked out in the project folder and git did not move it: {}",
                    why.trim()
                )));
            }
            git::forget(root);
            Ok(())
        }
        Some(path) => Err(conflict(format!(
            "{branch} is checked out in {}; nothing changed",
            path.display()
        ))),
        None => {
            Git::without_hooks(root, "update-ref")
                .args(["-m", "ovra: merge", &name, new, old])
                .run()?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
