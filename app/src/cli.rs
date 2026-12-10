//! The `ovra` command for a terminal (Settings > General > Command line):
//! a small script in `~/.local/bin` that starts this app with the folders
//! and files it is given, made absolute (`launch.rs` opens them). No sudo
//! and nothing outside the person's own folder. macOS and Linux only.

use std::path::{Path, PathBuf};

use crate::caller::main_only;

/// The script's second line: a file at the place without it is not Ovra's.
const MARK: &str = "# Written by Ovra (Settings > General > Command line).";

/// What the Settings row shows.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct CliState {
    /// The script there starts this app.
    installed: bool,
    /// Its folder is on the PATH terminals get.
    on_path: bool,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CliAction {
    Status,
    Install,
    Remove,
}

/// Reads, writes or removes the `ovra` command; `None` where the app offers
/// none (Windows for now, or no home folder).
#[tauri::command]
pub(crate) fn ovra_cli(
    webview: tauri::Webview,
    action: CliAction,
) -> Result<Option<CliState>, String> {
    main_only(&webview)?;
    let (Some(home), Some(script)) = (std::env::var_os("HOME"), this_script()) else {
        return Ok(None);
    };
    let dir = PathBuf::from(home).join(".local/bin");
    match action {
        CliAction::Status => {}
        CliAction::Install => install(&dir, &script)?,
        CliAction::Remove => remove(&dir)?,
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    Ok(Some(state(&dir, &script, &path)))
}

/// The script that starts this build, or `None` where there is none.
fn this_script() -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    if cfg!(target_os = "macos") {
        // `…/Ovra.app/Contents/MacOS/ovra`: the bundle opens through `open`.
        let bundle = exe
            .ancestors()
            .nth(3)
            .filter(|b| b.extension().is_some_and(|e| e == "app"));
        if let Some(bundle) = bundle {
            return Some(script(&Launcher::MacBundle(bundle.to_str()?.to_owned())));
        }
    }
    // An AppImage runs from a mount that goes away: the image itself starts it.
    let binary = std::env::var("APPIMAGE")
        .ok()
        .or_else(|| exe.to_str().map(str::to_owned))?;
    Some(script(&Launcher::Binary(binary)))
}

enum Launcher {
    MacBundle(String),
    Binary(String),
}

/// The script's text: relative paths become absolute, then the app starts.
fn script(launcher: &Launcher) -> String {
    let run = match launcher {
        // `-n`: a running Ovra would get no arguments from `open`; the new
        // one hands them over and quits (the single-instance plugin).
        Launcher::MacBundle(bundle) => format!("exec open -n -a {} --args \"$@\"", quote(bundle)),
        Launcher::Binary(binary) => format!("nohup {} \"$@\" >/dev/null 2>&1 &", quote(binary)),
    };
    format!(
        "#!/bin/sh\n{MARK}\nfor a do\n  case \"$a\" in /*) ;; *) a=\"$PWD/$a\" ;; esac\n  set -- \"$@\" \"$a\"\n  shift\ndone\n{run}\n"
    )
}

/// `text` in single quotes for `sh`.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn state(dir: &Path, script: &str, path: &std::ffi::OsStr) -> CliState {
    let installed = std::fs::read_to_string(dir.join("ovra")).is_ok_and(|text| text == script);
    let on_path = std::env::split_paths(path).any(|p| p == dir);
    CliState { installed, on_path }
}

/// Whether the file at `file` is a script Ovra wrote.
fn ours(file: &Path) -> bool {
    std::fs::read_to_string(file).is_ok_and(|text| text.lines().nth(1) == Some(MARK))
}

fn install(dir: &Path, script: &str) -> Result<(), String> {
    let file = dir.join("ovra");
    if file.exists() && !ours(&file) {
        return Err(format!(
            "{} is another program; Ovra leaves it.",
            file.display()
        ));
    }
    let fail = |err: std::io::Error| format!("Ovra could not write {}: {err}", file.display());
    std::fs::create_dir_all(dir).map_err(fail)?;
    std::fs::write(&file, script).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).map_err(fail)?;
    }
    Ok(())
}

fn remove(dir: &Path) -> Result<(), String> {
    let file = dir.join("ovra");
    if !ours(&file) {
        return Ok(());
    }
    std::fs::remove_file(&file)
        .map_err(|err| format!("Ovra could not remove {}: {err}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_makes_paths_absolute_and_starts_the_app() {
        insta::assert_snapshot!(script(&Launcher::MacBundle("/Applications/Ovra's.app".to_owned())), @r#"
        #!/bin/sh
        # Written by Ovra (Settings > General > Command line).
        for a do
          case "$a" in /*) ;; *) a="$PWD/$a" ;; esac
          set -- "$@" "$a"
          shift
        done
        exec open -n -a '/Applications/Ovra'\''s.app' --args "$@"
        "#);
        assert!(
            script(&Launcher::Binary("/opt/ovra/ovra".to_owned()))
                .ends_with("nohup '/opt/ovra/ovra' \"$@\" >/dev/null 2>&1 &\n")
        );
    }

    #[test]
    fn install_and_remove_touch_only_ovras_own_script() {
        let home = tempfile::tempdir().expect("temp dir");
        let dir = home.path().join(".local/bin");
        let text = script(&Launcher::Binary("/opt/ovra".to_owned()));
        let path = std::env::join_paths([Path::new("/usr/bin")]).expect("path");
        assert_eq!(
            state(&dir, &text, &path),
            CliState {
                installed: false,
                on_path: false
            }
        );
        install(&dir, &text).expect("install");
        let path = std::env::join_paths([Path::new("/usr/bin"), &dir]).expect("path");
        assert_eq!(
            state(&dir, &text, &path),
            CliState {
                installed: true,
                on_path: true
            }
        );
        remove(&dir).expect("remove");
        assert!(!dir.join("ovra").exists());
        // Someone else's `ovra` stays.
        std::fs::write(dir.join("ovra"), "#!/bin/sh\necho mine\n").expect("write");
        assert!(install(&dir, &text).is_err());
        remove(&dir).expect("remove");
        assert!(dir.join("ovra").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_script_turns_relative_paths_absolute() {
        let home = tempfile::tempdir().expect("temp dir");
        let dir = home.path().join("bin");
        install(
            &dir,
            &script(&Launcher::Binary("echo".to_owned()))
                .replace("nohup ", "")
                .replace(" >/dev/null 2>&1 &", ""),
        )
        .expect("install");
        let out = std::process::Command::new(dir.join("ovra"))
            .args(["app", "/abs"])
            .current_dir(home.path())
            .output()
            .expect("run");
        // The test's own $PWD is another folder, so `sh` takes the real path
        // of its working folder (macOS temp dirs sit under /var, a link to
        // /private/var): compare with that.
        let real = home.path().canonicalize().expect("real path");
        let cwd = real.to_str().unwrap_or_default();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            format!("{cwd}/app /abs\n")
        );
    }
}
