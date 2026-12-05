//! The project's secret files (`.env`, keys: [`ovra_core::names_secret`]),
//! which formatters, linters and extensions' language servers never read:
//! their sandbox covers them ([`ServerProfile::hide`]). Their output can
//! end up in a file the person saves, so a secret they read could too.
//!
//! An extension's language server is looked through once, when it
//! starts: a secret file made later stays readable to it until it starts
//! again.
//!
//! [`ServerProfile::hide`]: ovra_core::services::ServerProfile

use std::fs;
use std::path::{Path, PathBuf};

use ovra_core::protected::COPIES_DIR;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::Result;

/// Folders not looked through when they are what their name says:
/// installed packages and build output, which are not the person's
/// secrets and hold most of a project's files. A `target` or `.venv`
/// that is not (no `CACHEDIR.TAG`, no `Cargo.toml` beside it, no
/// `pyvenv.cfg`) is looked through like any folder.
fn skipped(dir: &Path, name: &str) -> bool {
    match name {
        "node_modules" | "__pycache__" => true,
        "target" => {
            dir.join("CACHEDIR.TAG").is_file()
                || dir.parent().is_some_and(|p| p.join("Cargo.toml").is_file())
        }
        ".venv" => dir.join("pyvenv.cfg").is_file(),
        _ => false,
    }
}

/// The walk stops after this many entries and runs nothing: what it did
/// not see would stay readable.
const WALK_LIMIT: usize = 200_000;

/// A folder the walk cannot read is one the program, run as the same
/// person, cannot read either; any other error leaves it unchecked.
fn unreadable(error: &std::io::Error, path: &Path) -> Result<()> {
    match error.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!(
                "could not check {} for secret files ({error}), so formatters and linters do not run",
                path.display()
            ),
        )),
    }
}

/// Every secret file and folder under `root`, and each link whose name or
/// target's name is a secret's, without entering them; the task copies
/// (`.ovra-copies`, the project again) as a whole. Of a git folder at any
/// depth, its config files and its submodules' git folders (remote URLs
/// may hold tokens).
pub(crate) fn in_project(root: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let copies = root.join(COPIES_DIR);
    if fs::symlink_metadata(&copies).is_ok() {
        found.push(copies.clone());
    }
    let mut stack = vec![(root.to_path_buf(), String::new())];
    let mut seen = 0;
    while let Some((dir, rel)) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                unreadable(&e, &dir)?;
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    unreadable(&e, &dir)?;
                    continue;
                }
            };
            seen += 1;
            if seen > WALK_LIMIT {
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    format!(
                        "the project holds more than {WALK_LIMIT} files, too many to check for secret files, so formatters and linters do not run"
                    ),
                ));
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let path = entry.path();
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(e) => {
                    unreadable(&e, &path)?;
                    continue;
                }
            };
            if path == copies {
                continue;
            }
            if name == ".git" {
                if kind.is_dir() {
                    git_configs(&path, &mut found);
                }
            } else if ovra_core::names_secret(&rel) || (kind.is_symlink() && leads_to_secret(&path))
            {
                found.push(path);
            } else if kind.is_dir() && !skipped(&path, &name) {
                stack.push((path, rel));
            }
        }
    }
    found.sort();
    Ok(found)
}

/// The git folder `git`'s own config files, and its `modules` (the
/// submodules' git folders, named by their paths at any depth) as a whole.
fn git_configs(git: &Path, found: &mut Vec<PathBuf>) {
    for name in ["config", "config.worktree", "modules"] {
        let path = git.join(name);
        if fs::symlink_metadata(&path).is_ok() {
            found.push(path);
        }
    }
}

/// Whether the link at `path` leads to a file or folder named as a secret.
fn leads_to_secret(path: &Path) -> bool {
    fs::canonicalize(path).is_ok_and(|target| {
        target
            .file_name()
            .is_some_and(|name| ovra_core::names_secret(&name.to_string_lossy()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, "x").expect("write");
    }

    #[test]
    fn finds_secret_files_and_folders_but_not_templates_or_packages() {
        let dir = tempfile::tempdir().expect("tmp");
        let root = dir.path();
        for rel in [
            ".env",
            ".env.local",
            ".env.example",
            "app/server.key",
            "app/main.ts",
            "deploy/secrets/db.txt",
            "node_modules/pkg/.env",
            ".git/config",
            ".git/HEAD",
            ".git/modules/lib/config",
            ".git/modules/vendor/lib/config",
            "vendor/clone/.git/config",
            "rust/Cargo.toml",
            "rust/target/.env",
            "infra/target/prod.tfvars",
            ".ovra-copies/t1/.env",
            "src/lib.rs",
        ] {
            write(root, rel);
        }
        let found: Vec<PathBuf> = in_project(root)
            .expect("walk")
            .into_iter()
            .map(|p| p.strip_prefix(root).expect("inside").to_path_buf())
            .collect();
        let names: Vec<PathBuf> = [
            ".env",
            ".env.local",
            ".git/config",
            ".git/modules",
            ".ovra-copies",
            "app/server.key",
            "deploy/secrets",
            "infra/target/prod.tfvars",
            "vendor/clone/.git/config",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(found, names);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_secret_counts_whatever_its_name() {
        let dir = tempfile::tempdir().expect("tmp");
        let root = dir.path();
        write(root, "private/.env");
        write(root, "notes.txt");
        std::os::unix::fs::symlink(root.join("private/.env"), root.join("settings.txt"))
            .expect("link");
        std::os::unix::fs::symlink(root.join("notes.txt"), root.join("readme.txt")).expect("link");
        let found = in_project(root).expect("walk");
        assert_eq!(
            found,
            [root.join("private/.env"), root.join("settings.txt")]
        );
    }
}
