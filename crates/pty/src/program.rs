//! Where a bare program name of `open_command` leads on Windows. Windows
//! finds `npm` as `npm.cmd` through `PATHEXT` and runs a batch file
//! through `cmd.exe`, which reads its arguments again as a command line;
//! an argument passed as a list must stay one, so such a target is
//! refused. Other systems run what `PATH` finds directly.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::Result;

/// `program` as Windows would start it: a bare name is looked up on
/// `path` as itself, then with each extension of `pathext`, as
/// `portable-pty` does, and the absolute path found runs. An extension is
/// added to the name, never put in place of a dotted name's last part. A
/// bare name found nowhere is refused: Windows would otherwise look for it
/// in Ovra's own current folder. A path that is not bare stays as it is.
pub(crate) fn on_windows(program: &Path, path: &OsStr, pathext: Option<&OsStr>) -> Result<PathBuf> {
    let bare = program.components().count() == 1 && program.is_relative();
    if !bare {
        return Ok(program.to_owned());
    }
    let pathext = pathext.unwrap_or(OsStr::new(".EXE"));
    let exts: Vec<String> = pathext
        .to_string_lossy()
        .split(';')
        .filter_map(|e| e.strip_prefix('.').map(str::to_owned))
        .collect();
    for dir in std::env::split_paths(path) {
        let exact = dir.join(program);
        let found = std::iter::once(exact.clone())
            .chain(exts.iter().map(|e| {
                let mut name = program.as_os_str().to_owned();
                name.push(".");
                name.push(e);
                dir.join(name)
            }))
            .find(|p| p.is_file());
        if let Some(found) = found {
            let batch = found
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"));
            if batch {
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    format!(
                        "{} is a batch file, which would read its arguments again through cmd.exe",
                        found.display()
                    ),
                ));
            }
            return Ok(found);
        }
    }
    Err(ProtocolError::new(
        ErrorCode::NotFound,
        format!("{} is not on PATH", program.display()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder holding `files`.
    fn folder(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ovra-pty-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        for file in files {
            std::fs::write(dir.join(file), "").unwrap_or_else(|e| panic!("{e}"));
        }
        dir
    }

    #[test]
    fn a_bare_name_that_windows_finds_as_a_batch_file_is_refused() {
        let first = folder("first", &["npm.cmd", "build.bat", "tool.CMD"]);
        let second = folder(
            "second",
            &["npm.exe", "cmake.exe", "tool.v2.cmd", "python3.exe"],
        );
        std::fs::create_dir_all(second.join("make")).unwrap_or_else(|e| panic!("{e}"));
        let path = std::env::join_paths([&first, &second]).unwrap_or_else(|e| panic!("{e}"));
        // Lower case: Windows' file names ignore case, this test's may not.
        let pathext = OsStr::new(".com;.exe;.bat;.cmd");
        let found = |name: &str| on_windows(Path::new(name), &path, Some(pathext));

        assert_eq!(found("cmake").ok(), Some(second.join("cmake.exe")));
        assert_eq!(
            found("npm").map_err(|e| e.code),
            Err(ErrorCode::Unavailable)
        );
        assert_eq!(
            found("build").map_err(|e| e.code),
            Err(ErrorCode::Unavailable)
        );
        assert_eq!(
            found("tool.CMD").map_err(|e| e.code),
            Err(ErrorCode::Unavailable)
        );
        assert_eq!(found("gone").map_err(|e| e.code), Err(ErrorCode::NotFound));
        // An extension is added to a dotted name, never put in its place.
        assert_eq!(
            found("tool.v2").map_err(|e| e.code),
            Err(ErrorCode::Unavailable)
        );
        assert_eq!(
            found("python3.12").map_err(|e| e.code),
            Err(ErrorCode::NotFound)
        );
        // A folder named like the program is not the program.
        assert_eq!(found("make").map_err(|e| e.code), Err(ErrorCode::NotFound));
        let absolute = second.join("cmake.exe");
        assert_eq!(
            on_windows(&absolute, &path, Some(pathext)).ok(),
            Some(absolute)
        );
        let _ = std::fs::remove_dir_all(first);
        let _ = std::fs::remove_dir_all(second);
    }
}
