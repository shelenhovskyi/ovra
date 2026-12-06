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
    // Xcode records the path it was given, the link or the real one.
    let mut tops = vec![dir.to_path_buf()];
    if let Ok(real) = dir.canonicalize()
        && real != dir
    {
        tops.push(real);
    }
    let mut removed = Vec::new();
    for entry in entries.flatten() {
        let folder = entry.path();
        if !fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let Some(project) = workspace_path(&folder.join("info.plist")) else {
            continue;
        };
        let project = Path::new(&project);
        let ours = tops
            .iter()
            .any(|top| project.starts_with(top) && project != top.as_path());
        if ours && fs::remove_dir_all(&folder).is_ok() {
            removed.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    removed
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
    use super::drop_derived;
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
}
