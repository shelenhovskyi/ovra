//! The git facts of the Coordinator's answer (`docs/specs/coordinator-answers.md`):
//! the project's local branches and how HEAD stands next to the branch it
//! most likely started from, read through the git service, so a question
//! such as "how is this branch different from develop?" needs no command.

use std::fmt::Write as _;
use std::path::PathBuf;

use crate::Core;
use crate::protocol::git::BranchInfo;
use crate::provenance::escaped;
use crate::services::Compared;
use crate::untrusted::untrusted;

/// Names a branch that others start from, in the order a tie is settled.
const BASES: [&str; 6] = ["develop", "development", "dev", "main", "master", "trunk"];

/// The most branches listed by name.
const MAX_BRANCHES: usize = 12;

/// The lines after the `Git:` line; nothing outside a repository or when
/// git cannot say.
pub(super) async fn lines(core: &Core, root: &str) -> String {
    let git = core.git_service();
    let root = PathBuf::from(root);
    let Ok(branches) = git.branches(root.clone()).await else {
        return String::new();
    };
    if branches.is_empty() {
        return String::new();
    }
    let mut out = branch_line(&branches);
    let mut best: Option<(usize, &str, Compared)> = None;
    for branch in &branches {
        let Some(rank) = BASES.iter().position(|b| *b == branch.name) else {
            continue;
        };
        if branch.current {
            continue;
        }
        let Ok(Some(compared)) = git.compare(root.clone(), branch.name.clone()).await else {
            continue;
        };
        // The branch HEAD left last: the fewest commits of its own.
        let closer = best
            .as_ref()
            .is_none_or(|(r, _, b)| (compared.ahead, rank) < (b.ahead, *r));
        if closer {
            best = Some((rank, &branch.name, compared));
        }
    }
    if let Some((_, base, compared)) = best {
        out.push_str(&compared_lines(base, &compared));
    }
    out
}

fn branch_line(branches: &[BranchInfo]) -> String {
    let named: Vec<String> = branches
        .iter()
        .take(MAX_BRANCHES)
        .map(|b| {
            let mut name = escaped(&b.name);
            match (&b.upstream, b.current) {
                (Some(up), true) => write!(name, " (current, upstream {})", escaped(up)),
                (None, true) => write!(name, " (current)"),
                (Some(up), false) => write!(name, " (upstream {})", escaped(up)),
                (None, false) => Ok(()),
            }
            .ok();
            name
        })
        .collect();
    let more = branches.len().saturating_sub(MAX_BRANCHES);
    let more = if more > 0 {
        format!(", and {more} more")
    } else {
        String::new()
    };
    format!(
        "Local branches, latest commit first: {}{more}\n",
        named.join(", ")
    )
}

fn compared_lines(base: &str, compared: &Compared) -> String {
    let base = escaped(base);
    let mut out = format!(
        "Next to branch {base}: {} commits ahead, {} behind.\n",
        compared.ahead, compared.behind
    );
    if !compared.commits.is_empty() {
        out.push_str(&format!("Commits {base} does not have, newest first:\n"));
        for commit in &compared.commits {
            writeln!(out, "- {}", untrusted("commit", &commit.summary)).ok();
        }
        let more = (compared.ahead as usize).saturating_sub(compared.commits.len());
        if more > 0 {
            writeln!(out, "- and {more} more").ok();
        }
    }
    if !compared.files.is_empty() {
        let files: Vec<String> = compared.files.iter().map(|f| escaped(f)).collect();
        let more = if compared.more_files > 0 {
            format!(", and {} more", compared.more_files)
        } else {
            String::new()
        };
        writeln!(
            out,
            "Files changed since it left {base}: {}{more}",
            files.join(", ")
        )
        .ok();
    }
    out
}
