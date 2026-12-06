//! Xcode's build folders of a worktree (`docs/specs/worktree-setup.md`,
//! "Disk use"). Xcode builds a project into
//! `~/Library/Developer/Xcode/DerivedData/<name>-<hash of its path>`, so
//! every copy of a project gets a folder of its own there, gigabytes that
//! nothing else removes once the copy is gone.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// Where Xcode keeps build folders, unless the person moved it; none
/// besides macOS, and none in tests, which never touch a real home folder.
pub(crate) fn derived_data() -> Option<PathBuf> {
    if cfg!(test) || !cfg!(target_os = "macos") {
        return None;
    }
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join("Library/Developer/Xcode/DerivedData"))
}

/// Removes the folders in `derived` that Xcode made for a project inside
/// the worktree at `dir`, as their `info.plist` says; never through a link.
/// Answers their names.
pub(crate) fn drop_derived(dir: &Path, derived: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(derived) else {
        return Vec::new();
    };
    let tops = tops(dir);
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let folder = entry.path();
        if made_for(&folder, &tops) && fs::remove_dir_all(&folder).is_ok() {
            removed.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    removed
}

/// Xcode's build folders inside `folder`, an ignored folder of the worktree
/// at `dir`, that a build of a project in `dir` made there
/// (`xcodebuild -derivedDataPath build/DerivedData`): `folder` itself or
/// one at most [`DEPTH`] folders down, never through a link.
pub(crate) fn derived_in(dir: &Path, folder: &Path) -> Vec<PathBuf> {
    let tops = tops(dir);
    let mut found = Vec::new();
    let mut level = vec![folder.to_path_buf()];
    for _ in 0..=DEPTH {
        let mut next = Vec::new();
        for at in level {
            if made_for(&at, &tops) {
                found.push(at);
                continue;
            }
            let Ok(entries) = fs::read_dir(&at) else {
                continue;
            };
            next.extend(
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())),
            );
        }
        level = next;
    }
    found
}

/// How deep under an ignored folder Xcode's build folders are looked for.
const DEPTH: usize = 2;

/// `dir` as given and as it really is: Xcode records the path it was
/// given, the link or the real one.
fn tops(dir: &Path) -> Vec<PathBuf> {
    let mut tops = vec![dir.to_path_buf()];
    if let Ok(real) = dir.canonicalize()
        && real != dir
    {
        tops.push(real);
    }
    tops
}

/// Whether `folder`, a real folder, is Xcode's build folder of a project
/// under one of `tops`, as its `info.plist` says.
fn made_for(folder: &Path, tops: &[PathBuf]) -> bool {
    if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let Some(project) = workspace_path(&folder.join("info.plist")) else {
        return false;
    };
    let project = Path::new(&project);
    tops.iter()
        .any(|top| project.starts_with(top) && project != top.as_path())
}

/// `WorkspacePath` of an XML `info.plist`, unescaped; `None` for any other
/// file, a binary one included.
fn workspace_path(plist: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(plist).ok()?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return None;
    }
    // Never through a link or into a FIFO swapped in since the look.
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags};
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        rustix::fs::open(plist, flags, Mode::empty()).map(fs::File::from)
    };
    #[cfg(not(unix))]
    let file = fs::File::open(plist);
    let mut text = String::new();
    file.ok()?.take(64 * 1024).read_to_string(&mut text).ok()?;
    let after = text.split_once("<key>WorkspacePath</key>")?.1;
    let value = after.trim_start().strip_prefix("<string>")?;
    let value = value.split_once("</string>")?.0;
    let value = value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    let plain = Path::new(&value)
        .components()
        .all(|c| !matches!(c, std::path::Component::ParentDir));
    (value.starts_with('/') && plain).then_some(value)
}

// Xcode records absolute Unix paths, which a Windows temp folder is not.
#[cfg(all(test, unix))]
mod tests {
    use super::{derived_in, drop_derived};
    use crate::tests::put;

    fn plist(path: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n\
             \t<key>LastAccessedDate</key>\n\t<date>2026-12-06T10:00:00Z</date>\n\
             \t<key>WorkspacePath</key>\n\t<string>{path}</string>\n</dict>\n</plist>\n"
        )
    }

    #[test]
    fn only_the_copys_own_build_folders_go() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let copy = tmp.path().join("p/.ovra-copies/t1/a&b");
        std::fs::create_dir_all(&copy).unwrap_or_else(|e| panic!("{e}"));
        let derived = tmp.path().join("DerivedData");
        let inside = copy.join("App.xcodeproj").display().to_string();
        let escaped = inside.replace('&', "&amp;");
        put(&derived, "App-aaa/info.plist", &plist(&escaped));
        put(&derived, "App-aaa/Build/x.o", "obj");
        let main = tmp.path().join("p/App.xcodeproj").display().to_string();
        put(&derived, "App-main/info.plist", &plist(&main));
        // A neighbour whose name starts like the copy's.
        let near = format!("{}x/App.xcodeproj", copy.display());
        put(&derived, "App-near/info.plist", &plist(&near));
        put(&derived, "Other/info.plist", "bplist00binary");
        put(&derived, "ModuleCache.noindex/x", "kept");

        let removed = drop_derived(&copy, &derived);
        assert_eq!(removed, vec!["App-aaa".to_owned()]);
        assert!(!derived.join("App-aaa").exists());
        for kept in ["App-main", "App-near", "Other", "ModuleCache.noindex"] {
            assert!(derived.join(kept).exists(), "{kept}");
        }
    }

    #[test]
    fn build_folders_a_build_put_in_the_copy_are_found_and_others_are_not() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let copy = tmp.path().join("copy");
        let project = copy.join("App/App.xcodeproj").display().to_string();
        put(&copy, "build/DerivedData/info.plist", &plist(&project));
        put(&copy, "build/DerivedData/Build/x.o", "obj");
        put(&copy, "build/device/dd/info.plist", &plist(&project));
        put(&copy, "build/renders/shot.png", "png");
        put(&copy, "build/a/b/c/info.plist", &plist(&project));
        put(
            &copy,
            "build/other/info.plist",
            &plist("/elsewhere/App.xcodeproj"),
        );

        let mut found = derived_in(&copy, &copy.join("build"));
        found.sort();
        assert_eq!(
            found,
            vec![copy.join("build/DerivedData"), copy.join("build/device/dd")]
        );
    }
}
