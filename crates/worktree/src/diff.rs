//! `changes` and `patch`: a commit against the working tree, untracked files
//! included, through a tree written from a temporary index.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use ovra_services::path::RelPath;
use ovra_services::protocol::review::ChangeKind;
use ovra_services::{Delta, Result};

use crate::git::{self, Git, TempIndex, internal};

pub(crate) fn changes(dir: &Path, base: &str) -> Result<Vec<Delta>> {
    diff(dir, base, &git::working_tree(dir)?)
}

/// What differs between two commits or trees; the working tree is not read.
pub(crate) fn diff(dir: &Path, from: &str, to: &str) -> Result<Vec<Delta>> {
    let out = diff_tree(dir, &["--raw", "--numstat"], from, to)?;
    parse(&out)
}

/// The diffs last read, by folder, kind and the two object ids.
type Read = HashMap<(PathBuf, &'static [&'static str], String, String), Vec<u8>>;

/// Diffs kept at most; past that the oldest go all at once.
const KEPT: usize = 64;
/// A longer diff is read again each time instead of kept.
const KEPT_BYTES: usize = 256 * 1024;

/// `git diff-tree -r -z -M --relative <kind> from to`. Between two object
/// ids the diff never changes, as they name contents, so it is read once:
/// every `review.list` diffs each open item's snapshot against its base,
/// and an unchanged worktree gives the same tree again. A branch name or
/// other ref can move, so its diff is always read.
fn diff_tree(dir: &Path, kind: &'static [&'static str], from: &str, to: &str) -> Result<Vec<u8>> {
    static READ: OnceLock<Mutex<Read>> = OnceLock::new();
    let read = || {
        READ.get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    };
    let ids = is_id(from) && is_id(to);
    // A snapshot against its own tree, or the same tree twice: no git
    // needed to know that nothing differs.
    if ids && git::tree_of(dir, from) == git::tree_of(dir, to) {
        return Ok(Vec::new());
    }
    let key = ids.then(|| (dir.to_path_buf(), kind, from.to_owned(), to.to_owned()));
    if let Some(out) = key.as_ref().and_then(|key| read().get(key).cloned()) {
        return Ok(out);
    }
    let out = Git::new(dir, "diff-tree")
        .args(["-r", "-z", "-M"])
        .args(kind)
        .arg("--relative")
        .args(["--end-of-options", from, to])
        .run()?;
    if let Some(key) = key.filter(|_| out.len() <= KEPT_BYTES) {
        let mut read = read();
        if read.len() >= KEPT {
            read.clear();
        }
        read.insert(key, out.clone());
    }
    Ok(out)
}

/// A full object id (SHA-1 or SHA-256), which names fixed contents.
fn is_id(rev: &str) -> bool {
    matches!(rev.len(), 40 | 64) && rev.bytes().all(|b| b.is_ascii_hexdigit())
}

/// One diff for any number of files, in a fixed number of git calls: a tree
/// that is `base` with just `paths` (and the old side of their renames)
/// taken from the working tree, diffed against `base`. No path list ever
/// goes on a command line, which Windows limits to 32k characters.
pub(crate) fn patch(dir: &Path, base: &str, paths: &[RelPath]) -> Result<String> {
    if paths.is_empty() {
        return Ok(String::new());
    }
    let (base, picked) = picked(dir, base, paths)?;
    let out = Git::new(dir, "diff-tree")
        .args(["-p", "-M", "--relative"])
        .args([&base, &picked])
        .run()?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// The diff of each of `paths` between two commits or trees, from one
/// diff of everything: its raw records tell which file each part is of.
pub(crate) fn patches(
    dir: &Path,
    from: &str,
    to: &str,
    paths: &[RelPath],
) -> Result<BTreeMap<String, String>> {
    let mut patches: BTreeMap<String, String> = paths
        .iter()
        .map(|p| (p.as_str().to_owned(), String::new()))
        .collect();
    if paths.is_empty() {
        return Ok(patches);
    }
    let out = diff_tree(dir, &["--raw", "-p"], from, to)?;
    // Raw records, an empty field (no path is empty), then the patch text.
    let Some(end) = out.windows(2).position(|w| w == b"\0\0") else {
        return Ok(patches);
    };
    let deltas = records(&mut git::fields(&out[..=end]).peekable())?;
    let text = String::from_utf8_lossy(&out[end + 2..]);
    let mut parts = split_files(&text).into_iter();
    for (letter, delta) in deltas {
        // A file that became a symlink, or back, is a deletion and a
        // creation in the patch.
        let count = if letter == 'T' { 2 } else { 1 };
        let part: String = parts.by_ref().take(count).collect();
        if let Some(patch) = patches.get_mut(&delta.path) {
            patch.push_str(&part);
        }
    }
    Ok(patches)
}

/// Patch text split before each `diff --git` header; hunk lines always
/// start with a space, `+`, `-`, `@` or `\\`, so no header hides in them.
fn split_files(text: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = text
        .match_indices("diff --git ")
        .map(|(at, _)| at)
        .filter(|&at| at == 0 || text.as_bytes()[at - 1] == b'\n')
        .collect();
    starts.push(text.len());
    starts.windows(2).map(|w| &text[w[0]..w[1]]).collect()
}

/// `base` as a commit id, and a tree that is `base` with just `paths` (and
/// the old side of their renames) as they are in the working tree.
fn picked(dir: &Path, base: &str, paths: &[RelPath]) -> Result<(String, String)> {
    let base = git::commit_id(dir, base)?;
    let tree = git::working_tree(dir)?;
    let raw = Git::new(dir, "diff-tree")
        .args(["-r", "-z", "-M", "--raw", "--relative"])
        .args([&base, &tree])
        .run()?;
    let mut wanted: BTreeSet<String> = paths.iter().map(|p| p.as_str().to_owned()).collect();
    for delta in parse(&raw)? {
        if let Some(from) = delta.from.filter(|_| wanted.contains(&delta.path)) {
            wanted.insert(from);
        }
    }
    let prefix = git::dirs(dir)?.prefix;
    let wanted: BTreeSet<String> = wanted.into_iter().map(|p| format!("{prefix}{p}")).collect();

    // `<mode> <type> <id>\t<path>` of the wanted files in the working tree;
    // the others are gone there and get a zero mode, which removes them.
    let listing = Git::new(dir, "ls-tree")
        .args(["-r", "-z", "--full-name", &tree])
        .run()?;
    let mut info = Vec::new();
    let mut found = BTreeSet::new();
    for record in git::fields(&listing) {
        if let Some((_, path)) = record.split_once('\t').filter(|(_, p)| wanted.contains(*p)) {
            found.insert(path.to_owned());
            info.extend_from_slice(record.as_bytes());
            info.push(0);
        }
    }
    let zero = "0".repeat(tree.len());
    for gone in wanted.difference(&found) {
        info.extend_from_slice(format!("0 {zero}\t{gone}").as_bytes());
        info.push(0);
    }
    let index = TempIndex::empty(dir)?;
    Git::new(dir, "read-tree").arg(&base).index(&index).run()?;
    Git::new(dir, "update-index")
        .args(["-z", "--index-info"])
        .index(&index)
        .input(info)
        .run()?;
    let picked = Git::new(dir, "write-tree").index(&index).text()?;
    Ok((base, picked))
}

/// Parses `diff-tree -z --raw [--numstat]`: all raw records, then the line
/// counts in the same order. Paths may hold any byte but NUL, so fields are
/// taken by position, never by their look.
fn parse(out: &[u8]) -> Result<Vec<Delta>> {
    let mut fields = git::fields(out).peekable();
    let mut deltas: Vec<Delta> = records(&mut fields)?.into_iter().map(|(_, d)| d).collect();
    for delta in &mut deltas {
        let Some(counts) = fields.next() else { break };
        let mut parts = counts.splitn(3, '\t');
        // Binary files count as `-`.
        let mut count = || parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        delta.additions = count();
        delta.deletions = count();
        if parts.next() == Some("") {
            // A rename: the old and the new path follow as fields.
            fields.next();
            fields.next();
        }
    }
    Ok(deltas)
}

/// The raw records at the start of `fields`, each with its status letter.
fn records(
    fields: &mut std::iter::Peekable<impl Iterator<Item = String>>,
) -> Result<Vec<(char, Delta)>> {
    let malformed = || internal("git diff-tree printed something unexpected");
    let mut deltas = Vec::new();
    while let Some(raw) = fields.next_if(|f| f.starts_with(':')) {
        // `:<old mode> <new mode> <old blob> <new blob> <status>`
        let parts: Vec<&str> = raw.split(' ').collect();
        let status = parts.last().ok_or_else(malformed)?;
        let letter = status.chars().next().ok_or_else(malformed)?;
        let version = match (letter, parts.get(1), parts.get(3)) {
            ('D', ..) | (_, None, _) | (_, _, None) => String::new(),
            (_, Some(mode), Some(blob)) => format!("{mode} {blob}"),
        };
        let mut path = fields.next().ok_or_else(malformed)?;
        let (kind, from) = match letter {
            'A' => (ChangeKind::Added, None),
            'D' => (ChangeKind::Deleted, None),
            'R' | 'C' => {
                let to = fields.next().ok_or_else(malformed)?;
                (ChangeKind::Renamed, Some(std::mem::replace(&mut path, to)))
            }
            _ => (ChangeKind::Modified, None),
        };
        let delta = Delta {
            path,
            kind,
            from,
            additions: 0,
            deletions: 0,
            version,
        };
        deltas.push((letter, delta));
    }
    Ok(deltas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Repo, git, put};

    #[test]
    fn a_diff_between_two_ids_is_read_once_and_a_ref_each_time() {
        let repo = Repo::new(&[("a.txt", "one\n")]);
        let from = git(&repo.root, &["rev-parse", "HEAD"]);
        put(&repo.root, "a.txt", "two\n");
        git(&repo.root, &["commit", "--quiet", "-am", "two"]);
        let to = git(&repo.root, &["rev-parse", "HEAD"]);
        let first = diff(&repo.root, &from, &to).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(first.len(), 1);
        assert!(diff(&repo.root, &from, "HEAD").is_ok());
        // Without the repository only what was kept can still be answered.
        std::fs::rename(repo.root.join(".git"), repo.root.join("gone"))
            .unwrap_or_else(|e| panic!("{e}"));
        let again = diff(&repo.root, &from, &to).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(again.len(), first.len());
        assert_eq!(again[0].path, first[0].path);
        assert!(diff(&repo.root, &from, "HEAD").is_err());
    }

    #[test]
    fn parses_raw_and_numstat_records() {
        let out = [
            ":100644 100644 aaa bbb M",
            "a.rs",
            ":000000 100644 000 ccc A",
            ":odd",
            ":100644 100644 ddd ddd R100",
            "old\tname",
            "new",
            ":100644 000000 eee 000 D",
            "bin",
            "3\t1\ta.rs",
            "1\t0\t:odd",
            "0\t0\t",
            "old\tname",
            "new",
            "-\t-\tbin",
            "",
        ]
        .join("\0");
        let deltas = parse(out.as_bytes()).unwrap_or_default();
        let summary: Vec<_> = deltas
            .iter()
            .map(|d| {
                let from = d.from.as_deref();
                let version = d.version.as_str();
                (
                    d.path.as_str(),
                    d.kind,
                    from,
                    d.additions,
                    d.deletions,
                    version,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("a.rs", ChangeKind::Modified, None, 3, 1, "100644 bbb"),
                (":odd", ChangeKind::Added, None, 1, 0, "100644 ccc"),
                (
                    "new",
                    ChangeKind::Renamed,
                    Some("old\tname"),
                    0,
                    0,
                    "100644 ddd"
                ),
                ("bin", ChangeKind::Deleted, None, 0, 0, ""),
            ]
        );
    }
}
