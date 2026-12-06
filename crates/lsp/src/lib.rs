//! Language servers for trusted projects (ADR 0007, `docs/specs/lsp.md`):
//! finds the servers Ovra knows on `PATH`, starts them through the
//! sandbox, and frames their JSON-RPC messages. Trust, URIs and the
//! requests a server makes are the core's (`crates/core/src/lsp/`).
//! It also runs extensions' background commands (`background.rs`), which
//! reuse its program search and unsandboxed rules.
//! Contract: `ovra_core::services::LanguageServers`; fake:
//! `ovra_core::fakes::FakeLanguageServers`.

mod background;
mod env;
mod frame;
mod group;
mod known;
mod process;
mod secrets;
mod tool;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ovra_core::protocol::lsp::KnownServer;
use ovra_core::protocol::projects::ProjectId;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    BACKGROUND_TIMEOUT, BackgroundJob, BoxFuture, CommandLine, ExtServer, LanguageServers,
    ProfileNetwork, Result, Sandbox, SandboxStatus, ServerHost, ServerProfile, ServerSpec,
    StartedServer, ToolOutput, ToolRun,
};

pub use crate::known::ServerDef;

/// The language servers of this machine.
#[derive(Debug, Clone)]
pub struct Servers {
    sandbox: Arc<dyn Sandbox>,
    /// `<data dir>/lsp`: one cache folder per project and language.
    caches: PathBuf,
    defs: Vec<ServerDef>,
}

impl Servers {
    /// The servers Ovra knows (`known.rs`).
    pub fn new(sandbox: Arc<dyn Sandbox>, caches: PathBuf) -> Self {
        Self::with_known(sandbox, caches, known::table())
    }

    /// Only the servers in `defs`, such as a fake one for tests.
    pub fn with_known(sandbox: Arc<dyn Sandbox>, caches: PathBuf, defs: Vec<ServerDef>) -> Self {
        Self {
            sandbox,
            caches,
            defs,
        }
    }
}

impl LanguageServers for Servers {
    fn known(&self, extra: Vec<ExtServer>) -> BoxFuture<'_, Vec<KnownServer>> {
        Box::pin(async move {
            let mut defs = self.defs.clone();
            defs.extend(extra.iter().map(known::ext_def));
            let path = ovra_core::child_path::or_inherited(std::env::var_os("PATH"));
            tokio::task::spawn_blocking(move || known::known(&defs, path.as_deref()))
                .await
                .unwrap_or_default()
        })
    }

    fn sandbox(&self) -> Option<String> {
        match self.sandbox.status() {
            SandboxStatus::Available { name, .. } => Some(name),
            SandboxStatus::Unavailable { .. } => None,
        }
    }

    fn start(&self, spec: ServerSpec, host: ServerHost) -> BoxFuture<'_, Result<StartedServer>> {
        Box::pin(async move {
            let path = ovra_core::child_path::or_inherited(std::env::var_os("PATH"));
            // Off the async threads: an extension's server looks through
            // the project for secrets.
            let servers = self.clone();
            let ready = tokio::task::spawn_blocking(move || servers.ready(&spec, path.as_deref()))
                .await
                .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))??;
            let process = process::spawn(&ready.line, &ready.name, host)?;
            Ok(StartedServer {
                process: Box::new(process),
                name: ready.name,
                sandbox: ready.sandbox,
                ext: ready.ext,
            })
        })
    }

    fn run_tool(&self, run: ToolRun) -> BoxFuture<'_, Result<ToolOutput>> {
        Box::pin(async move {
            let path = ovra_core::child_path::or_inherited(std::env::var_os("PATH"));
            let (sandbox, caches) = (self.sandbox.clone(), self.caches.clone());
            let outer: Vec<OsString> = std::env::vars_os().map(|(name, _)| name).collect();
            let (line, run) = tokio::task::spawn_blocking(move || {
                tool::line(sandbox.as_ref(), &caches, &run, path.as_deref(), outer)
                    .map(|line| (line, run))
            })
            .await
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))??;
            tool::output(&line, run.input, run.timeout, &run.program).await
        })
    }

    fn background_sandbox(&self) -> Option<String> {
        self.sandbox.wraps_ext().then(|| self.sandbox()).flatten()
    }

    fn run_background(&self, job: BackgroundJob) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let path = ovra_core::child_path::or_inherited(std::env::var_os("PATH"));
            let sandbox = self.sandbox.clone();
            let outer: Vec<OsString> = std::env::vars_os().map(|(name, _)| name).collect();
            let home = std::env::home_dir().ok_or_else(|| {
                ProtocolError::new(ErrorCode::Unavailable, "no home folder is known")
            })?;
            let (line, input) = tokio::task::spawn_blocking(move || {
                background::line(sandbox.as_ref(), &job, path.as_deref(), &home, outer)
                    .map(|line| (line, job.input))
            })
            .await
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))??;
            background::run(&line, input, BACKGROUND_TIMEOUT).await
        })
    }

    fn forget(&self, project: &ProjectId) {
        let _ = forget(&self.caches, project);
    }

    fn forget_ext(&self, ext: &str) {
        let _ = forget_ext(&self.caches, ext);
    }
}

/// A server's command line, ready to start.
#[derive(Debug)]
struct Ready {
    line: CommandLine,
    name: String,
    sandbox: Option<String>,
    ext: Option<String>,
}

impl Servers {
    /// The command line of the server for `spec`, with `path` as `PATH`.
    fn ready(&self, spec: &ServerSpec, path: Option<&std::ffi::OsStr>) -> Result<Ready> {
        let (def, program, ext) = pick(&self.defs, spec, path)?;
        let status = self.sandbox.status();
        // An extension's server runs unsandboxed only when the person
        // allowed it.
        if ext.is_some_and(|e| !e.unsandboxed)
            && matches!(status, SandboxStatus::Unavailable { .. })
        {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                format!(
                    "{} runs only with the sandbox or with Run without the sandbox on",
                    def.name
                ),
            ));
        }
        let cache = match ext {
            Some(e) => cache_dir(
                &self.caches,
                &spec.project,
                &format!("{}.server{}", e.ext, e.index),
            )?,
            None => cache_dir(&self.caches, &spec.project, &spec.language)?,
        };
        let line = line(&def, program, &spec.root, &cache);
        let (line, sandbox) = match status {
            SandboxStatus::Available { name, .. } => {
                let profile = ServerProfile {
                    project: spec.root.clone(),
                    cache_dir: cache,
                    read: Vec::new(),
                    // An extension's server may format files too.
                    hide: match ext {
                        Some(_) => secrets::in_project(&spec.root)?,
                        None => Vec::new(),
                    },
                    network: ProfileNetwork::Blocked,
                };
                // Never falls back to running it unsandboxed.
                let line = self.sandbox.wrap_server(&profile, line).map_err(|e| {
                    ProtocolError::new(
                        e.code,
                        format!("the sandbox cannot run {}: {}", def.name, e.message),
                    )
                })?;
                (line, Some(name))
            }
            // Without a sandbox, only the names it needs. Built here, not
            // through `Sandbox::wrap_server`, which refuses files to hide:
            // nothing can hide the project's secrets without a sandbox, and
            // an extension's server gets here only by the person's choice.
            SandboxStatus::Unavailable { .. } => {
                let outer = std::env::vars_os().map(|(name, _)| name);
                (env::unsandboxed(line, outer, cfg!(windows)), None)
            }
        };
        Ok(Ready {
            line,
            name: def.name,
            sandbox,
            ext: ext.map(|e| e.ext.clone()),
        })
    }
}

/// Ovra's own server for the language when one is installed, else the
/// first installed one an extension names (on Windows never a batch file
/// but an npm or pnpm shim's script, run by Node), with the extension.
fn pick<'a>(
    defs: &[ServerDef],
    spec: &'a ServerSpec,
    path: Option<&std::ffi::OsStr>,
) -> Result<(ServerDef, PathBuf, Option<&'a ExtServer>)> {
    if let Some((def, program)) = known::installed(defs, &spec.language, path) {
        return Ok((def.clone(), program, None));
    }
    let found = spec
        .extra
        .iter()
        .filter(|e| e.language == spec.language)
        .find_map(|e| {
            let def = known::ext_def(e);
            known::find(&def.program, path).map(|program| (def, program, Some(e)))
        });
    match found {
        Some((mut def, program, e)) => match known::direct(program, path, cfg!(windows)) {
            Some((program, None)) => Ok((def, program, e)),
            Some((program, Some(script))) if script.to_str().is_some() => {
                def.args.insert(0, script.display().to_string());
                Ok((def, program, e))
            }
            _ => Err(ProtocolError::new(
                ErrorCode::BadRequest,
                format!(
                    "{} is a batch file, which an extension cannot run",
                    def.name
                ),
            )),
        },
        None => Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("no language server is installed for {}", spec.language),
        )),
    }
}

/// `<caches>/<project id>/<name>` (a language, or an extension's entry),
/// created with the folders the server's or tool's environment points at.
/// Any of them that is not a real folder (a link a server planted, a
/// file) is replaced by one, so a later start never writes elsewhere.
fn cache_dir(caches: &Path, project: &ProjectId, name: &str) -> Result<PathBuf> {
    if !plain(&project.0) || !plain(name) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "not a project and language a cache folder can be named after",
        ));
    }
    let failed = |e: std::io::Error| {
        ProtocolError::new(
            ErrorCode::Internal,
            format!("could not create {}: {e}", caches.display()),
        )
    };
    std::fs::create_dir_all(caches).map_err(failed)?;
    let project = caches.join(&project.0);
    let cache = project.join(name);
    real_dir(&project).map_err(failed)?;
    real_dir(&cache).map_err(failed)?;
    for sub in ["target", "cache", "tmp"] {
        real_dir(&cache.join(sub)).map_err(failed)?;
    }
    Ok(cache)
}

/// A name a cache folder can have: one plain path segment.
fn plain(name: &str) -> bool {
    // Letters, digits and `-_.+` only: no separator, and no `C:` that
    // would make `join` leave the caches folder on Windows.
    let allowed = |c: char| c.is_ascii_alphanumeric() || "-_.+".contains(c);
    // Never a name a forgotten folder has, which a sweep deletes.
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with(FORGOTTEN)
        && name.chars().all(allowed)
}

/// Makes `path` a folder of its own: kept if it is one, else whatever is
/// there (never a folder, so only a link or a file) is removed first.
fn real_dir(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => return Ok(()),
        Ok(_) => std::fs::remove_file(path)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::fs::create_dir(path)
}

/// Deletes `<caches>/<project id>`, Ovra's own folder and never the
/// project's. It is moved aside at once, so a server started after this
/// gets a new one, and deleted in the background when a runtime runs.
fn forget(caches: &Path, project: &ProjectId) -> std::io::Result<()> {
    if !plain(&project.0) {
        return Ok(());
    }
    put_aside(caches, &caches.join(&project.0), &project.0)?;
    sweep_later(caches)
}

/// Deletes extension `ext`'s cache folders in every project,
/// `<caches>/<project id>/<ext>.<server|formatter|linter><n>`, as
/// [`forget`] does.
fn forget_ext(caches: &Path, ext: &str) -> std::io::Result<()> {
    if !plain(ext) {
        return Ok(());
    }
    let projects = match std::fs::read_dir(caches) {
        Ok(projects) => projects,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    // One project's folder that cannot be read or moved is skipped, so
    // the rest are still forgotten.
    for project in projects.flatten() {
        let name = project.file_name().to_string_lossy().into_owned();
        if !plain(&name) || !project.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(project.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry = entry.file_name().to_string_lossy().into_owned();
            if ext_entry(&entry, ext) {
                let _ = put_aside(
                    caches,
                    &project.path().join(&entry),
                    &format!("{name}-{entry}"),
                );
            }
        }
    }
    sweep_later(caches)
}

/// Whether `name` is the cache folder of one of `ext`'s entries, and not
/// of another extension whose id starts with `ext.`.
fn ext_entry(name: &str, ext: &str) -> bool {
    let Some(rest) = name.strip_prefix(ext).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    ["server", "formatter", "linter"]
        .iter()
        .find_map(|kind| rest.strip_prefix(kind))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Moves `folder` aside under `caches` to be deleted, named after `what`;
/// a file or link there is removed at once.
fn put_aside(caches: &Path, folder: &Path, what: &str) -> std::io::Result<()> {
    match std::fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let aside = caches.join(format!("{FORGOTTEN}{what}-{nanos}"));
            std::fs::rename(folder, &aside)
        }
        Ok(_) => std::fs::remove_file(folder),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Deletes what was moved aside, in the background when a runtime runs.
fn sweep_later(caches: &Path) -> std::io::Result<()> {
    let caches = caches.to_path_buf();
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => {
            runtime.spawn_blocking(move || sweep(&caches));
            Ok(())
        }
        Err(_) => sweep(&caches),
    }
}

/// How a folder moved aside to be deleted starts.
const FORGOTTEN: &str = ".forgotten-";

/// Deletes every folder moved aside, also those an earlier sweep left
/// because a stopping server still wrote into them.
fn sweep(caches: &Path) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(caches) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut result = Ok(());
    for entry in entries {
        let entry = entry?;
        let folder = entry.file_type().is_ok_and(|t| t.is_dir());
        if folder && entry.file_name().to_string_lossy().starts_with(FORGOTTEN) {
            // `remove_dir_all` removes links, never what they point at.
            if let Err(e) = std::fs::remove_dir_all(entry.path()) {
                result = Err(e);
            }
        }
    }
    result
}

/// The server's command line before a sandbox wraps it. Build output and
/// caches go to `cache`, never into the project.
fn line(def: &ServerDef, program: PathBuf, root: &Path, cache: &Path) -> CommandLine {
    let set = |key: &str, value: OsString| (OsString::from(key), Some(value));
    let mut env = vec![
        set("CARGO_TARGET_DIR", cache.join("target").into()),
        set("XDG_CACHE_HOME", cache.join("cache").into()),
        set("TMPDIR", cache.join("tmp").into()),
        set("CARGO_NET_OFFLINE", "true".into()),
    ];
    env.extend(def.env.iter().map(|(k, v)| set(k, v.into())));
    CommandLine {
        program,
        args: def.args.iter().map(OsString::from).collect(),
        env,
        cwd: root.to_path_buf(),
    }
}

#[cfg(test)]
mod plain_tests {
    #[test]
    fn only_plain_names_become_cache_folders() {
        for bad in ["", ".", "..", "a/b", "a\\b", "C:", "c:x", "a b"] {
            assert!(!super::plain(bad), "{bad}");
        }
        for good in ["p1", "rust", "c++", "9f2c_a-b.c"] {
            assert!(super::plain(good), "{good}");
        }
    }
}

#[cfg(test)]
mod tests {
    use ovra_core::fakes::FakeSandbox;

    use super::*;

    fn spec(language: &str) -> ServerSpec {
        ServerSpec {
            project: ProjectId("p1".into()),
            root: ovra_core::test_path!("/work/a").into(),
            language: language.into(),
            extra: Vec::new(),
        }
    }

    /// A server whose program exists but is never run.
    fn installed(dir: &Path) -> ServerDef {
        let program = dir.join("ls");
        std::fs::write(&program, "").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&program, mode).expect("chmod");
        }
        ServerDef {
            language: "rust".into(),
            name: "fake-ls".into(),
            program,
            args: vec!["--stdio".into()],
            install: "install it".into(),
            env: vec![("GOPROXY".into(), "off".into())],
            files: vec!["*.rs".into()],
        }
    }

    #[test]
    fn the_line_points_caches_and_build_output_at_the_cache() {
        let def = installed(tempfile::tempdir().expect("tmp").path());
        let cache = Path::new("/data/lsp/p1/rust");
        let line = line(&def, "/bin/ls".into(), Path::new("/work/a"), cache);
        let env: Vec<(String, String)> = line
            .env
            .iter()
            .map(|(k, v)| {
                let v = v.as_ref().map(|v| v.to_string_lossy().into_owned());
                (k.to_string_lossy().into_owned(), v.unwrap_or_default())
            })
            .collect();
        let pairs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (&**k, &**v)).collect();
        assert_eq!(
            pairs,
            [
                ("CARGO_TARGET_DIR", &*cache.join("target").to_string_lossy()),
                ("XDG_CACHE_HOME", &*cache.join("cache").to_string_lossy()),
                ("TMPDIR", &*cache.join("tmp").to_string_lossy()),
                ("CARGO_NET_OFFLINE", "true"),
                ("GOPROXY", "off"),
            ]
        );
        assert_eq!(line.program, Path::new("/bin/ls"));
        assert_eq!(line.args, ["--stdio"]);
        assert_eq!(line.cwd, Path::new("/work/a"));
    }

    #[tokio::test]
    async fn a_sandbox_that_cannot_wrap_the_server_means_no_start() {
        let dir = tempfile::tempdir().expect("tmp");
        let sandbox = Arc::new(FakeSandbox {
            fails: true,
            ..FakeSandbox::available()
        });
        let caches = dir.path().join("lsp");
        let servers =
            Servers::with_known(sandbox.clone(), caches.clone(), vec![installed(dir.path())]);
        let (host, record) = ServerHost::recording();
        let error = servers
            .start(spec("rust"), host)
            .await
            .expect_err("refused");
        assert_eq!(error.code, ErrorCode::Unavailable);
        assert!(error.message.contains("fake-ls"), "{}", error.message);
        let cache_dir = caches.join("p1").join("rust");
        let profiles = sandbox.servers.lock().expect("lock").clone();
        assert_eq!(
            profiles,
            [ServerProfile {
                project: spec("rust").root,
                cache_dir: cache_dir.clone(),
                read: vec![],
                hide: Vec::new(),
                network: ProfileNetwork::Blocked,
            }]
        );
        assert!(cache_dir.join("tmp").is_dir());
        assert_eq!(record.exit(), None);
    }

    #[tokio::test]
    async fn names_the_sandbox_and_refuses_languages_without_a_server() {
        let dir = tempfile::tempdir().expect("tmp");
        let servers = Servers::with_known(
            Arc::new(FakeSandbox::available()),
            dir.path().into(),
            vec![installed(dir.path())],
        );
        assert_eq!(servers.sandbox().as_deref(), Some("fake"));
        let (host, _) = ServerHost::recording();
        let code = servers.start(spec("go"), host).await.err().map(|e| e.code);
        assert_eq!(code, Some(ErrorCode::NotFound));
        let mut bad = spec("rust");
        bad.project = ProjectId("..".into());
        let (host, _) = ServerHost::recording();
        let code = servers.start(bad, host).await.err().map(|e| e.code);
        assert_eq!(code, Some(ErrorCode::BadRequest));
        let known = servers.known(Vec::new()).await;
        assert_eq!(known.len(), 1);
        assert!(known[0].path.is_some());
    }

    fn zls(dir: &Path) -> ExtServer {
        let mut def = installed(dir);
        def.program = dir.join("zls");
        std::fs::copy(dir.join("ls"), &def.program).expect("copy");
        ExtServer {
            ext: "acme.zig".into(),
            index: 1,
            language: "rust".into(),
            files: vec!["*.zig".into()],
            server: ovra_core::ext::Server {
                program: "zls".into(),
                args: Vec::new(),
                install: String::new(),
            },
            unsandboxed: false,
        }
    }

    #[test]
    fn an_extension_s_server_comes_after_ovra_s_and_runs_unsandboxed_only_if_allowed() {
        let dir = tempfile::tempdir().expect("tmp");
        let path = std::env::join_paths([dir.path()]).expect("join");
        let mut with_ext = spec("rust");
        with_ext.extra = vec![zls(dir.path())];
        let own = installed(dir.path());
        let (def, _, ext) = pick(std::slice::from_ref(&own), &with_ext, Some(&path)).expect("own");
        assert_eq!((def.name.as_str(), ext), ("fake-ls", None));
        let (def, program, ext) = pick(&[], &with_ext, Some(&path)).expect("extension's");
        assert_eq!(def.name, "zls");
        assert_eq!(program, dir.path().join("zls"));
        assert_eq!(ext.map(|e| e.ext.as_str()), Some("acme.zig"));
        let mut other = with_ext.clone();
        other.language = "go".into();
        assert_eq!(
            pick(&[], &other, Some(&path)).err().map(|e| e.code),
            Some(ErrorCode::NotFound)
        );

        let caches = dir.path().join("lsp");
        let project = dir.path().join("project");
        std::fs::create_dir(&project).expect("mkdir");
        std::fs::write(project.join(".env"), "TOKEN=1").expect("write");
        with_ext.root = project.clone();
        let sandbox = Arc::new(FakeSandbox::available());
        let mine = Servers::with_known(sandbox.clone(), caches.clone(), vec![own.clone()]);
        mine.ready(&with_ext, Some(&path)).expect("own");
        let servers = Servers::with_known(sandbox.clone(), caches.clone(), vec![]);
        let ready = servers.ready(&with_ext, Some(&path)).expect("ready");
        assert_eq!(
            (ready.sandbox.as_deref(), ready.ext.as_deref()),
            (Some("fake"), Some("acme.zig"))
        );
        let profiles = sandbox.servers.lock().expect("lock").clone();
        // Only the extension's server has the project's secrets hidden.
        assert_eq!(profiles[0].hide, Vec::<PathBuf>::new());
        assert_eq!(
            profiles[1].cache_dir,
            caches.join("p1").join("acme.zig.server1")
        );
        assert_eq!(profiles[1].hide, [project.join(".env")]);

        let off = Arc::new(FakeSandbox {
            status: SandboxStatus::Unavailable {
                reason: "off".into(),
            },
            ..FakeSandbox::available()
        });
        let servers = Servers::with_known(off.clone(), caches.clone(), vec![]);
        let code = servers.ready(&with_ext, Some(&path)).err().map(|e| e.code);
        assert_eq!(code, Some(ErrorCode::Unavailable));
        // Unless the person let the extension run without it.
        let mut allowed = with_ext.clone();
        allowed.extra[0].unsandboxed = true;
        let ready = servers.ready(&allowed, Some(&path)).expect("ready");
        assert_eq!(
            (ready.sandbox.as_deref(), ready.ext.as_deref()),
            (None, Some("acme.zig"))
        );
        assert_eq!(ready.line.cwd, allowed.root);
        assert!(off.servers.lock().expect("lock").is_empty());
        // With a sandbox it is used all the same.
        let servers = Servers::with_known(sandbox.clone(), caches.clone(), vec![]);
        let ready = servers.ready(&allowed, Some(&path)).expect("ready");
        assert_eq!(ready.sandbox.as_deref(), Some("fake"));
        // Ovra's own keeps ADR 0007's fallback.
        let servers = Servers::with_known(off, caches, vec![own]);
        let ready = servers.ready(&with_ext, Some(&path)).expect("ready");
        assert_eq!((ready.sandbox, ready.ext), (None, None));
    }

    #[cfg(unix)]
    #[test]
    fn links_planted_in_the_cache_are_replaced_by_folders() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().expect("tmp");
        let caches = dir.path().join("lsp");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).expect("mkdir");
        std::fs::create_dir_all(caches.join("p1/rust")).expect("mkdir");
        symlink(&elsewhere, caches.join("p1/rust/target")).expect("link");
        std::fs::write(caches.join("p1/rust/tmp"), "").expect("write");
        symlink(&elsewhere, caches.join("p2")).expect("link");
        let mut other = spec("rust");
        other.project = ProjectId("p2".into());
        for spec in [spec("rust"), other] {
            let cache = cache_dir(&caches, &spec.project, &spec.language).expect("cache");
            for path in [cache.clone(), cache.join("target"), cache.join("tmp")] {
                let meta = std::fs::symlink_metadata(&path).expect("meta");
                assert!(meta.is_dir(), "{path:?}");
            }
            assert!(cache.starts_with(&caches));
        }
        assert_eq!(std::fs::read_dir(&elsewhere).expect("list").count(), 0);
        // A link in place of the cache folder itself is replaced too.
        std::fs::remove_dir_all(caches.join("p1/rust")).expect("rm");
        symlink(&elsewhere, caches.join("p1/rust")).expect("link");
        cache_dir(&caches, &ProjectId("p1".into()), "rust").expect("cache");
        assert!(
            !std::fs::symlink_metadata(caches.join("p1/rust"))
                .expect("meta")
                .is_symlink()
        );
        assert_eq!(std::fs::read_dir(&elsewhere).expect("list").count(), 0);
    }

    #[test]
    fn forgetting_an_extension_deletes_only_its_cache_folders() {
        let dir = tempfile::tempdir().expect("tmp");
        let caches = dir.path().join("lsp");
        let p1 = ProjectId("p1".into());
        let p2 = ProjectId("p2".into());
        for (project, name) in [
            (&p1, "acme.zig.server0"),
            (&p1, "acme.zig.formatter1"),
            (&p1, "acme.zig.extra.linter0"),
            (&p1, "acme.zig.serverx"),
            (&p1, "rust"),
            (&p2, "acme.zig.linter12"),
        ] {
            cache_dir(&caches, project, name).expect("cache");
        }
        // Outside a runtime it deletes at once.
        forget_ext(&caches, "acme.zig").expect("forget");
        let left = |folder: &Path| {
            let mut names: Vec<_> = std::fs::read_dir(folder)
                .expect("list")
                .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        assert_eq!(left(&caches), ["p1", "p2"]);
        assert_eq!(
            left(&caches.join("p1")),
            ["acme.zig.extra.linter0", "acme.zig.serverx", "rust"]
        );
        assert_eq!(left(&caches.join("p2")), Vec::<String>::new());
        forget_ext(&caches, "..").expect("refused quietly");
        assert_eq!(left(&caches), ["p1", "p2"]);
    }

    #[test]
    fn forgetting_a_project_deletes_only_its_cache_folder() {
        let dir = tempfile::tempdir().expect("tmp");
        let caches = dir.path().join("lsp");
        let outside = dir.path().join("project/src/main.rs");
        std::fs::create_dir_all(outside.parent().expect("parent")).expect("mkdir");
        std::fs::write(&outside, "fn main() {}").expect("write");
        let cache = cache_dir(&caches, &ProjectId("p1".into()), "rust").expect("cache");
        std::fs::write(cache.join("target/out"), "").expect("write");
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("project"), cache.join("cache/link"))
            .expect("link");
        let mut other = spec("rust");
        other.project = ProjectId("p2".into());
        let kept = cache_dir(&caches, &other.project, "rust").expect("cache");
        // Outside a runtime it deletes at once.
        forget(&caches, &ProjectId("p1".into())).expect("forget");
        for bad in ["..", ".", "", "p2/../p2", "/"] {
            forget(&caches, &ProjectId(bad.into())).expect("forget");
        }
        assert!(!caches.join("p1").exists());
        assert!(kept.join("target").is_dir());
        assert!(outside.is_file());
        let left: Vec<_> = std::fs::read_dir(&caches)
            .expect("list")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(left, ["p2"]);
        // Nothing to forget is fine.
        forget(&caches, &ProjectId("p9".into())).expect("forget");
        // What an earlier sweep left goes with the next one, even when
        // the project forgotten then has no folder.
        std::fs::create_dir_all(caches.join(".forgotten-p3-1/target")).expect("mkdir");
        forget(&caches, &ProjectId("p1".into())).expect("forget");
        let mut hidden = spec("rust");
        hidden.project = ProjectId(".forgotten-p2-1".into());
        assert!(cache_dir(&caches, &hidden.project, "rust").is_err());
        let left: Vec<_> = std::fs::read_dir(&caches)
            .expect("list")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(left, ["p2"]);
    }

    #[tokio::test]
    async fn the_service_moves_a_forgotten_cache_away_at_once() {
        let dir = tempfile::tempdir().expect("tmp");
        let caches = dir.path().join("lsp");
        let servers =
            Servers::with_known(Arc::new(FakeSandbox::available()), caches.clone(), vec![]);
        cache_dir(&caches, &ProjectId("p1".into()), "rust").expect("cache");
        servers.forget(&ProjectId("p1".into()));
        assert!(!caches.join("p1").exists());
        // A new start gets a new folder while the old one is deleted.
        assert!(
            cache_dir(&caches, &ProjectId("p1".into()), "rust")
                .expect("cache")
                .is_dir()
        );
    }
}
