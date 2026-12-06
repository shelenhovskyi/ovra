//! Build output in a worktree whose work the person decided
//! (`docs/specs/worktree-setup.md`, "Disk use"): ignored folders that a
//! build makes again, such as `target` or SwiftPM's `.build`, go at once,
//! while the copy itself stays until its task ends.

use std::fs;
use std::path::Path;

use ovra_core::services::{IncludedFile, Result};

use crate::git::{self, Git};

/// Folder names that only ever hold build output: a build makes them again,
/// and no setup step or person keeps work there. Dependencies a setup
/// installs (`node_modules`, `.venv`, `Pods`) are not among them.
const BUILT: &[&str] = &[
    ".build",
    "target",
    "DerivedData",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".gradle",
    ".parcel-cache",
];

/// Removes the ignored folders under `dir` named in [`BUILT`], except those
/// `.worktreeinclude` put there, and Xcode's build folders of projects in
/// `dir`; never through a symbolic link. Answers the folders removed,
/// relative to `dir`, then Xcode's by name.
pub(crate) fn drop_built(dir: &Path, included: &[IncludedFile]) -> Result<Vec<String>> {
    let out = Git::new(dir, "status")
        .args(["--porcelain=v1", "-z", "--ignored=matching"])
        .args(["--untracked-files=normal"])
        .run()?;
    // Folders cloned in without a `.worktreeinclude` are Ovra's warm start,
    // not the person's choice: build output like any other.
    let listed = dir.join(".worktreeinclude").exists();
    let mut removed = Vec::new();
    let ignored = git::fields(&out).filter_map(|f| f.strip_prefix("!! ").map(str::to_owned));
    for path in ignored {
        let Some(folder) = path.strip_suffix('/') else {
            continue;
        };
        let built = folder
            .rsplit('/')
            .next()
            .is_some_and(|name| BUILT.contains(&name));
        let copied = listed
            && included.iter().any(|c| {
                let copied = c.path.trim_end_matches('/');
                copied == folder || folder.starts_with(&format!("{copied}/"))
            });
        if !built || copied || !real_folders(dir, folder) {
            continue;
        }
        // `remove_dir_all` removes a link inside it, not what it points to.
        if fs::remove_dir_all(dir.join(folder)).is_ok() {
            removed.push(folder.to_owned());
        }
    }
    if let Some(derived) = crate::xcode::derived_data() {
        removed.extend(crate::xcode::drop_derived(dir, &derived));
    }
    Ok(removed)
}

/// Whether every part of `path` under `dir` is a folder, not a link.
fn real_folders(dir: &Path, path: &str) -> bool {
    let mut at = dir.to_path_buf();
    path.split('/').all(|part| {
        if part.is_empty() || part == "." || part == ".." {
            return false;
        }
        at.push(part);
        fs::symlink_metadata(&at).is_ok_and(|m| m.is_dir())
    })
}

#[cfg(test)]
mod tests {
    use super::drop_built;
    use crate::tests::{Repo, put};
    use ovra_core::services::IncludedFile;

    #[test]
    fn build_output_goes_and_dependencies_sources_and_links_stay() {
        let repo = Repo::new(&[
            (
                ".gitignore",
                "target/\n.build/\nnode_modules/\nout/\nlinked/\n",
            ),
            ("src/a.rs", "a\n"),
            (".worktreeinclude", "cloned/\n"),
        ]);
        let dir = &repo.root;
        put(dir, "target/debug/app", "bin");
        put(dir, "app/.build/dd/x.o", "obj");
        put(dir, "node_modules/x/index.js", "dep");
        put(dir, "out/report.txt", "kept");
        put(dir, "cloned/target/keep", "from the main checkout");
        let outside = repo.tmp.path().join("outside");
        put(&outside, ".build/precious", "not in the copy");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, dir.join("linked")).unwrap_or_else(|e| panic!("{e}"));
        let included = vec![IncludedFile {
            path: "cloned/".into(),
            bytes: 0,
            hash: String::new(),
        }];

        let mut removed = drop_built(dir, &included).unwrap_or_else(|e| panic!("{e:?}"));
        removed.sort();
        assert_eq!(removed, vec!["app/.build", "target"]);
        assert!(!dir.join("target").exists());
        assert!(dir.join("node_modules/x/index.js").exists());
        assert!(dir.join("out/report.txt").exists());
        assert!(dir.join("cloned/target/keep").exists());
        assert!(dir.join("src/a.rs").exists());
        assert!(outside.join(".build/precious").exists());
    }

    #[test]
    fn without_a_list_cloned_build_output_goes_too() {
        let repo = Repo::new(&[(".gitignore", "target/\nnode_modules/\n")]);
        let dir = &repo.root;
        put(dir, "target/debug/app", "bin");
        put(dir, "node_modules/x/index.js", "dep");
        let cloned = |path: &str| IncludedFile {
            path: path.into(),
            bytes: 0,
            hash: String::new(),
        };
        let included = vec![cloned("target/"), cloned("node_modules/")];
        let removed = drop_built(dir, &included).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(removed, vec!["target"]);
        assert!(dir.join("node_modules/x/index.js").exists());
    }
}
