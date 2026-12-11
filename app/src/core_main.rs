//! The core's wiring (ADR 0040, `docs/specs/background-core.md`): every
//! service the app gives its core. Today the window's own process builds
//! it; run as `ovra --ovra-core <data dir>` ([`core_if_asked`]) the same
//! core lives in a process of its own and serves Ovra's window on its
//! socket. Security code.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ovra_agent_runtime::ClaudeCli;
use ovra_browser::ChromiumBrowser;
use ovra_core::Core;
use ovra_core::services::Secrets;
use ovra_forge::GhForge;
use ovra_fs_index::FsIndex;
use ovra_mcp_server::IdeServer;
use ovra_opener::SystemOpener;
use ovra_pty::Pty;
use ovra_resources::SysResources;
use ovra_secrets::KeychainSecrets;
use ovra_servers::PodServers;
use ovra_store::{CrashFiles, Store};
use ovra_worktree::{GitRepo, GitWorktrees};

/// The app's own embedded files by path (the phone's app among them).
pub(crate) type Assets = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// A built core and what its process keeps beside it.
pub(crate) struct Built {
    pub(crate) core: Core,
    pub(crate) fs: Arc<FsIndex>,
    pub(crate) store: Arc<Store>,
    pub(crate) ssh: Arc<ovra_ssh::OpenSsh>,
    pub(crate) remote: Arc<ovra_remote::RemoteServer>,
    /// Closed the moment the core's process ends.
    pub(crate) tunnels: Arc<ovra_tunnel::PersonTunnels>,
    /// The pods' folder, removed when the core's process ends.
    pub(crate) servers_dir: PathBuf,
}

/// Wires every service into a core on `data_dir`; on a safe start (two
/// crashes in a row) without extensions.
pub(crate) fn build(
    data_dir: &Path,
    assets: Assets,
    crashes: Option<Arc<CrashFiles>>,
    safe_start: bool,
    updates: Option<Arc<dyn ovra_core::services::Updates>>,
) -> Result<Built, Box<dyn std::error::Error>> {
    let store = Arc::new(Store::open(data_dir)?);
    let secrets: Arc<dyn Secrets> = Arc::new(KeychainSecrets::new(data_dir));
    let servers_dir = ovra_servers::servers_dir()?;
    let fs = Arc::new(FsIndex::new());
    let ssh = Arc::new(ovra_ssh::OpenSsh::new(data_dir));
    // Phone access (ADR 0014) serves the mobile app from the
    // app's own embedded files.
    let remote = Arc::new(ovra_remote::RemoteServer::new(
        &data_dir.join("remote"),
        Arc::new(move |path: &str| {
            let bytes = assets(path)?;
            Some(ovra_remote::Asset::new(path, bytes))
        }),
        Arc::new(ovra_power::SystemPresence),
    ));
    // Kept to close every public link the moment the app quits.
    let tunnels = Arc::new(ovra_tunnel::PersonTunnels::default());
    let mut builder = Core::builder("tauri");
    if !safe_start {
        builder = builder.extensions(Arc::new(ovra_ext_host::ExtHost::open(data_dir)?));
    }
    if let Some(crashes) = &crashes {
        builder = builder.crash_reports(crashes.clone());
    }
    // The window's updater (ADR 0043); a core in a process of its own has
    // none: the shell installs an update once that core is idle.
    if let Some(updates) = updates {
        builder = builder.updates(updates);
    }
    let core = builder
        .secrets(secrets.clone())
        .projects(store.clone())
        .sessions(store.clone())
        .backups(store.clone())
        .audit(store.clone())
        .fs(fs.clone())
        .opener(Arc::new(SystemOpener::new()))
        .worktrees(Arc::new(GitWorktrees::new()))
        .git(Arc::new(GitRepo::new()))
        .forge(Arc::new(GhForge::new()))
        .resources(Arc::new(SysResources::new()))
        .keep_awake(Arc::new(ovra_power::SystemKeepAwake::default()))
        .on_device(Arc::new(ovra_ondevice::SwiftOnDevice::new(data_dir)))
        .power_source(Arc::new(ovra_power::SystemPowerSource))
        .pinned_files(Arc::new(ovra_ext_host::PinnedDownloads::new(data_dir)))
        .simulators(Arc::new(ovra_simulator::XcodeSimulators::new()))
        .databases(Arc::new(ovra_db::PersonDatabases))
        .code(ovra_code_mode::runner())
        .tunnels(tunnels.clone())
        // Only the app's own window frames a tool server's screen (the
        // Vite address in `just dev`).
        .app_pages(Arc::new(ovra_servers::ScreenPages::new(&[
            "tauri://localhost".to_owned(),
            "http://tauri.localhost".to_owned(),
            #[cfg(debug_assertions)]
            "http://localhost:5173".to_owned(),
        ])))
        .debuggers(Arc::new(ovra_debugger::Adapters::new()))
        .worktrees_dir(data_dir.join("worktrees"))
        .data_dir(data_dir.to_path_buf())
        .attachments(Arc::new(ovra_fs_index::AttachmentFolders::new(
            data_dir.join("attachments"),
        )))
        .ide_tools(Arc::new(IdeServer::new()))
        .terminals(Arc::new(Pty::new()))
        .long_runs(Arc::new(ovra_pty::LongRunner::new()))
        .containers(Arc::new(ovra_servers::DockerContainers::default()))
        .netproxy(Arc::new(ovra_netproxy::NetProxies::from_env(secrets)?))
        .lsp(Arc::new(ovra_lsp::Servers::new(
            ovra_sandbox::for_this_os(data_dir),
            data_dir.join("lsp"),
        )))
        .agents(Arc::new(ovra_core::runtimes::AgentRuntimes::new(vec![
            Arc::new(ClaudeCli::new(None, ovra_sandbox::for_this_os(data_dir))),
            Arc::new(ovra_acp_client::AcpAgents::new(
                ovra_acp_client::known(),
                ovra_sandbox::for_this_os(data_dir),
            )),
        ])))
        .dev_servers(Arc::new(PodServers::new(
            ovra_sandbox::for_this_os(data_dir),
            servers_dir.clone(),
        )))
        .browser(Arc::new(ChromiumBrowser::new(
            ovra_sandbox::for_this_os(data_dir),
            None,
        )))
        .remote(remote.clone())
        .ssh(ssh.clone())
        .sandbox(ovra_sandbox::for_this_os(data_dir))
        .build();
    Ok(Built {
        core,
        fs,
        store,
        ssh,
        remote,
        tunnels,
        servers_dir,
    })
}

/// Starts what a built core does on its own: phone access back on, and
/// work the last run left mid-turn going on.
pub(crate) fn start_work(
    built: &Built,
    spawn: impl Fn(std::pin::Pin<Box<dyn Future<Output = ()> + Send>>),
) {
    let (remote, restored) = (built.remote.clone(), built.core.clone());
    spawn(Box::pin(async move { remote.restore(restored) }));
    let going_on = built.core.clone();
    spawn(Box::pin(
        async move { going_on.go_on_after_restart().await },
    ));
}

/// What a core's process does as it ends: public links close, the pods'
/// folder goes.
#[cfg(unix)]
fn end(built: &Built) {
    built.tunnels.close_all();
    let _ = std::fs::remove_dir_all(&built.servers_dir);
}

/// What the core says first on each link.
pub(crate) fn hello() -> ovra_transport::stdio::Hello {
    ovra_transport::stdio::Hello {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol: ovra_transport::stdio::PROTOCOL,
        os: std::env::consts::OS.to_owned(),
        no_sandbox: None,
        started_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
        #[cfg(unix)]
        build: build_id(),
        #[cfg(not(unix))]
        build: None,
    }
}

/// This build of Ovra, as the window and its core compare it: the
/// executable this process started from (device, inode, change time),
/// taken once at start, so a binary replaced later (a rebuild, an update)
/// is another build.
#[cfg(unix)]
pub(crate) fn build_id() -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    static ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let meta = std::fs::metadata(std::env::current_exe().ok()?).ok()?;
        Some(format!(
            "{}:{}:{}.{}",
            meta.dev(),
            meta.ino(),
            meta.ctime(),
            meta.ctime_nsec()
        ))
    })
    .clone()
}

/// The data folder when this process was started as Ovra's window's core
/// (`--ovra-core <data dir>`); `main` then calls [`run`] and opens no
/// window.
#[cfg(unix)]
pub(crate) fn asked() -> Option<PathBuf> {
    asked_in(std::env::args_os().skip(1)).unwrap_or_else(|()| {
        eprintln!(
            "ovra: {} needs an absolute data folder",
            ovra_transport::local::CORE_FLAG
        );
        std::process::exit(2);
    })
}

/// [`asked`] on the arguments after the program's name: `None` unless the
/// first is the core's flag, an error unless an absolute folder follows.
#[cfg(unix)]
fn asked_in(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<Option<PathBuf>, ()> {
    if args.next().as_deref() != Some(ovra_transport::local::CORE_FLAG.as_ref()) {
        return Ok(None);
    }
    match args.next().map(PathBuf::from) {
        Some(dir) if dir.is_absolute() => Ok(Some(dir)),
        _ => Err(()),
    }
}

/// Serves only Ovra's window (`Expect::Shell`) until the window says
/// quit, SIGTERM or SIGHUP comes, or it is alone with nothing running.
/// The data folder's lock is held until the process ends.
#[cfg(unix)]
pub(crate) fn run(data_dir: &Path, assets: Assets) -> ! {
    let code = match serve(data_dir, assets) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("ovra core: {e}");
            1
        }
    };
    std::process::exit(code);
}

/// Takes the data folder's lock (`core.lock`, with this process's id in
/// it) until this process ends; `false` when another core holds it. Only
/// the process holding it serves the data folder's core.
pub(crate) fn lock(data_dir: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    use std::io::Write;
    let path = data_dir.join("core.lock");
    if std::fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err(format!("{} is not a file", path.display()).into());
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(false),
        Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
    }
    file.set_len(0)?;
    writeln!(file, "{}", std::process::id())?;
    // Released by the system when this process ends, not before: a core
    // still stopping keeps a second one off the same data.
    std::mem::forget(file);
    Ok(true)
}

/// Whether no process holds the data folder's lock now.
#[cfg(unix)]
pub(crate) fn lock_free(data_dir: &Path) -> bool {
    let Ok(file) = std::fs::File::open(data_dir.join("core.lock")) else {
        return true;
    };
    // Taken and let go at once: only a look.
    file.try_lock().is_ok()
}

#[cfg(unix)]
fn serve(data_dir: &Path, assets: Assets) -> Result<(), Box<dyn std::error::Error>> {
    use ovra_core::services::CrashReports as _;
    use ovra_transport::local;
    use tokio::signal::unix::{SignalKind, signal};
    std::fs::create_dir_all(data_dir)?;
    let data = local::Private::open(data_dir)?;
    if !lock(data_dir)? {
        std::process::exit(local::EXIT_BUSY);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let served = runtime.block_on(async {
        // Before any work starts: a logout while it builds ends it as a quit.
        let mut term = signal(SignalKind::terminate())?;
        let mut hangup = signal(SignalKind::hangup())?;
        // Bound before any service starts: the umask it sets is the process's.
        let listener = local::bind(&data.child_run()?)?;
        // The core's own crash reports, beside the window's.
        let crashes = CrashFiles::start(&data_dir.join("core")).ok().map(Arc::new);
        if let Some(files) = &crashes {
            files.write_panics();
            let settling = files.clone();
            tokio::spawn(async move {
                tokio::time::sleep(ovra_store::CRASH_SETTLE).await;
                settling.settled();
            });
        }
        let safe_start = crashes.as_ref().is_some_and(|c| c.safe_start());
        let built = build(data_dir, assets, crashes.clone(), safe_start, None)?;
        start_work(&built, |work| {
            tokio::spawn(work);
        });
        let hello = hello();
        let calls: Arc<dyn ovra_transport::stdio::AppLines> = Arc::new(
            crate::core_calls::Calls::new(built.core.clone(), built.fs.clone(), built.store.clone()),
        );
        // A window already attached is still served while this ends: it
        // passed the check, and its link closes with the process.
        tokio::select! {
            () = local::serve_core(built.core.clone(), listener, hello, local::Expect::Shell, Some(calls)) => {}
            _ = term.recv() => eprintln!("ovra core: asked to end (SIGTERM)"),
            _ = hangup.recv() => eprintln!("ovra core: asked to end (SIGHUP)"),
        }
        // The listener went with `serve_core`: nobody attaches to a core
        // that is ending.
        end(&built);
        if let Some(files) = &crashes {
            files.quit();
        }
        Ok::<(), Box<dyn std::error::Error>>(())
    });
    // Blocking readers (terminals, watchers) do not hold the exit.
    runtime.shutdown_timeout(std::time::Duration::from_secs(5));
    served
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn one_process_holds_the_data_folder() {
        let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        assert!(super::lock_free(data.path()), "no lock file yet");
        assert_eq!(super::lock(data.path()).ok(), Some(true));
        // A lock is per open file: a second open is another holder.
        assert_eq!(super::lock(data.path()).ok(), Some(false));
        assert!(!super::lock_free(data.path()));
        let pid = std::fs::read_to_string(data.path().join("core.lock")).unwrap_or_default();
        assert_eq!(pid.trim(), std::process::id().to_string());
    }

    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::asked_in;

    fn args(list: &[&str]) -> impl Iterator<Item = OsString> {
        list.iter()
            .map(OsString::from)
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn only_the_cores_flag_first_with_an_absolute_folder_starts_a_core() {
        assert_eq!(asked_in(args(&[])), Ok(None));
        assert_eq!(asked_in(args(&["--at-login"])), Ok(None));
        assert_eq!(asked_in(args(&["/x", "--ovra-core", "/data"])), Ok(None));
        assert_eq!(asked_in(args(&["--ovra-core"])), Err(()));
        assert_eq!(asked_in(args(&["--ovra-core", "data"])), Err(()));
        assert_eq!(
            asked_in(args(&["--ovra-core", "/data"])),
            Ok(Some(PathBuf::from("/data")))
        );
    }
}
