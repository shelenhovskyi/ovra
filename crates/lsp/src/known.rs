//! The language servers Ovra knows and finding them on `PATH`. Ovra never
//! downloads or installs one by itself; it names the command, and for its
//! own servers the person can have it typed into a terminal (ADR 0007).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use ovra_core::protocol::lsp::KnownServer;
use ovra_core::services::ExtServer;

/// One server Ovra can start for a language. Several may serve one
/// language; the first one found wins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerDef {
    /// The editor's language id (`rust`, `typescript`, ...).
    pub language: String,
    /// The server's name, such as `rust-analyzer`.
    pub name: String,
    /// A bare name searched on `PATH`, or an absolute path used as it is.
    pub program: PathBuf,
    pub args: Vec<String>,
    /// How to install it, for the person to run themselves.
    pub install: String,
    /// Variables set for this server besides the cache ones.
    pub env: Vec<(String, String)>,
    /// The file names it serves.
    pub files: Vec<String>,
}

/// The servers of Ovra's own extension `ovra.languages`, keyed by the
/// editor's language ids. The UI asks for `typescript` for TypeScript,
/// TSX and JavaScript files. Every one is under a permissive license.
pub(crate) fn table() -> Vec<ServerDef> {
    ovra_core::ext::builtin()
        .languages
        .iter()
        .map(|l| {
            let program = &l.server.program;
            ServerDef {
                language: l.language.clone(),
                name: program
                    .strip_suffix("-langserver")
                    .unwrap_or(program)
                    .to_owned(),
                program: program.into(),
                args: l.server.args.clone(),
                install: install_of(program, &l.server.install),
                env: env_of(program),
                files: l.files.clone(),
            }
        })
        .collect()
}

/// How to get `program` on this computer: the manifest's command, except
/// where it holds only on macOS. sourcekit-lsp comes with Xcode's command
/// line tools there and with the Swift toolchain elsewhere, and Homebrew's
/// kotlin-language-server is for macOS; words, not a
/// command, so the person is never offered a press that cannot work.
fn install_of(program: &str, install: &str) -> String {
    match program {
        "sourcekit-lsp" if !cfg!(target_os = "macos") => {
            "install the Swift toolchain from swift.org".to_owned()
        }
        // Homebrew is a Mac thing; elsewhere the person picks their own way.
        "kotlin-language-server" if !cfg!(target_os = "macos") => {
            "install kotlin-language-server with your system's package manager".to_owned()
        }
        _ => install.to_owned(),
    }
}

/// What Ovra's own servers need that a manifest has no field for. An
/// extension's servers get none.
fn env_of(program: &str) -> Vec<(String, String)> {
    match program {
        // No module downloads and no toolchain switches: the network is
        // blocked.
        "gopls" => vec![
            ("GOPROXY".into(), "off".into()),
            ("GOTOOLCHAIN".into(), "local".into()),
        ],
        _ => Vec::new(),
    }
}

/// An extension's server as a definition: its program is its name.
pub(crate) fn ext_def(e: &ExtServer) -> ServerDef {
    ServerDef {
        language: e.language.clone(),
        name: e.server.program.clone(),
        program: e.server.program.clone().into(),
        args: e.server.args.clone(),
        install: e.server.install.clone(),
        env: Vec::new(),
        files: e.files.clone(),
    }
}

/// Whether `found` is a batch file, which Windows runs through `cmd.exe`
/// with its arguments read again: an extension's program never is.
pub(crate) fn batch(found: &Path, windows: bool) -> bool {
    windows
        && found
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|e| e.eq_ignore_ascii_case("bat") || e.eq_ignore_ascii_case("cmd"))
}

/// `found` as it runs without `cmd.exe`: itself, or for an npm or pnpm
/// shim on Windows Node with the script it names as the first argument.
/// `None` for any other batch file.
pub(crate) fn direct(
    found: PathBuf,
    path: Option<&OsStr>,
    windows: bool,
) -> Option<(PathBuf, Option<PathBuf>)> {
    if !batch(&found, windows) {
        return Some((found, None));
    }
    unshim(&found, path).map(|(node, script)| (node, Some(script)))
}

/// What runs in place of the `.cmd` shim npm or pnpm made at `found`
/// (Prettier on Windows): Node and the shim's script, so nothing passes
/// through `cmd.exe`. Node is the one beside the shim, as the shim
/// prefers, else the first on `path`. `None` for any other batch file.
fn unshim(found: &Path, path: Option<&OsStr>) -> Option<(PathBuf, PathBuf)> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(found)
        .ok()?
        .take(SHIM_MAX)
        .read_to_string(&mut text)
        .ok()?;
    let dir = found.parent()?;
    let script = dir.join(shim_script(&text)?);
    if !script.is_file() {
        return None;
    }
    let beside = dir.join("node.exe");
    let node = if beside.is_file() {
        beside
    } else {
        find(Path::new("node"), path)?
    };
    // Only Node itself: a version manager's `node.cmd` would run
    // through `cmd.exe` again.
    if !runs_directly(&node, cfg!(windows)) {
        return None;
    }
    Some((node, script))
}

/// Whether `node` is a program Windows starts without `cmd.exe`: an
/// `.exe`. Anything elsewhere.
fn runs_directly(node: &Path, windows: bool) -> bool {
    !windows
        || node
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// A shim is a few hundred bytes; anything longer is not one.
const SHIM_MAX: u64 = 4096;

/// The script a `.cmd` shim of npm (`"%dp0%\node_modules\...\x.js" %*`)
/// or pnpm (`"%~dp0\...\x.js" %*`) hands its arguments to, relative to
/// the shim's folder (never above it) with this system's separators. Every line that runs
/// something must name the same script, which must be JavaScript.
fn shim_script(text: &str) -> Option<PathBuf> {
    let mut script: Option<&str> = None;
    for line in text.lines().filter(|l| l.trim_end().ends_with("%*")) {
        let rest = line
            .rsplit_once("\"%dp0%\\")
            .or_else(|| line.rsplit_once("\"%~dp0\\"))?
            .1;
        let (named, tail) = rest.split_once('"')?;
        if tail.trim() != "%*" || script.is_some_and(|s| s != named) {
            return None;
        }
        script = Some(named);
    }
    let script = script?;
    let js = [".js", ".cjs", ".mjs"]
        .iter()
        .any(|e| script.to_ascii_lowercase().ends_with(e));
    let parts: Vec<&str> = script.split('\\').collect();
    let plain = parts.iter().all(|p| {
        !p.is_empty() && *p != ".." && !p.contains(['%', '"', '/', ':', '!', '^', '&', '|'])
    });
    (js && plain).then(|| parts.iter().collect())
}

/// One entry per language in `defs`: the first server found, or the first
/// one named when none is installed.
pub(crate) fn known(defs: &[ServerDef], path: Option<&OsStr>) -> Vec<KnownServer> {
    let mut known: Vec<KnownServer> = Vec::new();
    for def in defs {
        let found = find(&def.program, path);
        let entry = KnownServer {
            language: def.language.clone(),
            name: def.name.clone(),
            path: found.map(|p| p.display().to_string()),
            install: def.install.clone(),
            builtin: builtin(def),
            files: def.files.clone(),
        };
        match known.iter_mut().find(|k| k.language == def.language) {
            Some(k) if k.path.is_none() && entry.path.is_some() => *k = entry,
            Some(_) => {}
            None => known.push(entry),
        }
    }
    known
}

/// Whether `def` is one of Ovra's own servers with its own install
/// command: an extension's text never becomes a one-press Install.
fn builtin(def: &ServerDef) -> bool {
    ovra_core::ext::builtin().languages.iter().any(|l| {
        l.language == def.language
            && Path::new(&l.server.program) == def.program
            && l.server.install == def.install
    })
}

/// The first server for `language` that is installed, and where.
pub(crate) fn installed<'a>(
    defs: &'a [ServerDef],
    language: &str,
    path: Option<&OsStr>,
) -> Option<(&'a ServerDef, PathBuf)> {
    defs.iter()
        .filter(|d| d.language == language)
        .find_map(|d| find(&d.program, path).map(|found| (d, found)))
}

/// Where `program` is: itself when absolute, else the first absolute
/// `PATH` entry that holds an executable file of that name. Empty,
/// relative and `.` entries are skipped, so the project cannot plant one.
/// The file is not run: a rustup proxy without its component counts.
pub(crate) fn find(program: &Path, path: Option<&OsStr>) -> Option<PathBuf> {
    if program.is_absolute() {
        return executable(program).then(|| program.to_path_buf());
    }
    if program.components().count() != 1 {
        return None;
    }
    std::env::split_paths(path?)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| names(program).map(move |name| dir.join(name)))
        .find(|candidate| executable(candidate))
}

#[cfg(unix)]
fn names(program: &Path) -> impl Iterator<Item = PathBuf> {
    std::iter::once(program.to_path_buf())
}

/// npm installs `.cmd` shims on Windows.
#[cfg(not(unix))]
fn names(program: &Path) -> impl Iterator<Item = PathBuf> {
    ["exe", "cmd"]
        .into_iter()
        .map(|ext| program.with_extension(ext))
        .chain(std::iter::once(program.to_path_buf()))
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executable(path: &Path) -> bool {
    path.is_file()
}

#[test]
fn only_ovras_own_servers_with_their_own_install_text_are_builtin() {
    let table = table();
    let known = known(&table, None);
    for language in ["rust", "go", "typescript"] {
        let entry = known.iter().find(|k| k.language == language);
        assert!(entry.is_some_and(|k| k.builtin), "{language}");
    }
    // An extension's server under the same name with its own install text is not.
    let rust = table.iter().find(|d| d.language == "rust").expect("rust");
    let other = ServerDef {
        install: "brew install rust-analyzer".into(),
        ..rust.clone()
    };
    assert!(!builtin(&other));
    let same = ServerDef { ..rust.clone() };
    assert!(builtin(&same));
}

#[test]
fn the_script_of_an_npm_or_pnpm_shim_is_found() {
    let npm = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\prettier\\bin\\prettier.cjs\" %*\r\n";
    let pnpm = "@SETLOCAL\n@IF EXIST \"%~dp0\\node.exe\" (\n  \"%~dp0\\node.exe\"  \"%~dp0\\global\\5\\node_modules\\prettier\\bin\\prettier.cjs\" %*\n) ELSE (\n  @SET PATHEXT=%PATHEXT:;.JS;=;%\n  node  \"%~dp0\\global\\5\\node_modules\\prettier\\bin\\prettier.cjs\" %*\n)\n";
    let path = |parts: &[&str]| parts.iter().collect::<PathBuf>();
    assert_eq!(
        shim_script(npm),
        Some(path(&["node_modules", "prettier", "bin", "prettier.cjs"]))
    );
    assert_eq!(
        shim_script(pnpm),
        Some(path(&[
            "global",
            "5",
            "node_modules",
            "prettier",
            "bin",
            "prettier.cjs"
        ]))
    );
    for other in [
        "@echo off\r\nprettier.exe %*\r\n",
        // Two scripts, a script that is not JavaScript, more after it.
        "\"%dp0%\\a.js\" %*\n\"%dp0%\\b.js\" %*\n",
        "\"%dp0%\\tool.exe\" %*\n",
        "\"%dp0%\\a.js\" %* & del x\n",
        "\"%dp0%\\a%X%.js\" %*\n",
        "\"%dp0%\\C:\\a.js\" %*\n",
        "\"%dp0%\\..\\a.js\" %*\n",
        "",
    ] {
        assert_eq!(shim_script(other), None, "{other}");
    }
}

#[test]
fn on_windows_only_an_exe_node_runs_a_shim() {
    for (node, windows, runs) in [
        ("C:/nvm/node.exe", true, true),
        ("C:/nvm/node.EXE", true, true),
        ("C:/nvm/node.cmd", true, false),
        ("C:/nvm/node", true, false),
        ("/usr/bin/node", false, true),
    ] {
        assert_eq!(runs_directly(Path::new(node), windows), runs, "{node}");
    }
}

#[test]
fn only_a_batch_file_on_windows_is_one() {
    for (path, windows, is) in [
        ("C:/npm/zls.cmd", true, true),
        ("C:/npm/zls.BAT", true, true),
        ("C:/npm/zls.exe", true, false),
        ("/usr/bin/zls.cmd", false, false),
    ] {
        assert_eq!(batch(Path::new(path), windows), is, "{path}");
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn file(dir: &Path, name: &str, mode: u32) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\n").expect("write");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod");
        path
    }

    fn path_of(dirs: &[&Path]) -> std::ffi::OsString {
        std::env::join_paths(dirs).expect("join")
    }

    #[test]
    fn a_shim_runs_as_node_and_its_script_and_any_other_batch_file_not_at_all() {
        let npm = tempfile::tempdir().expect("tmp");
        let shim = npm.path().join("prettier.cmd");
        std::fs::write(
            &shim,
            "@ECHO off\r\n\"%_prog%\" \"%dp0%\\lib\\p.cjs\" %*\r\n",
        )
        .expect("write");
        // The script must be there.
        assert_eq!(direct(shim.clone(), None, true), None);
        std::fs::create_dir(npm.path().join("lib")).expect("mkdir");
        let script = npm.path().join("lib/p.cjs");
        std::fs::write(&script, "").expect("write");
        // No Node beside it nor on `PATH`.
        assert_eq!(direct(shim.clone(), None, true), None);
        let elsewhere = tempfile::tempdir().expect("tmp");
        let node = file(elsewhere.path(), "node", 0o755);
        let path = path_of(&[elsewhere.path()]);
        assert_eq!(
            direct(shim.clone(), Some(&path), true),
            Some((node, Some(script.clone())))
        );
        let beside = file(npm.path(), "node.exe", 0o755);
        assert_eq!(
            direct(shim.clone(), Some(&path), true),
            Some((beside, Some(script)))
        );
        let other = file(npm.path(), "tool.cmd", 0o755);
        assert_eq!(direct(other, Some(&path), true), None);
        assert_eq!(direct(shim.clone(), None, false), Some((shim, None)));
    }

    #[test]
    fn finds_the_first_executable_on_path() {
        let (a, b) = (
            tempfile::tempdir().expect("tmp"),
            tempfile::tempdir().expect("tmp"),
        );
        file(a.path(), "ra", 0o644);
        let found = file(b.path(), "ra", 0o755);
        let path = path_of(&[a.path(), b.path()]);
        assert_eq!(find(Path::new("ra"), Some(&path)), Some(found));
        assert_eq!(find(Path::new("other"), Some(&path)), None);
        assert_eq!(find(Path::new("ra"), None), None);
    }

    #[test]
    fn skips_empty_relative_and_dot_entries() {
        let dir = tempfile::tempdir().expect("tmp");
        file(dir.path(), "ra", 0o755);
        let path = std::ffi::OsString::from(":.:relative:");
        // A relative entry would resolve against the current folder.
        assert_eq!(find(Path::new("ra"), Some(&path)), None);
        let program = dir.path().join("ra");
        assert_eq!(find(&program, None), Some(program.clone()));
        assert_eq!(
            find(Path::new("sub/ra"), Some(&path_of(&[dir.path()]))),
            None
        );
    }

    #[test]
    fn reports_one_server_per_language_and_prefers_an_installed_one() {
        let dir = tempfile::tempdir().expect("tmp");
        let pyright = file(dir.path(), "pyright-langserver", 0o755);
        let path = path_of(&[dir.path()]);
        let defs = table();
        let known = known(&defs, Some(&path));
        let languages: Vec<&str> = known.iter().map(|k| k.language.as_str()).collect();
        assert_eq!(
            languages,
            [
                "rust",
                "typescript",
                "python",
                "json",
                "css",
                "go",
                "swift",
                "kotlin",
                "ruby",
                "bash",
                "yaml",
                "html",
                "toml",
                "c",
                "cpp"
            ]
        );
        let swift = known.iter().find(|k| k.language == "swift").expect("swift");
        assert_eq!(
            swift.install,
            if cfg!(target_os = "macos") {
                "xcode-select --install"
            } else {
                "install the Swift toolchain from swift.org"
            }
        );
        let kotlin = known
            .iter()
            .find(|k| k.language == "kotlin")
            .expect("kotlin");
        assert_eq!(
            kotlin.install.starts_with("brew install"),
            cfg!(target_os = "macos")
        );
        let python = known
            .iter()
            .find(|k| k.language == "python")
            .expect("python");
        assert_eq!(python.name, "pyright");
        assert_eq!(python.path, Some(pyright.display().to_string()));
        let rust = &known[0];
        assert_eq!((rust.name.as_str(), &rust.path), ("rust-analyzer", &None));
        assert_eq!(rust.install, "rustup component add rust-analyzer");
        assert_eq!(rust.files, ["*.rs"]);
        let gopls = defs.iter().find(|d| d.name == "gopls").expect("gopls");
        let env: Vec<(&str, &str)> = gopls.env.iter().map(|(k, v)| (&**k, &**v)).collect();
        assert_eq!(env, [("GOPROXY", "off"), ("GOTOOLCHAIN", "local")]);
        let (def, found) = installed(&defs, "python", Some(&path)).expect("installed");
        assert_eq!((def.name.as_str(), found), ("pyright", pyright));
        assert!(installed(&defs, "rust", Some(&path)).is_none());
    }
}
