//! `ovra-daemon`: runs the core headless and serves the UI to a browser.
//!
//! On start it prints one line, `OVRA_URL=<url>`, that opens the UI with the
//! per-launch token. Tests and scripts read that line.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(target_os = "linux")]
mod attach;
#[cfg(feature = "fake-agent")]
mod fake_ssh;

use anyhow::Context;
use clap::Parser;
use ovra_agent_runtime::ClaudeCli;
use ovra_core::Core;
use ovra_core::services::{
    AgentRuntime, Browser, CrashReports as _, DevServers, Forge, KeepAwake, LanguageServers,
    RemoteAccess, ResourceMonitor, Sandbox, SandboxStatus, Secrets, Simulators,
};
use ovra_forge::GhForge;
use ovra_fs_index::FsIndex;
use ovra_mcp_server::IdeServer;
use ovra_opener::SystemOpener;
use ovra_pty::Pty;
use ovra_remote::RemoteServer;
use ovra_resources::SysResources;
use ovra_secrets::KeychainSecrets;
use ovra_servers::PodServers;
use ovra_store::{CrashFiles, Store};
use ovra_transport::ws::{self, Access};
use ovra_worktree::{GitRepo, GitWorktrees};
use rand::Rng;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Port on 127.0.0.1. 0 picks a free one.
    #[arg(long, default_value_t = 0)]
    port: u16,
    /// Directory with the built UI (`pnpm --dir ui build`).
    #[arg(long, default_value = "ui/dist")]
    ui_dir: PathBuf,
    /// Where the project list and other state are kept. Default:
    /// `.ovra-data`, or with `--stdio` `$XDG_DATA_HOME/ovra` (else
    /// `~/.local/share/ovra`).
    #[arg(long = "data-dir")]
    data_dir_flag: Option<PathBuf>,
    #[arg(skip)]
    data_dir: PathBuf,
    /// Serves one client over stdin and stdout instead of a port and the UI:
    /// a remote machine reached over SSH (ADR 0016). Nothing runs for
    /// agents without a working sandbox.
    #[arg(long)]
    stdio: bool,
    /// Runs the core of a remote machine in the background, serving one
    /// client at a time on `<data>/run/core.sock` (ADR 0016). Linux only;
    /// `--attach` starts it.
    #[arg(long, conflicts_with_all = ["stdio", "attach"])]
    core: bool,
    /// What `ssh` runs on a remote machine: relays stdin and stdout to the
    /// machine's `--core`, starting it when none runs. Linux only.
    #[arg(long, conflicts_with = "stdio")]
    attach: bool,
    /// With `--attach`: asks the running core to quit first, so this build
    /// starts. Its agents stop.
    #[arg(long, requires = "attach")]
    restart: bool,
    /// Runs a scripted fake agent instead of the user's `claude` (tests and UX reviews).
    #[cfg(feature = "fake-agent")]
    #[arg(long)]
    fake_agent: bool,
    /// Runs dev servers that start nothing and play a preset named by their
    /// command: `ready` gets ready, `fail` fails, anything else exits with 1.
    /// Worktree setup steps (`.ovra/worktree.json`) pass, except `fail`.
    #[cfg(feature = "fake-agent")]
    #[arg(long)]
    fake_servers: bool,
    /// Runs an agent browser that starts nothing: each page shows one
    /// still frame and has one element to pick. Sessions whose task
    /// starts with "Browse" get a fake sandbox behind their netproxy, so
    /// they may open pages.
    #[cfg(feature = "fake-agent")]
    #[arg(long)]
    fake_browser: bool,
    /// Pushes and opens pull requests in memory instead of with the
    /// person's `gh`: `origin` has every local branch of the project, and
    /// each pull request has three checks: one passed, one failed, one
    /// running.
    #[cfg(feature = "fake-agent")]
    #[arg(long)]
    fake_forge: bool,
    /// Serves `/ws/ssh/<id>`, the bridge of a remote window, with this
    /// daemon as `--stdio --fake-agent` in place of `ssh`.
    #[cfg(feature = "fake-agent")]
    #[arg(long)]
    fake_ssh: bool,
}

fn main() -> anyhow::Result<()> {
    // As a script worker, this process runs one agent's script.
    ovra_code_mode::worker_if_asked();
    // Inside an agent's sandbox this process is the sandbox's helper.
    ovra_sandbox::helper_if_asked();
    // As a server pod, this process is the pod's init.
    ovra_servers::pod_init_if_asked();
    // Started by an ACP agent inside its sandbox, this process is the
    // bridge to Ovra's IDE tools.
    #[cfg(unix)]
    ovra_acp_client::mcp_bridge_if_asked();
    // Run by Claude in a terminal session, this process is its hook
    // (`docs/specs/claude-terminal-fallback.md`).
    ovra_agent_runtime::claude_hook_if_asked();
    serve()
}

impl Args {
    /// The data folder as an absolute path: worktrees live in it, and the
    /// core checks agents' absolute file paths against them (board claims,
    /// policies), which a relative folder would never match.
    fn absolute(mut self) -> anyhow::Result<Self> {
        let dir = match (self.data_dir_flag.take(), self.remote()) {
            (Some(dir), _) => dir,
            (None, false) => PathBuf::from(".ovra-data"),
            (None, true) => remote_data_dir().context("finding the data directory")?,
        };
        let dir = std::path::absolute(dir).context("resolving --data-dir")?;
        self.data_dir = real_path(&dir);
        Ok(self)
    }
}

/// `dir` with the symlinks in its existing part resolved, so the paths the
/// core compares under it (worktrees, claims) match what agents see. The
/// rest may not exist yet. On Windows, as given: `canonicalize` there
/// answers `\\?\` paths that other programs do not take.
fn real_path(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        return dir.to_owned();
    }
    for found in dir.ancestors() {
        if let (Ok(real), Ok(rest)) = (std::fs::canonicalize(found), dir.strip_prefix(found)) {
            return real.join(rest);
        }
    }
    dir.to_owned()
}

impl Args {
    /// Whether this is a remote machine's side (ADR 0016): no port, no UI,
    /// no phone access, opener or keeping awake, and the required sandbox.
    fn remote(&self) -> bool {
        self.stdio || self.core || self.attach
    }
}

/// `$XDG_DATA_HOME/ovra`, else `~/.local/share/ovra`.
fn remote_data_dir() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute());
    let base = xdg.or_else(|| {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        Some(home.join(".local").join("share"))
    })?;
    Some(base.join("ovra"))
}

/// The sandbox agents, language servers, dev servers and the browser run
/// in. With `--stdio` it refuses to run anything when the machine has no
/// working sandbox, instead of running it unsandboxed.
fn services_sandbox(args: &Args) -> Arc<dyn Sandbox> {
    services_sandbox_from(ovra_sandbox::for_this_os(&args.data_dir), args.remote())
}

fn services_sandbox_from(sandbox: Arc<dyn Sandbox>, stdio: bool) -> Arc<dyn Sandbox> {
    if stdio {
        Arc::new(ovra_sandbox::Required::new(sandbox))
    } else {
        sandbox
    }
}

#[tokio::main]
async fn serve() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse().absolute()?;
    if args.stdio {
        return serve_stdio(&args).await;
    }
    if args.attach {
        return attach(&args).await;
    }
    if args.core {
        return serve_core(&args).await;
    }

    // Loopback only: headless mode must never be reachable from the network.
    let listener =
        tokio::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, args.port)))
            .await
            .context("binding 127.0.0.1")?;
    let addr = listener.local_addr()?;

    let token = new_token();
    let allowed_origins = vec![
        format!("http://{addr}"),
        format!("http://localhost:{}", addr.port()),
    ];

    let index = args.ui_dir.join("index.html");
    if !index.exists() {
        tracing::warn!(path = %index.display(), "UI not built; only /ws will work");
    }
    let static_files = ServeDir::new(&args.ui_dir).fallback(ServeFile::new(index));
    std::fs::create_dir_all(&args.data_dir).context("creating the data directory")?;
    let crashes = crash_files(&args.data_dir);
    // Two crashes in a row while opening: this run starts without extensions.
    let safe_start = crashes.as_ref().is_some_and(|c| c.safe_start());
    // Dropped last, after the core and its pods.
    let (dev_servers, _servers_dir) = dev_servers(&args)?;
    let (remote, restore) = phone_access(&args);
    let tunnels = Arc::new(ovra_tunnel::PersonTunnels::default());
    let closing = Arc::clone(&tunnels);
    let mut builder = power_source(
        &args,
        services(&args, Core::builder("headless"), dev_servers)?,
    )
    .opener(Arc::new(SystemOpener::new()))
    .keep_awake(keep_awake(&args))
    .on_device(on_device(&args));
    if !safe_start {
        builder = builder.extensions(Arc::new(
            ovra_ext_host::ExtHost::open(&args.data_dir)
                .context("opening the extensions folder")?,
        ));
    }
    if let Some(crashes) = &crashes {
        builder = builder.crash_reports(crashes.clone());
    }
    let core = builder
        .pinned_files(pinned_files(&args))
        .simulators(simulators(&args))
        .databases(Arc::new(ovra_db::PersonDatabases))
        .code(ovra_code_mode::runner())
        .tunnels(tunnels.clone())
        // Only this daemon's own UI frames a tool server's screen.
        .app_pages(Arc::new(ovra_servers::ScreenPages::new(&allowed_origins)))
        .debuggers(Arc::new(ovra_debugger::Adapters::new()))
        .remote(remote)
        .build();
    // Work the last run left mid-turn goes on by itself.
    let going_on = core.clone();
    tokio::spawn(async move { going_on.go_on_after_restart().await });
    if let Some(server) = restore {
        server.restore(core.clone());
    }
    let access = Access {
        token: token.clone(),
        allowed_origins,
    };
    // The UI in a browser tab frames only loopback pages, as the app's
    // window does (ADR 0008, 0041): a screen cannot take its frame to the web.
    let ui = axum::Router::new()
        .fallback_service(static_files)
        .layer(axum::middleware::map_response(frames_only_loopback));
    let app = ws::router(core, access.clone())
        .merge(fake_ssh(&args, access))
        .fallback_service(ui);

    println!("OVRA_URL=http://{addr}/?token={token}");
    tracing::info!(%addr, "ovra-daemon listening");

    // Without TCP_NODELAY a reply that follows an event frame waits for the
    // browser's delayed ACK, about 40 ms on Linux.
    let listener = axum::serve::ListenerExt::tap_io(listener, |tcp| {
        if let Err(error) = tcp.set_nodelay(true) {
            tracing::debug!(%error, "TCP_NODELAY");
        }
    });
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            quit_signal().await;
            closing.close_all();
        })
        .await?;
    // A link opened while requests drained.
    tunnels.close_all();
    if let Some(crashes) = crashes {
        crashes.quit();
    }
    Ok(())
}

/// This run's crash report file, with its panics written into it, marked
/// settled after [`ovra_store::CRASH_SETTLE`]; none when the folder cannot
/// be written.
fn crash_files(data_dir: &Path) -> Option<Arc<CrashFiles>> {
    match CrashFiles::start(data_dir) {
        Ok(files) => {
            let files = Arc::new(files);
            files.write_panics();
            let settling = files.clone();
            tokio::spawn(async move {
                tokio::time::sleep(ovra_store::CRASH_SETTLE).await;
                settling.settled();
            });
            Some(files)
        }
        Err(error) => {
            tracing::warn!(%error, "crash reports are off: the crashes folder cannot be written");
            None
        }
    }
}

/// Ctrl-C, or (on Unix) SIGTERM from `kill` or a service manager.
async fn quit_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// The services headless mode and `--stdio` share: everything but the
/// opener, phone access and keeping the computer awake, which a remote
/// machine never gets.
fn services(
    args: &Args,
    builder: ovra_core::CoreBuilder,
    dev_servers: Arc<dyn DevServers>,
) -> anyhow::Result<ovra_core::CoreBuilder> {
    let store = Arc::new(Store::open(&args.data_dir)?);
    let secrets: Arc<dyn Secrets> = Arc::new(KeychainSecrets::new(&args.data_dir));
    Ok(builder
        .secrets(secrets.clone())
        .projects(store.clone())
        .sessions(store.clone())
        .backups(store.clone())
        .audit(store)
        .fs(Arc::new(FsIndex::new()))
        .worktrees(Arc::new(GitWorktrees::new()))
        .git(Arc::new(GitRepo::new()))
        .worktrees_dir(args.data_dir.join("worktrees"))
        .data_dir(args.data_dir.clone())
        .attachments(Arc::new(ovra_fs_index::AttachmentFolders::new(
            args.data_dir.join("attachments"),
        )))
        .ide_tools(Arc::new(IdeServer::new()))
        .terminals(Arc::new(Pty::new()))
        .long_runs(Arc::new(ovra_pty::LongRunner::new()))
        .containers(Arc::new(ovra_servers::DockerContainers::default()))
        .netproxy(Arc::new(ovra_netproxy::NetProxies::from_env(secrets)?))
        .lsp(language_servers(args))
        .agents(agents(args))
        .dev_servers(dev_servers)
        .browser(agent_browser(args))
        .forge(forge(args))
        .resources(resources(args))
        .sandbox(ovra_sandbox::for_this_os(&args.data_dir)))
}

/// `--stdio`: one client, the laptop's Ovra over the person's `ssh`
/// (ADR 0016, `docs/specs/ssh-remotes.md`). No port and no UI. Sessions
/// stop when the client goes or stays silent for a minute.
async fn serve_stdio(args: &Args) -> anyhow::Result<()> {
    private_dir(&args.data_dir)?;
    let Some(lock) = lock_data_dir(&args.data_dir, 40).await? else {
        // Another `--stdio` core still uses this data (a laptop that went
        // away less than a minute ago).
        println!("{}", ovra_transport::stdio::BUSY);
        anyhow::bail!(
            "another ovra-daemon --stdio uses {}",
            args.data_dir.display()
        );
    };
    let no_sandbox = match ovra_sandbox::for_this_os(&args.data_dir).status() {
        SandboxStatus::Available { .. } => None,
        SandboxStatus::Unavailable { reason } => Some(reason),
    };
    if let Some(reason) = &no_sandbox {
        tracing::warn!(%reason, "no sandbox: nothing runs for agents on this machine");
    }
    // Dropped last, after the core and its pods.
    let (dev_servers, _servers_dir) = dev_servers(args)?;
    let core = services(args, Core::builder("remote"), dev_servers)?.build();
    // Work the last run left mid-turn goes on by itself.
    let going_on = core.clone();
    tokio::spawn(async move { going_on.go_on_after_restart().await });
    let hello = ovra_transport::stdio::Hello {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol: ovra_transport::stdio::PROTOCOL,
        os: std::env::consts::OS.to_owned(),
        no_sandbox,
        started_ms: None,
        build: None,
    };
    let input = tokio::io::BufReader::new(tokio::io::stdin());
    let ended = ovra_transport::stdio::serve(core, input, tokio::io::stdout(), &hello).await;
    tracing::info!(?ended, "the client went away; stopping");
    // Held until the process exits: its sessions, pods and servers end
    // only when the runtime shuts down, after this returns.
    std::mem::forget(lock);
    Ok(())
}

#[cfg(target_os = "linux")]
async fn attach(args: &Args) -> anyhow::Result<()> {
    private_dir(&args.data_dir)?;
    attach::attach(&args.data_dir, args.restart).await
}

#[cfg(not(target_os = "linux"))]
async fn attach(_: &Args) -> anyhow::Result<()> {
    anyhow::bail!("--attach runs on Linux only")
}

#[cfg(not(target_os = "linux"))]
async fn serve_core(_: &Args) -> anyhow::Result<()> {
    anyhow::bail!("--core runs on Linux only")
}

/// `--core`: the remote machine's core in the background, wired as
/// `--stdio` is, serving one client at a time on its socket until asked
/// to quit or alone with nothing running (ssh-remotes.md, section 6).
#[cfg(target_os = "linux")]
async fn serve_core(args: &Args) -> anyhow::Result<()> {
    private_dir(&args.data_dir)?;
    let data = ovra_transport::local::Private::open(&args.data_dir)?;
    let Some(lock) = lock_data_dir(&args.data_dir, 1).await? else {
        tracing::warn!("another core uses {}", args.data_dir.display());
        std::process::exit(ovra_transport::local::EXIT_BUSY);
    };
    // Bound before any service starts: the umask it sets is the process's.
    let listener = ovra_transport::local::bind(&data.child_run()?)?;
    let no_sandbox = match ovra_sandbox::for_this_os(&args.data_dir).status() {
        SandboxStatus::Available { .. } => None,
        SandboxStatus::Unavailable { reason } => Some(reason),
    };
    if let Some(reason) = &no_sandbox {
        tracing::warn!(%reason, "no sandbox: nothing runs for agents on this machine");
    }
    let (dev_servers, _servers_dir) = dev_servers(args)?;
    let core = services(args, Core::builder("remote"), dev_servers)?.build();
    // Work the last run left mid-turn goes on by itself.
    let going_on = core.clone();
    tokio::spawn(async move { going_on.go_on_after_restart().await });
    let started_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .ok();
    let hello = ovra_transport::stdio::Hello {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol: ovra_transport::stdio::PROTOCOL,
        os: std::env::consts::OS.to_owned(),
        no_sandbox,
        started_ms,
        build: None,
    };
    ovra_transport::local::serve_core(
        core,
        listener,
        hello,
        ovra_transport::local::Expect::SameUser,
        None,
    )
    .await;
    std::mem::forget(lock);
    Ok(())
}

/// Makes `dir` and keeps it to this user alone (0700). A symlink, or a
/// folder this user cannot make private, is refused.
fn private_dir(dir: &std::path::Path) -> anyhow::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir).context("creating the data directory")?;
    // Owner compared, mode set on the descriptor, no symlink followed.
    #[cfg(target_os = "linux")]
    ovra_transport::local::Private::open(dir)?;
    let meta = std::fs::symlink_metadata(dir).context("reading the data directory")?;
    anyhow::ensure!(meta.is_dir(), "{} is not a folder", dir.display());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .context("making the data directory private")?;
    }
    Ok(())
}

/// Holds `<dir>/stdio.lock` for this process, trying `tries` times 250 ms
/// apart (40: 10 s) while a core is still stopping; `None` when it stays
/// taken.
async fn lock_data_dir(dir: &std::path::Path, tries: u32) -> anyhow::Result<Option<std::fs::File>> {
    let path = dir.join("stdio.lock");
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        anyhow::bail!("{} is a symlink", path.display());
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .context("opening the lock file")?;
    for attempt in 0..tries {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(e).context("locking the data directory");
            }
        }
    }
    Ok(None)
}

/// Phone access (ADR 0014), serving the mobile app from the same build,
/// and the server to turn back on once the core exists.
fn real_phone_access(args: &Args) -> (Arc<dyn RemoteAccess>, Option<Arc<RemoteServer>>) {
    let server = Arc::new(RemoteServer::new(
        &args.data_dir.join("remote"),
        ovra_remote::assets_from_dir(args.ui_dir.clone()),
        Arc::new(ovra_power::SystemPresence),
    ));
    (server.clone(), Some(server))
}

#[cfg(not(feature = "fake-agent"))]
fn phone_access(args: &Args) -> (Arc<dyn RemoteAccess>, Option<Arc<RemoteServer>>) {
    real_phone_access(args)
}

/// With the fake agent, phone access that listens nowhere.
#[cfg(feature = "fake-agent")]
fn phone_access(args: &Args) -> (Arc<dyn RemoteAccess>, Option<Arc<RemoteServer>>) {
    if args.fake_agent {
        return (Arc::new(ovra_core::fakes::FakeRemote::default()), None);
    }
    real_phone_access(args)
}

#[cfg(not(feature = "fake-agent"))]
fn pinned_files(args: &Args) -> Arc<dyn ovra_core::services::PinnedFiles> {
    Arc::new(ovra_ext_host::PinnedDownloads::new(&args.data_dir))
}

/// With the fake agent, grammars are never fetched: e2e runs stay off the
/// network, and a fetched language shows as plain text.
#[cfg(feature = "fake-agent")]
fn pinned_files(args: &Args) -> Arc<dyn ovra_core::services::PinnedFiles> {
    if args.fake_agent {
        return Arc::new(ovra_core::fakes::FakePinnedFiles::default());
    }
    Arc::new(ovra_ext_host::PinnedDownloads::new(&args.data_dir))
}

#[cfg(not(feature = "fake-agent"))]
fn forge(_: &Args) -> Arc<dyn Forge> {
    Arc::new(GhForge::new())
}

/// With the fake agent, `--fake-forge` never runs `gh` or pushes.
#[cfg(feature = "fake-agent")]
fn forge(args: &Args) -> Arc<dyn Forge> {
    if !args.fake_forge {
        return Arc::new(GhForge::new());
    }
    tracing::warn!("using the fake forge");
    let fake = FakeForge::default();
    if let Ok(mut issues) = fake.0.issues.lock() {
        let issue = |number: u64, title: &str, text: &str| ovra_core::protocol::pr::Issue {
            number,
            title: title.to_owned(),
            url: format!("https://github.com/o/r/issues/{number}"),
            text: text.to_owned(),
            ..Default::default()
        };
        issues.push(issue(
            12,
            "Login button does nothing",
            "Clicking Log in on the start page does nothing.",
        ));
        issues.push(issue(9, "Dark theme contrast", "Labels are hard to read."));
    }
    Arc::new(fake)
}

/// [`ovra_core::fakes::MemoryForge`] whose `origin` has the project's
/// local branches, and whose pull requests come with checks.
#[cfg(feature = "fake-agent")]
#[derive(Debug, Default)]
struct FakeForge(ovra_core::fakes::MemoryForge);

#[cfg(feature = "fake-agent")]
impl Forge for FakeForge {
    fn status(
        &self,
        root: PathBuf,
        remote: String,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<ovra_core::protocol::pr::GhStatus>,
    > {
        self.0.status(root, remote)
    }

    fn fetch(
        &self,
        root: PathBuf,
        remote: String,
        branch: String,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<String>> {
        let key = (remote.clone(), branch.clone());
        let known = self.0.branches.lock().map(|b| b.contains_key(&key));
        if known.is_ok_and(|known| !known) {
            // The project's own branch stands in for the remote's.
            let local = std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["rev-parse", "--verify", "--quiet"])
                .arg(format!("refs/heads/{branch}^{{commit}}"))
                .output();
            if let Ok(out) = local.as_ref()
                && out.status.success()
                && let Ok(mut branches) = self.0.branches.lock()
            {
                let commit = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                branches.insert(key, commit);
            }
        }
        self.0.fetch(root, remote, branch)
    }

    fn push(
        &self,
        root: PathBuf,
        remote: String,
        commit: String,
        branch: String,
        expect: Option<String>,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<()>> {
        self.0.push(root, remote, commit, branch, expect)
    }

    fn create(
        &self,
        root: PathBuf,
        draft: ovra_core::protocol::pr::PrDraft,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<ovra_core::protocol::pr::PrInfo>,
    > {
        use ovra_core::protocol::pr::{CheckState, PrCheck};
        Box::pin(async move {
            let info = self.0.create(root, draft).await?;
            let check = |name: &str, state, run: u64| PrCheck {
                name: name.to_owned(),
                state,
                url: Some(format!("{}/checks?check={name}", info.url)),
                run: Some(run),
            };
            if let Ok(mut pulls) = self.0.pulls.lock()
                && let Some(pull) = pulls.get_mut(&info.number)
            {
                pull.checks = vec![
                    check("build", CheckState::Passed, 1),
                    check("test", CheckState::Failed, 2),
                    check("lint", CheckState::Pending, 3),
                ];
            }
            if let Ok(mut logs) = self.0.logs.lock() {
                logs.insert(2, "test notes ... FAILED\nerror: 1 test failed".to_owned());
            }
            Ok(info)
        })
    }

    fn find(
        &self,
        root: PathBuf,
        remote: String,
        branch: String,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<Option<ovra_core::protocol::pr::PrInfo>>,
    > {
        self.0.find(root, remote, branch)
    }

    fn view(
        &self,
        root: PathBuf,
        repo: String,
        number: u64,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<ovra_core::protocol::pr::PrStatus>,
    > {
        self.0.view(root, repo, number)
    }

    fn failed_log(
        &self,
        root: PathBuf,
        repo: String,
        run: u64,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<String>> {
        self.0.failed_log(root, repo, run)
    }

    fn issues(
        &self,
        root: PathBuf,
        remote: String,
        label: Option<String>,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<Vec<ovra_core::protocol::pr::IssueSummary>>,
    > {
        self.0.issues(root, remote, label)
    }

    fn my_pulls(
        &self,
        root: PathBuf,
        remote: String,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<Vec<ovra_core::services::MyPull>>,
    > {
        self.0.my_pulls(root, remote)
    }

    fn issue(
        &self,
        root: PathBuf,
        remote: String,
        number: u64,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<ovra_core::protocol::pr::Issue>,
    > {
        self.0.issue(root, remote, number)
    }

    /// Makes a small repository at `dest` in place of a download. For e2e,
    /// an address with `/hold/` in it waits to be cancelled and one with
    /// `/missing/` finds nothing.
    fn clone_repo(
        &self,
        id: ovra_core::protocol::projects::CloneId,
        url: String,
        dest: PathBuf,
        sink: ovra_core::services::EventSink,
        cancel: ovra_core::services::CloneCancel,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<()>> {
        use ovra_core::protocol::projects::{CloneStage, ProjectsEvent};
        use ovra_core::protocol::{ErrorCode, ProtocolError};
        Box::pin(async move {
            let failed = |code, text: &str| ProtocolError::new(code, text);
            if url.contains("/missing/") {
                return Err(failed(
                    ErrorCode::NotFound,
                    "No repository at that address, or your account cannot see it.",
                ));
            }
            std::fs::create_dir(&dest)
                .map_err(|_| failed(ErrorCode::Conflict, "a folder by that name is there"))?;
            let progress = || {
                sink.emit(ProjectsEvent::CloneProgress {
                    id,
                    stage: CloneStage::Receiving,
                    percent: 42,
                });
            };
            progress();
            if url.contains("/hold/") {
                // Again now and then, as git does: one early event alone
                // can come before the page listens for this clone.
                loop {
                    tokio::select! {
                        () = cancel.cancelled() => break,
                        () = tokio::time::sleep(std::time::Duration::from_millis(200)) => progress(),
                    }
                }
                let _ = std::fs::remove_dir_all(&dest);
                return Err(failed(ErrorCode::Conflict, "cancelled"));
            }
            let readme = format!("# {}\n", dest.file_name().unwrap_or_default().display());
            let wrote = std::fs::write(dest.join("README.md"), readme);
            let git = |args: &[&str]| {
                std::process::Command::new("git")
                    .arg("-C")
                    .arg(&dest)
                    .args(["-c", "user.name=Ovra", "-c", "user.email=fake@ovra.invalid"])
                    .args(args)
                    .output()
                    .is_ok_and(|out| out.status.success())
            };
            if wrote.is_err() || !git(&["init", "-q"]) || !git(&["add", "-A"]) {
                return Err(failed(ErrorCode::Internal, "the fake clone failed"));
            }
            git(&["commit", "-q", "-m", "first"]);
            Ok(())
        })
    }
}

#[cfg(not(feature = "fake-agent"))]
fn keep_awake(_: &Args) -> Arc<dyn KeepAwake> {
    Arc::new(ovra_power::SystemKeepAwake::default())
}

/// With the fake agent, a fake hold: tests must not keep the machine awake.
#[cfg(feature = "fake-agent")]
fn keep_awake(args: &Args) -> Arc<dyn KeepAwake> {
    if args.fake_agent {
        return Arc::new(ovra_core::fakes::FakeKeepAwake::default());
    }
    Arc::new(ovra_power::SystemKeepAwake::default())
}

#[cfg(not(feature = "fake-agent"))]
fn on_device(args: &Args) -> Arc<dyn ovra_core::services::OnDevice> {
    Arc::new(ovra_ondevice::SwiftOnDevice::new(&args.data_dir))
}

/// With the fake agent, a microphone that hears the same words each time
/// and no model of its own, so tasks are named as before.
#[cfg(feature = "fake-agent")]
fn on_device(args: &Args) -> Arc<dyn ovra_core::services::OnDevice> {
    if args.fake_agent {
        let mut fake = ovra_core::fakes::FakeOnDevice::hearing("Fix the export button");
        fake.can.model = false;
        return Arc::new(fake);
    }
    Arc::new(ovra_ondevice::SwiftOnDevice::new(&args.data_dir))
}

#[cfg(not(feature = "fake-agent"))]
fn power_source(_: &Args, builder: ovra_core::CoreBuilder) -> ovra_core::CoreBuilder {
    builder.power_source(Arc::new(ovra_power::SystemPowerSource))
}

/// With the fake agent, no power source: the real power never changes
/// what tests see.
#[cfg(feature = "fake-agent")]
fn power_source(args: &Args, builder: ovra_core::CoreBuilder) -> ovra_core::CoreBuilder {
    if args.fake_agent {
        return builder;
    }
    builder.power_source(Arc::new(ovra_power::SystemPowerSource))
}

#[cfg(not(feature = "fake-agent"))]
fn simulators(_: &Args) -> Arc<dyn Simulators> {
    Arc::new(ovra_simulator::XcodeSimulators::new())
}

/// With the fake agent, a fake Mac with one iPhone: tests never start a
/// real simulator.
#[cfg(feature = "fake-agent")]
fn simulators(args: &Args) -> Arc<dyn Simulators> {
    if args.fake_agent {
        return Arc::new(ovra_core::fakes::FakeSimulators::mac());
    }
    Arc::new(ovra_simulator::XcodeSimulators::new())
}

#[cfg(not(feature = "fake-agent"))]
fn agent_browser(args: &Args) -> Arc<dyn Browser> {
    chromium(args)
}

/// With the fake agent, `--fake-browser` gives a browser that starts nothing.
#[cfg(feature = "fake-agent")]
fn agent_browser(args: &Args) -> Arc<dyn Browser> {
    if !args.fake_browser {
        return chromium(args);
    }
    tracing::warn!("using the fake agent browser");
    Arc::new(fake_browser())
}

/// The user's Chromium found on `PATH`, in the sandbox; never downloaded.
fn chromium(args: &Args) -> Arc<dyn Browser> {
    let sandbox = services_sandbox(args);
    Arc::new(ovra_browser::ChromiumBrowser::new(sandbox, None))
}

#[cfg(not(feature = "fake-agent"))]
fn language_servers(args: &Args) -> Arc<dyn LanguageServers> {
    Arc::new(ovra_lsp::Servers::new(
        services_sandbox(args),
        args.data_dir.join("lsp"),
    ))
}

/// With the fake agent, `rust` files get the fake language server built
/// next to the daemon (`just build-headless`) instead of rust-analyzer,
/// and `typescript` a server that is never installed.
#[cfg(feature = "fake-agent")]
fn language_servers(args: &Args) -> Arc<dyn LanguageServers> {
    let sandbox = services_sandbox(args);
    let caches = args.data_dir.join("lsp");
    if !args.fake_agent {
        return Arc::new(ovra_lsp::Servers::new(sandbox, caches));
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let fake = exe.with_file_name(format!("fake-lsp{}", std::env::consts::EXE_SUFFIX));
    let def = ovra_lsp::ServerDef {
        language: "rust".into(),
        name: "fake-lsp".into(),
        program: fake,
        args: Vec::new(),
        install: "just build-headless".into(),
        env: Vec::new(),
        files: vec!["*.rs".into()],
    };
    // One that is never installed, so the missing-server hint can be seen.
    let missing = ovra_lsp::ServerDef {
        language: "typescript".into(),
        name: "fake-ts".into(),
        program: exe.with_file_name("fake-ts-not-installed"),
        args: Vec::new(),
        install: "(not installed in fake mode)".into(),
        env: Vec::new(),
        files: vec!["*.ts".into()],
    };
    Arc::new(ovra_lsp::Servers::with_known(
        sandbox,
        caches,
        vec![def, missing],
    ))
}

#[cfg(not(feature = "fake-agent"))]
fn resources(_: &Args) -> Arc<dyn ResourceMonitor> {
    Arc::new(SysResources::new())
}

/// The fake agent's processes do not exist: each of its sessions shows
/// the same made-up usage on a calm machine.
#[cfg(feature = "fake-agent")]
fn resources(args: &Args) -> Arc<dyn ResourceMonitor> {
    use ovra_core::fakes::{FakeResources, fake_pid};
    use ovra_core::protocol::agents::SessionId;
    use ovra_core::protocol::resources::Usage;
    if !args.fake_agent {
        return Arc::new(SysResources::new());
    }
    let fake = FakeResources::default();
    fake.set_system(16 << 30, 9 << 30, 18);
    for n in 1..=50 {
        let usage = Usage {
            memory_bytes: (380 + 20 * u64::from(n % 5)) << 20,
            cpu_percent: 4 + n % 7,
            processes: 3,
        };
        fake.set_tree(fake_pid(&SessionId(format!("s{n}"))), usage);
    }
    Arc::new(fake)
}

/// Claude through its own runtime, every other provider over ACP, each
/// sandboxed for this OS.
fn real_agents(args: &Args) -> Arc<dyn AgentRuntime> {
    let sandbox = || services_sandbox(args);
    Arc::new(ovra_core::runtimes::AgentRuntimes::new(vec![
        Arc::new(ClaudeCli::new(None, sandbox())),
        Arc::new(ovra_acp_client::AcpAgents::new(
            ovra_acp_client::known(),
            sandbox(),
        )),
    ]))
}

#[cfg(not(feature = "fake-agent"))]
fn agents(args: &Args) -> Arc<dyn AgentRuntime> {
    real_agents(args)
}

/// The fake agent asks to run a command and to edit a file, then waits for
/// replies; every reply gets one more command to approve. A task's
/// coordinator and workers play their own scripts.
#[cfg(feature = "fake-agent")]
fn agents(args: &Args) -> Arc<dyn AgentRuntime> {
    use ovra_core::fakes::{ScriptedAgent, Signals, Step};
    if !args.fake_agent {
        return real_agents(args);
    }
    tracing::warn!("using the scripted fake agent");
    let reply = || {
        vec![
            Step::Say("Checking the status."),
            Step::Use {
                tool: "Bash",
                input: serde_json::json!({ "command": "git status", "description": "Show status" }),
            },
        ]
    };
    let mut turns = vec![vec![
        Step::Stream("I will list the files, then fix the typo in README.md."),
        Step::Use {
            tool: "Bash",
            input: serde_json::json!({ "command": "ls -la", "description": "List files" }),
        },
        Step::Use {
            tool: "Edit",
            input: serde_json::json!({
                "file_path": "README.md",
                "old_string": "teh",
                "new_string": "the",
            }),
        },
        Step::Say("Done."),
    ]];
    turns.extend(std::iter::repeat_with(reply).take(20));
    // A task: the coordinator starts three workers, and each writes its notes
    // (after an approval) and asks for review; a comment on the review has it
    // rewrite them and ask again.
    let spawn = |name: &str| Step::Use {
        tool: "mcp__ovra__spawn_agent",
        input: serde_json::json!({ "name": name, "task": format!("Write the {name} notes.") }),
    };
    let coordinator = vec![vec![
        Step::Say("I will split this among three workers."),
        spawn("docs"),
        spawn("tests"),
        spawn("lint"),
        Step::Say("Three workers are on it."),
    ]];
    let worker = vec![
        vec![
            Step::Use {
                tool: "Write",
                input: serde_json::json!({ "file_path": "NOTES.md", "content": "Notes from a worker.\n" }),
            },
            Step::Use {
                tool: "mcp__ovra__request_review",
                input: serde_json::json!({ "summary": "Wrote NOTES.md." }),
            },
        ],
        vec![
            Step::Use {
                tool: "Write",
                input: serde_json::json!({ "file_path": "NOTES.md", "content": "Notes reworked after your comment.\n" }),
            },
            Step::Use {
                tool: "mcp__ovra__request_review",
                input: serde_json::json!({ "summary": "Reworked NOTES.md." }),
            },
        ],
    ];
    let script = ScriptedAgent::new(turns)
        .for_role(ovra_core::services::ToolRole::Coordinator, coordinator)
        .for_role(ovra_core::services::ToolRole::Worker, worker)
        .writes_files(|path, text| std::fs::write(path, text));
    // Sessions that browse say one thing, ask nothing, and report a fake
    // sandbox behind their netproxy.
    let browsing = ScriptedAgent::new(vec![vec![Step::Say("I will look at the page.")]]);
    // Sessions for tasks that start with "Sandboxed" run the tests twice in
    // the same fake sandbox, so a rule from the first approval can decide
    // the second.
    let npm_test = || Step::Use {
        tool: "Bash",
        input: serde_json::json!({ "command": "npm test", "description": "Run the tests" }),
    };
    let sandboxed = ScriptedAgent::new(vec![vec![
        npm_test(),
        npm_test(),
        Step::Say("The tests ran twice."),
    ]]);
    for agent in [&browsing, &sandboxed] {
        if let Ok(mut sandbox) = agent.sandbox.lock() {
            *sandbox = Some(ovra_core::protocol::agents::SandboxReport {
                name: "fake sandbox for tests".into(),
                network: ovra_core::protocol::agents::SandboxNetwork::Proxy,
                gaps: vec!["everything: nothing is confined".into()],
            });
        }
    }
    // Sessions for tasks that start with "Background" leave the tests
    // running in the background as their turn ends.
    let background = ScriptedAgent::new(vec![vec![
        Step::Background(&["Run both test targets"]),
        Step::Say("The tests run in the background; I will write the result when they finish."),
    ]]);
    // Sessions that stream are caught mid-sentence until interrupted.
    let streaming = ScriptedAgent::new(vec![vec![Step::Partial(
        "Reading the code first, then I will run the tests",
    )]]);
    // The git panel's agent actions (docs/specs/git-agent-actions.md): each
    // answers as the real agent is asked to, for the e2e repository's files.
    let say = |text: &'static str| ScriptedAgent::new(vec![vec![Step::Say(text)]]);
    let git_actions = vec![
        (
            "Suggest commits",
            say("Two commits.\n```json\n{\"commits\": [\
                 {\"message\": \"docs: greet the world\", \"files\": [\"README.md\"]},\
                 {\"message\": \"chore: add new.txt\", \"files\": [\"new.txt\"]}]}\n```"),
        ),
        (
            "Write a commit message",
            say("```text\nchore: update the staged files\n```"),
        ),
        (
            "Summarize what's new",
            say("- A new file, other.txt, came in.\n- Nothing else changed."),
        ),
        (
            "Explain the conflicts",
            say("Both sides changed the same line; keep the one you want and stage the file."),
        ),
        // An answer that lists numbered items, which the person can hand to
        // agents of their own (ui/src/agents/items.ts).
        (
            "Find bugs",
            say("Found two.\n\n## Ready to start\n1. **Race** in `watch.rs`\n2. Typo in README.md"),
        ),
        // Each item handed on from that answer ends at once, asking nothing.
        ("Item ", say("Done.")),
        // A list whose items run to the column's end: Reply arrows beside
        // them keep off the words (ui/src/agents/ReplyPoint.svelte).
        (
            "Wide items",
            say("Two points.\n\n\
                 1. Give the agent a way to check its own result, such as tests or a screenshot, and do not take its word for it; \
                 a claim without a check is a guess, however sure it sounds.\n\
                 2. Keep each step small enough to read in one sitting, so a mistake shows before the next step builds on it \
                 and the whole change stays easy to undo.\n   \
                 - A nested point that also runs on long enough to reach the end of the line and wrap below it."),
        ),
        // Reviews' "Explain these changes" (ui/src/inbox/explain.ts).
        (
            "Explain these changes",
            say(
                "Here is what changed.\n```json\n{\"overall\": [\"The agent tidied up the notes so they read better.\"], \
                 \"files\": [{\"path\": \"NOTES.md\", \"explanation\": \"Adds a line about the agent's work.\"}]}\n```",
            ),
        ),
        // Reviews' "Second opinion" (ui/src/inbox/second-opinion.ts).
        (
            "Review these changes",
            say("One thing.\n- [medium] NOTES.md:1 - The note does not say which worker wrote it."),
        ),
        // A task that writes a README: an answer that ends
        // with the three-line summary (agents/roles/task.md).
        (
            "Write a README.md",
            say(
                "I read the code and wrote the README.\n\nDone: wrote README.md\n\
                 Checked: every command in it ran\nLeft: Nothing",
            ),
        ),
    ];
    // Sessions for tasks that start with "Checkpoint" write one file per
    // turn, so going back to a turn has something to set back.
    let write = |file: &str| Step::Use {
        tool: "Write",
        input: serde_json::json!({ "file_path": file, "content": format!("{file} from the agent\n") }),
    };
    let checkpoints = ScriptedAgent::new(vec![
        vec![write("one.txt"), Step::Say("Wrote one.txt.")],
        vec![write("two.txt"), Step::Say("Wrote two.txt.")],
    ])
    .writes_files(|path, text| std::fs::write(path, text))
    .runs_hooks();
    // Tasks that start with "Site" write a web page, for Preview without a server.
    let site = ScriptedAgent::new(vec![vec![
        Step::Use {
            tool: "Write",
            input: serde_json::json!({
                "file_path": "site/index.html",
                "content": "<!doctype html><title>Slides</title><h1 id=\"title\">Slides</h1>\n",
            }),
        },
        Step::Say("Made the slides."),
    ]])
    .writes_files(|path, text| {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)
    });
    // Tasks that start with "Harsh" bring the data that breaks layouts
    // (tests/e2e/ux/harsh-list.ts): a long message with a wide code block and a
    // table, a 400-character command without spaces, then a file to review.
    let harsh = ScriptedAgent::new(vec![vec![
        Step::Say(HARSH_MESSAGE),
        Step::Use {
            tool: "Bash",
            input: serde_json::json!({
                "command": harsh_command(),
                "description": "Fetch the build artifacts for every platform and check them",
            }),
        },
        Step::Use {
            tool: "Write",
            input: serde_json::json!({ "file_path": "HARSH.md", "content": "Harsh data.\n" }),
        },
        // A long summary with leads, a result in words and a few things left (ui/src/review/LookSummary.svelte).
        Step::Use {
            tool: "mcp__ovra__request_review",
            input: serde_json::json!({ "summary": "Done: Version: Flutter 3.41.9 to 3.50.2 and Dart 3.14.2 in .fvmrc, pubspec.yaml, main.yaml, ci_post_clone.sh, CLAUDE.md and SETUP.md. \
                Dependencies: freezed 4.0.3, pdfrx 2.13.1 and font_awesome_flutter 11, without which the project did not build on the new SDK. \
                Codegen: regenerated every *.freezed.dart and *.g.dart file. Pods: updated Podfile.lock.\n\
                Checked: The tests are the same as before the upgrade: 598 pass and the same 38 fail.\n\
                Left: 88 deprecation notes about material.dart stay; the automatic fix breaks about 20 test files, so it is a task of its own. \
                The iOS build was not tried on a device or a simulator." }),
        },
    ]])
    .writes_files(|path, text| std::fs::write(path, text));
    // Tasks that start with "Split" go through the Coordinator in eight
    // parts with long names (tests/e2e/ux/harsh-list.ts); each part plays the
    // workers' script.
    let split = ScriptedAgent::new(Vec::new()).for_role(
        ovra_core::services::ToolRole::Coordinator,
        vec![
            std::iter::once(Step::Say("I will split this among eight parts."))
                .chain(SPLIT_PARTS.iter().map(|name| Step::Use {
                    tool: "mcp__ovra__spawn_agent",
                    input: serde_json::json!({ "name": name, "task": format!("Write the {name} notes.") }),
                }))
                .collect(),
        ],
    );
    // Tasks that start with "Long" have a long conversation: forty messages
    // and twenty reads, asking nothing.
    let long = ScriptedAgent::new(vec![
        (0..20)
            .flat_map(|i| {
                [
                    Step::Say(LONG_LINES[2 * i % LONG_LINES.len()]),
                    Step::Use {
                        tool: "Read",
                        input: serde_json::json!({ "file_path": "README.md" }),
                    },
                    Step::Say(LONG_LINES[(2 * i + 1) % LONG_LINES.len()]),
                ]
            })
            .collect(),
    ]);
    // Tasks that start with "Follow" say twelve long lines, then write a new
    // one every 100 ms for eight seconds, streaming each: the person
    // scrolls while text comes in (tasks.spec, "scrolling up while text
    // streams in").
    let follow = ScriptedAgent::new(vec![
        (0..12)
            .map(|i| Step::Say(LONG_LINES[i % LONG_LINES.len()]))
            .chain((0..80).flat_map(|i| {
                [
                    Step::Wait(100),
                    Step::Stream(LONG_LINES[i % LONG_LINES.len()]),
                ]
            }))
            .collect(),
    ]);
    // Tasks that start with "Reflow" say twelve long lines, read twice
    // (steps that fold once the answer comes), then stream two answers:
    // the view stays at the end through the fold and each answer that
    // replaces its streamed text; a reply brings thirty lines more after
    // a moment, for the person to come back to (tasks.spec, "a
    // conversation keeps its end in view").
    let reflow = ScriptedAgent::new(vec![
        (0..12)
            .map(|i| Step::Say(LONG_LINES[i % LONG_LINES.len()]))
            .chain([
                Step::Use {
                    tool: "Read",
                    input: serde_json::json!({ "file_path": "README.md" }),
                },
                Step::Use {
                    tool: "Read",
                    input: serde_json::json!({ "file_path": "NOTES.md" }),
                },
                Step::Wait(500),
                Step::Stream(LONG_LINES[0]),
                Step::Wait(500),
                Step::Stream(LONG_LINES[1]),
            ])
            .collect(),
        // A reply: a moment to leave the task, then more lines than a screen holds.
        std::iter::once(Step::Wait(600))
            .chain((0..30).map(|i| Step::Say(LONG_LINES[i % LONG_LINES.len()])))
            .collect(),
    ]);
    // Tasks that start with "Scroll" have a very long conversation of rich
    // Markdown (code, tables, lists) to measure scrolling
    // (tests/e2e/ux/smooth.ts); a reply makes it answer every 100 ms for
    // eight seconds, so the person scrolls while messages arrive.
    let scroll = ScriptedAgent::new(vec![
        (0..120)
            .flat_map(|i| {
                [
                    Step::Say(SCROLL_ANSWERS[2 * i % SCROLL_ANSWERS.len()]),
                    Step::Use {
                        tool: "Grep",
                        input: serde_json::json!({ "pattern": "notification", "path": "src" }),
                    },
                    Step::Say(SCROLL_ANSWERS[(2 * i + 1) % SCROLL_ANSWERS.len()]),
                ]
            })
            .collect(),
        (0..80)
            .flat_map(|i| {
                [
                    Step::Wait(100),
                    Step::Stream(SCROLL_ANSWERS[i % SCROLL_ANSWERS.len()]),
                ]
            })
            .collect(),
    ]);
    // Tasks that start with "Huge" write a new file of 3,000 lines and ask
    // for review, to measure scrolling a long review diff (smooth.ts).
    let huge_text: String = (0..3000)
        .map(|i| {
            if i % 50 == 0 {
                format!(
                    "export const row{i} = \"{}\";\n",
                    "a-very-long-generated-identifier-without-any-space-".repeat(8)
                )
            } else {
                format!(
                    "export const row{i} = {{ id: {i}, name: \"row {i}\", enabled: {} }};\n",
                    i % 2 == 0
                )
            }
        })
        .collect();
    let huge = ScriptedAgent::new(vec![vec![
        Step::Use {
            tool: "Write",
            input: serde_json::json!({ "file_path": "huge-review.ts", "content": huge_text }),
        },
        Step::Use {
            tool: "mcp__ovra__request_review",
            input: serde_json::json!({ "summary": "Wrote huge-review.ts." }),
        },
    ]])
    .writes_files(|path, text| std::fs::write(path, text));
    // Tasks that start with "Triage" go through the Coordinator: its one
    // part asks for review mid-turn and then writes its report; the task
    // goes on once the part's turn ends (docs/specs/coordinator-lead.md).
    let triage = ScriptedAgent::new(Vec::new())
        .for_role(
            ovra_core::services::ToolRole::Coordinator,
            vec![
                vec![
                    Step::Use {
                        tool: "mcp__ovra__spawn_agent",
                        input: serde_json::json!({ "name": "feedback-triage", "title": "Sort the feedback", "task": "Sort the feedback into areas." }),
                    },
                    Step::Say("The part is on it. I go on when its report is in."),
                ],
                vec![Step::Say(
                    "Its report is in: 33 items in 6 areas. Next I hand the areas to parts.",
                )],
            ],
        )
        .for_role(
            ovra_core::services::ToolRole::Worker,
            vec![vec![
                Step::Use {
                    tool: "mcp__ovra__request_review",
                    input: serde_json::json!({ "summary": "Done: sorted 33 items into 6 areas.\nChecked: Not checked\nLeft: Nothing" }),
                },
                Step::Say("Report: 33 items in 6 areas, two questions for the designer."),
            ]],
        );
    // Tasks that start with "Relay" start two parts: a quick one asks for
    // review at once, a slow one works on until the lead's turn that
    // heard the quick one ended (and a moment more), so the task is not
    // done until both are in.
    let relay_signals = Signals::default();
    let relay = ScriptedAgent::new(Vec::new())
        .shares_signals(&relay_signals)
        .for_role(
            ovra_core::services::ToolRole::Coordinator,
            vec![
                vec![
                    Step::Use {
                        tool: "mcp__ovra__spawn_agent",
                        input: serde_json::json!({ "name": "relay-quick", "task": "Relay part: quick" }),
                    },
                    Step::Use {
                        tool: "mcp__ovra__spawn_agent",
                        input: serde_json::json!({ "name": "relay-slow", "task": "Relay part: slow" }),
                    },
                    Step::Say("Two parts are on it."),
                ],
                vec![
                    Step::Say("One part is in; I wait for the other."),
                    Step::Signal("lead waits"),
                ],
                vec![Step::Say("Both parts are in.")],
            ],
        )
        .for_role(
            ovra_core::services::ToolRole::Worker,
            vec![vec![
                Step::Use {
                    tool: "Write",
                    input: serde_json::json!({ "file_path": "RELAY.md", "content": "relayed\n" }),
                },
                Step::Use {
                    tool: "mcp__ovra__request_review",
                    input: serde_json::json!({ "summary": "Done: wrote RELAY.md\nChecked: Not checked\nLeft: Nothing" }),
                },
            ]],
        )
        .writes_files(|path, text| std::fs::write(path, text));
    let relay_slow = ScriptedAgent::new(Vec::new())
        .shares_signals(&relay_signals)
        .for_role(
            ovra_core::services::ToolRole::Worker,
            vec![vec![
                Step::Until("lead waits"),
                Step::Wait(300),
                Step::Say("Checked the server."),
            ]],
        );
    // Tasks that start with "Questions" ask the person two questions on the
    // board and keep working (docs/specs/deferred-questions.md).
    let questions = ScriptedAgent::new(Vec::new()).for_role(
        ovra_core::services::ToolRole::Coordinator,
        vec![vec![
            Step::Use {
                tool: "mcp__ovra__ask",
                input: serde_json::json!({
                    "to": "person",
                    "question": "#08 Tab bar icons look blurry on iPhone SE. Redraw or switch?",
                    "options": ["Switch to SF Symbols", "Redraw at @3x", "Leave as is"],
                    "consequences": ["Sharp at every size; 3 icons change shape slightly", "Keeps the look; needs the designer's files", "Ships 2.4 with the blur"],
                    "recommended": 0,
                    "reason": "Same look as the system, no files to wait for.",
                    "meanwhile": "fixing #10 to #14, spacing",
                    "waits_on": "#08 and #09"
                }),
            },
            Step::Use {
                tool: "mcp__ovra__ask",
                input: serde_json::json!({
                    "to": "person",
                    "question": "Dark screenshots too, or light only?",
                    "options": ["Light only", "Light and dark"],
                    "consequences": ["Ready now", "About 40 minutes more"],
                    "recommended": 0
                }),
            },
            Step::Say("Two questions wait for you; I go on with the rest."),
        ]],
    );
    // Tasks that start with "Todo" end their first answer with a report whose
    // Needs you holds a question in words, a step for the person and a
    // question with options; the core puts each on the board. A third answer would mean an answer went
    // to the lead twice.
    let todo = ScriptedAgent::new(Vec::new()).for_role(
        ovra_core::services::ToolRole::Coordinator,
        vec![
            vec![Step::Say(
                "The bug does not show on the copy of the screen.\n\n\
                 ## Needs you\n\
                 - How should the cause be proven?\n\
                 - todo: Sign in to the dev account on the bug63964 simulator.\n\
                 - Which system should the next check run on?\n\
                 \x20 - iOS 27.2 on the simulator, filmed at 120 frames a second next to the log, so the moment the tap lands can be matched with the line it should hit (recommended)\n\
                 \x20 - iOS 18.6 on the oldest phone in the drawer, without filming, which is quicker but only says whether the bug shows at all",
            )],
            vec![Step::Say("Thanks: the check goes on.")],
            vec![Step::Say("Thanks again: the check goes on.")],
            vec![Step::Say("A third answer.")],
        ],
    );
    // Tasks that start with "Plan and " walk the Coordinator-as-partner flow
    // (docs/specs/coordinator-partner.md) for UX reviews: the lead sets its
    // steps, says what it chose, starts two parts and asks the person one
    // gathered question; each part asks its lead, asks for a site and
    // waits for review.
    let steps = |current: u32| Step::Use {
        tool: "mcp__ovra__set_steps",
        input: serde_json::json!({
            "steps": [
                "Read how sign-in works now",
                "Add the Apple button to the sign-in page",
                "Check the server accepts Apple tokens",
                "Test the whole sign-in",
            ],
            "current": current,
        }),
    };
    let part = |name: &str, task: &str| Step::Use {
        tool: "mcp__ovra__spawn_agent",
        input: serde_json::json!({ "name": name, "task": format!("Plan part: {task}") }),
    };
    let plan = ScriptedAgent::new(Vec::new())
        .for_role(
            ovra_core::services::ToolRole::Coordinator,
            vec![
                vec![
                    steps(0),
                    Step::Say(
                        "Plan: one part adds the button, one checks the server.\n\n\
                         The Apple button goes under the Google one, as on the other pages.",
                    ),
                    part("apple-button", "add the Apple button to the sign-in page."),
                    part("apple-server", "check the server accepts Apple tokens."),
                    steps(1),
                ],
                vec![
                    steps(2),
                    Step::Use {
                        tool: "mcp__ovra__ask",
                        input: serde_json::json!({
                            "to": "person",
                            "question": "Should Apple sign-in show in the phone app too, or only on the website?",
                            "options": ["Website and phone app", "Website only"],
                            "consequences": ["One more screen to change", "Ready sooner; the phone app stays as it is"],
                            "recommended": 0,
                            "reason": "People who sign in with Apple mostly use iPhones.",
                            "meanwhile": "checking the server",
                        }),
                    },
                    Step::Say("One question waits for you; the parts go on."),
                ],
                vec![steps(3), Step::Say("I test on the website first, then the phone app.")],
            ],
        )
        .for_role(
            ovra_core::services::ToolRole::Worker,
            vec![vec![
                Step::Use {
                    tool: "mcp__ovra__ask",
                    input: serde_json::json!({
                        "to": "person",
                        "question": "Black or white Apple button?",
                        "options": ["Black", "White"],
                        "recommended": 0,
                        "reason": "Apple's guide prefers black on a light page.",
                    }),
                },
                Step::Use {
                    tool: "Write",
                    input: serde_json::json!({ "file_path": "SIGN_IN.md", "content": "Sign in with Apple.\n" }),
                },
                Step::Use {
                    tool: "mcp__ovra__request_settings_change",
                    input: serde_json::json!({
                        "changes": [{ "key": "site", "site": { "host": "appleid.apple.com" } }],
                        "reason": "The sign-in check calls Apple's server.",
                    }),
                },
                Step::Use {
                    tool: "mcp__ovra__request_review",
                    input: serde_json::json!({ "summary": "Done: wrote SIGN_IN.md\nChecked: Not checked\nLeft: Nothing" }),
                },
            ]],
        )
        .writes_files(|path, text| std::fs::write(path, text));
    // Tasks that start with "Broken" fail as an overloaded API does, also
    // when Ovra resumes them once (docs/specs/coordinator-lead.md).
    let fail = || vec![Step::Fail("API Error: 529 Overloaded")];
    let broken = ScriptedAgent::new(vec![fail(), fail(), fail()]);
    Arc::new(FakeAgent {
        script,
        broken,
        triage,
        relay,
        relay_slow,
        questions,
        todo,
        plan,
        harsh,
        split,
        long,
        follow,
        reflow,
        scroll,
        huge,
        git_actions,
        browsing,
        sandboxed,
        background,
        streaming,
        checkpoints,
        site,
        claude: ClaudeCli::new(None, services_sandbox(args)),
    })
}

/// A 400-character command without a space to break it.
#[cfg(feature = "fake-agent")]
fn harsh_command() -> String {
    let mut command = String::from("curl --fail https://artifacts.example.invalid/");
    while command.len() < 400 {
        command.push_str("builds/release-candidate-x86_64-unknown-linux-gnu/");
    }
    command.truncate(400);
    command
}

/// An agent message as long and wide as real ones get.
#[cfg(feature = "fake-agent")]
const HARSH_MESSAGE: &str = concat!(
    "I read `crates/very-long-crate-name-for-the-integration-layer/src/orchestration/review/snapshots/mod.rs` first.\n\n",
    "The build reads its settings from three places, and the order matters when two of them disagree. ",
    "I will fetch the artifacts for every platform, compare them with the ones from last night, and write down what differs.\n\n",
    "```text\n",
    "target/release-candidate/x86_64-unknown-linux-gnu/ovra-daemon-with-a-very-long-name-and-more  4 821 337 bytes  sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08\n",
    "target/release-candidate/aarch64-apple-darwin/ovra-daemon-with-a-very-long-name-and-even-more  4 790 112 bytes  sha256:60303ae22b998861bce3b28f33eec1be758a213c86c93c076dbe9f558c11c752\n",
    "```\n\n",
    "```sh\n",
    "cargo build --release --target x86_64-unknown-linux-gnu --features fake-agent,headless --config profile.release.debug=true\n",
    "```\n\n",
    "| Platform | Size | Before | After | Change | Time | Cache | Notes on `cfg` |\n",
    "| --- | --- | --- | --- | --- | --- | --- | --- |\n",
    "| x86_64-unknown-linux-gnu | 4.8 MB | 4.7 MB | 4.8 MB | +2.1% | 41 s | warm | new `sandbox` flags for the helper |\n",
    "| aarch64-apple-darwin | 4.7 MB | 4.7 MB | 4.7 MB | 0.0% | 39 s | cold | nothing changed |\n\n",
    "Next I run `just perf`.",
);

/// What a "Scroll" conversation says, in turn: answers as long and as
/// mixed as a real agent's.
#[cfg(feature = "fake-agent")]
const SCROLL_ANSWERS: [&str; 6] = [
    "## What I found\n\nThe settings page renders **every** notification row at once, and each row reads the store twice:\n\n```ts\nexport function rows(store: Store): Row[] {\n  return store.notifications.map((n) => ({\n    id: n.id,\n    label: store.labels[n.id] ?? n.id,\n    enabled: store.enabled.has(n.id),\n    help: helpText(n),\n  }));\n}\n```\n\nThat is fine for 20 rows and slow for 2,000.",
    "| File | Lines | Change |\n| --- | ---: | --- |\n| `src/settings/notifications/List.svelte` | 214 | rows drawn lazily |\n| `src/settings/notifications/Row.svelte` | 88 | one store read |\n| `src/settings/store.ts` | 131 | `labels` kept in a map |\n| `tests/settings.spec.ts` | 57 | new test for 2,000 rows |\n\nFour files, about 490 lines in all.",
    "I ran the tests:\n\n```text\n$ pnpm test settings\n PASS  tests/settings.spec.ts (12 tests) 1.82 s\n PASS  tests/store.spec.ts (31 tests) 0.94 s\n\nTest Files  2 passed (2)\n     Tests  43 passed (43)\n```\n\nAll green. Next I check the page by hand with the long list.",
    "Plan for the rest:\n\n1. Move `helpText` out of the row so it runs once per notification type.\n2. Keep the switch state in a `Set` instead of an array (`O(1)` lookups).\n3. Draw only the rows on screen; the list is a plain `overflow: auto` box today.\n   - keep keyboard focus when rows are recycled\n   - keep the sticky header\n4. Add a test that opens 2,000 rows and checks the first paint.\n\n> The old page did the same work on every key press in the search box, so typing was slow too.",
    "The diff so far:\n\n```diff\n-  const enabled = store.enabled.includes(n.id);\n+  const enabled = store.enabled.has(n.id);\n-  {#each rows(store) as row}\n+  {#each visible as row (row.id)}\n     <Row {row} />\n   {/each}\n```\n\nAnd in `store.ts` the array became a `Set`, with `toJSON` keeping the saved file the same.",
    "Short note: `crates/very-long-crate-name-for-the-integration-layer/src/settings/notifications/mod.rs` still builds the labels on the server side, so the page only needs to read them. I leave that file as it is.",
];

/// The parts of a task that starts with "Split": names as long
/// as a part may have (40 characters).
#[cfg(feature = "fake-agent")]
const SPLIT_PARTS: [&str; 8] = [
    "customer-portal-notification-settings-mv",
    "shared-billing-integration-package-clean",
    "old-links-redirect-table-for-every-route",
    "documentation-for-the-new-settings-pages",
    "end-to-end-tests-for-the-billing-flows",
    "accessibility-pass-over-settings-forms-x",
    "copy-review-of-every-label-and-help-text",
    "performance-budget-for-the-portal-bundle",
];

/// What a long conversation says, in turn.
#[cfg(feature = "fake-agent")]
const LONG_LINES: [&str; 4] = [
    "I read the README again to check how the settings are described.",
    "The settings page lists every notification on its own row, and each row has a switch, a label, a short help text and a link to the place where that notification is sent from, so a long list of them needs a list that scrolls on its own while the header stays put.",
    "- one\n- two\n- three\n\nThree places read the same value.",
    "Next I compare `crates/very-long-crate-name-for-the-integration-layer/src/settings/notifications/mod.rs` with the old page.",
];

/// A grey page with a dark bar, 64x40 (a 1280x800 viewport scaled down).
#[cfg(feature = "fake-agent")]
const FAKE_FRAME: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDACgcHiMeGSgjISMtKygwPGRBPDc3PHtYXUlkkYCZlo+AjIqgtObDoKrarYqMyP/L2u71////m8H////6/+b9//j/wAALCAAoAEABAREA/8QAGQABAAIDAAAAAAAAAAAAAAAAAAQGAQMF/8QAIBABAAIBBAIDAAAAAAAAAAAAAAEDAhVSkdEEETRysf/aAAgBAQAAPwDrAAAAACtgLB43xqvpH42AhaXRvs5jo0ujfZzHRpdG+zmOjS6N9nMdJmGEYV44R79YxER7ZAAAf//Z";

#[cfg(feature = "fake-agent")]
fn fake_browser() -> ovra_core::fakes::FakeBrowser {
    let browser = ovra_core::fakes::FakeBrowser::default();
    let bar = serde_json::json!({
        "pick_id": "", "url": "", "selector": "main > button.save", "locator": "button \"Save\"",
        "tag": "button", "text": "Save", "html": "<button class=\"save\">Save</button>",
        "rect": {"x": 160, "y": 320, "width": 640, "height": 200},
        "styles": {"color": "rgb(255, 255, 255)", "background-color": "rgb(60, 60, 60)"},
    });
    if let (Ok(mut element), Ok(mut frame)) = (browser.element.lock(), browser.on_screencast.lock())
    {
        *element = serde_json::from_value(bar).ok();
        *frame = Some(FAKE_FRAME.to_owned());
    }
    browser
}

/// Plays the script, is always set up, and reads project configuration
/// like the real runtime so the trust flow can be tried.
#[cfg(feature = "fake-agent")]
#[derive(Debug)]
struct FakeAgent {
    script: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Browse".
    browsing: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Sandboxed".
    sandboxed: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Background".
    background: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Stream".
    streaming: ovra_core::fakes::ScriptedAgent,
    /// For the git panel's agent actions, the "Write a README" starter and "Find bugs", by the start of their prompt.
    git_actions: Vec<(&'static str, ovra_core::fakes::ScriptedAgent)>,
    /// For tasks that start with "Checkpoint".
    checkpoints: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Site".
    site: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Harsh".
    harsh: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Split".
    split: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Long".
    long: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Follow".
    follow: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Reflow".
    reflow: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Scroll".
    scroll: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Huge".
    huge: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Broken", and Ovra's retry of them.
    broken: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Triage", and their part.
    triage: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Relay", and their quick part.
    relay: ovra_core::fakes::ScriptedAgent,
    /// For the slow part of a "Relay" task.
    relay_slow: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Questions".
    questions: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Todo".
    todo: ovra_core::fakes::ScriptedAgent,
    /// For tasks that start with "Plan and ", and their parts.
    plan: ovra_core::fakes::ScriptedAgent,
    claude: ClaudeCli,
}

#[cfg(feature = "fake-agent")]
impl AgentRuntime for FakeAgent {
    fn providers(&self) -> Vec<ovra_core::protocol::agents::ProviderInfo> {
        self.claude.providers()
    }

    fn start(
        &self,
        spec: ovra_core::services::AgentSpec,
        host: ovra_core::services::AgentHost,
    ) -> ovra_core::services::Result<Box<dyn ovra_core::services::RunningAgent>> {
        if spec.prompt.starts_with("Browse") {
            return self.browsing.start(spec, host);
        }
        if spec.prompt.starts_with("Sandboxed") {
            return self.sandboxed.start(spec, host);
        }
        if let Some((_, agent)) = self
            .git_actions
            .iter()
            .find(|(start, _)| spec.prompt.starts_with(start))
        {
            return agent.start(spec, host);
        }
        if spec.prompt.starts_with("Background") {
            return self.background.start(spec, host);
        }
        if spec.prompt.starts_with("Stream") {
            return self.streaming.start(spec, host);
        }
        if spec.prompt.starts_with("Checkpoint") {
            return self.checkpoints.start(spec, host);
        }
        if spec.prompt.starts_with("Harsh") {
            return self.harsh.start(spec, host);
        }
        if spec.prompt.starts_with("Site") {
            return self.site.start(spec, host);
        }
        if spec.prompt.starts_with("Split") {
            return self.split.start(spec, host);
        }
        if spec.prompt.starts_with("Long") {
            return self.long.start(spec, host);
        }
        if spec.prompt.starts_with("Follow") {
            return self.follow.start(spec, host);
        }
        if spec.prompt.starts_with("Reflow") {
            return self.reflow.start(spec, host);
        }
        if spec.prompt.starts_with("Scroll") {
            return self.scroll.start(spec, host);
        }
        if spec.prompt.starts_with("Huge") {
            return self.huge.start(spec, host);
        }
        if spec.prompt.starts_with("Triage") || spec.prompt.contains("Sort the feedback") {
            return self.triage.start(spec, host);
        }
        if spec.prompt.contains("Relay part: slow") {
            return self.relay_slow.start(spec, host);
        }
        if spec.prompt.starts_with("Relay") || spec.prompt.contains("Relay part:") {
            return self.relay.start(spec, host);
        }
        if spec.prompt.starts_with("Questions") {
            return self.questions.start(spec, host);
        }
        if spec.prompt.starts_with("Todo") {
            return self.todo.start(spec, host);
        }
        if spec.prompt.starts_with("Plan and ") || spec.prompt.contains("Plan part:") {
            return self.plan.start(spec, host);
        }
        if spec.prompt.starts_with("Broken") || spec.prompt.contains("529 Overloaded") {
            return self.broken.start(spec, host);
        }
        self.script.start(spec, host)
    }

    fn aside(
        &self,
        spec: ovra_core::services::AgentSpec,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<String>> {
        self.script.aside(spec)
    }

    fn answer_once(
        &self,
        spec: ovra_core::services::AgentSpec,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<String>> {
        self.script.answer_once(spec)
    }

    fn answer_streaming(
        &self,
        spec: ovra_core::services::AgentSpec,
        partial: ovra_core::services::Partial,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<String>> {
        self.script.answer_streaming(spec, partial)
    }

    fn ask_once(
        &self,
        spec: ovra_core::services::AgentSpec,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<String>> {
        self.script.ask_once(spec)
    }

    /// Ready, except an account whose folder is named `.claude-sandbox...`
    /// and has no login file: it stands for one signed out in a sandbox that
    /// keeps logins in a file (`docs/specs/sandbox-sign-in.md`).
    fn setup(
        &self,
        _: ovra_core::protocol::agents::AgentKind,
        path: Option<PathBuf>,
        config_dir: Option<PathBuf>,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::protocol::agents::AgentSetup> {
        use ovra_core::protocol::agents::SetupState;
        let state = match config_dir {
            Some(dir) if sandbox_signed_out(&dir) => SetupState::SignedOutInSandbox,
            _ => SetupState::Ready,
        };
        Box::pin(async move {
            ovra_core::protocol::agents::AgentSetup {
                path: path.map(|p| p.to_string_lossy().into_owned()),
                executable: None,
                version: None,
                state,
                billing: None,
                api_key_in_env: false,
                install: None,
            }
        })
    }

    /// Signs such an account in: makes its (empty) login file.
    fn sign_in(
        &self,
        _: ovra_core::protocol::agents::AgentKind,
        _: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        _: ovra_core::services::ProfileNetwork,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<()>> {
        let made = match config_dir {
            Some(dir) if sandbox_signed_out(&dir) => std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(dir.join(".credentials.json"), "{}"))
                .map_err(|e| {
                    ovra_core::protocol::ProtocolError::new(
                        ovra_core::protocol::ErrorCode::Internal,
                        e.to_string(),
                    )
                }),
            _ => Err(ovra_core::protocol::ProtocolError::new(
                ovra_core::protocol::ErrorCode::Unavailable,
                "the fake agent signs in only .claude-sandbox folders",
            )),
        };
        Box::pin(async move { made })
    }

    fn project_config(
        &self,
        root: PathBuf,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<ovra_core::protocol::agents::ProjectAgentConfig>,
    > {
        self.claude.project_config(root)
    }

    /// The conversations a test wrote to `.fake-terminal-conversations.json`
    /// in the folder, as the core gets them; none without that file.
    fn conversations(
        &self,
        _: ovra_core::protocol::agents::AgentKind,
        cwd: PathBuf,
        _: Option<PathBuf>,
        limit: usize,
    ) -> ovra_core::services::BoxFuture<'_, Vec<ovra_core::protocol::agents::TerminalConversation>>
    {
        let file = cwd.join(".fake-terminal-conversations.json");
        let mut found: Vec<ovra_core::protocol::agents::TerminalConversation> = std::fs::read(file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        found.truncate(limit);
        Box::pin(async move { found })
    }

    /// A shell that says the command the real one would run, then waits.
    fn resume_command(
        &self,
        resume: ovra_core::services::ResumeCommand,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<ovra_core::services::CommandLine>,
    > {
        let line = ovra_core::services::CommandLine {
            program: PathBuf::from("/bin/sh"),
            args: vec![
                "-c".into(),
                "printf '$ claude --resume %s\\n' \"$1\"; exec cat".into(),
                "sh".into(),
                resume.id.into(),
            ],
            env: Vec::new(),
            cwd: resume.cwd,
        };
        Box::pin(async move { Ok(line) })
    }
}

/// Whether the fake agent's account folder `dir` is signed out in the
/// sandbox: see `FakeAgent::setup`.
#[cfg(feature = "fake-agent")]
fn sandbox_signed_out(dir: &std::path::Path) -> bool {
    dir.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(".claude-sandbox"))
        && !dir.join(".credentials.json").exists()
}

/// The pods' folder (`ovra_servers::servers_dir`), removed when the daemon
/// shuts down; one killed outright leaves it behind.
#[derive(Debug)]
struct ServersDir(Option<PathBuf>);

impl Drop for ServersDir {
    fn drop(&mut self) {
        if let Some(dir) = &self.0 {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Servers in sandbox pods, with the pods' sockets in a new private folder.
fn pod_servers(args: &Args) -> anyhow::Result<(Arc<dyn DevServers>, ServersDir)> {
    let dir = ovra_servers::servers_dir().context("making the folder for server pods")?;
    let servers = PodServers::new(services_sandbox(args), dir.clone());
    Ok((Arc::new(servers), ServersDir(Some(dir))))
}

#[cfg(not(feature = "fake-agent"))]
fn dev_servers(args: &Args) -> anyhow::Result<(Arc<dyn DevServers>, ServersDir)> {
    pod_servers(args)
}

#[cfg(feature = "fake-agent")]
fn dev_servers(args: &Args) -> anyhow::Result<(Arc<dyn DevServers>, ServersDir)> {
    if !args.fake_servers {
        return pod_servers(args);
    }
    tracing::warn!("using fake dev servers");
    Ok((Arc::new(PresetServers::default()), ServersDir(None)))
}

/// [`ovra_core::fakes::FakeDevServers`] that report by themselves, after
/// `start` returned, as the program named in `.ovra/servers.json` says.
#[cfg(feature = "fake-agent")]
#[derive(Debug, Default)]
struct PresetServers(
    Arc<ovra_core::fakes::FakeDevServers>,
    /// Pages are served for real: e2e opens them in Preview.
    ovra_servers::StaticPages,
);

#[cfg(feature = "fake-agent")]
impl ovra_core::services::DevServers for PresetServers {
    fn status(&self) -> ovra_core::services::SandboxStatus {
        self.0.status()
    }

    fn start(
        &self,
        pod: &ovra_core::services::PodSpec,
        server: ovra_core::services::DevServerSpec,
        sink: Arc<dyn ovra_core::services::ServerSink>,
    ) -> ovra_core::services::Result<()> {
        use ovra_core::protocol::servers::ServerStatus;
        let id = server.id.clone();
        let preset = server.line.program.to_string_lossy().into_owned();
        let port = server.port;
        self.0.start(pod, server, sink)?;
        let servers = self.0.clone();
        tokio::spawn(async move {
            ovra_core::fakes::wait::a_turn().await;
            servers.output(&id, &["\u{1b}[32mfake\u{1b}[0m starting"]);
            let status = match preset.as_str() {
                "ready" => {
                    let line = format!("ready in 1 ms on port {port}");
                    servers.output(&id, &[line.as_str()]);
                    ServerStatus::Ready
                }
                "fail" => ServerStatus::Failed {
                    reason: format!("port {port} is taken"),
                },
                _ => {
                    servers.output(&id, &["\u{1b}[31merror\u{1b}[0m: no such preset"]);
                    ServerStatus::Exited { code: Some(1) }
                }
            };
            servers.report(&id, status);
        });
        Ok(())
    }

    fn stop(&self, id: &ovra_core::protocol::servers::ServerId, grace: std::time::Duration) {
        self.0.stop(id, grace);
    }

    fn connect(
        &self,
        work_dir: PathBuf,
        port: u16,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<ovra_core::services::PodConn>>
    {
        self.0.connect(work_dir, port)
    }

    fn setup(
        &self,
        _pod: &ovra_core::services::PodSpec,
        steps: Vec<ovra_core::services::SetupStep>,
        sink: Arc<dyn ovra_core::services::SetupSink>,
    ) -> ovra_core::services::BoxFuture<
        '_,
        ovra_core::services::Result<ovra_core::services::SetupEnd>,
    > {
        use ovra_core::services::SetupEnd;
        // Each step says its program; a step whose program is `fail` exits with 1.
        let mut end = SetupEnd::Done;
        for (index, step) in steps.iter().enumerate() {
            let program = step.line.program.to_string_lossy().into_owned();
            sink.step(index);
            sink.output(index, vec![format!("fake {program}")]);
            if program == "fail" {
                end = SetupEnd::Failed {
                    step: index,
                    code: Some(1),
                    reason: None,
                };
                break;
            }
        }
        Box::pin(async move { Ok(end) })
    }

    fn pod_ended(&self, work_dir: PathBuf) -> ovra_core::services::BoxFuture<'_, ()> {
        self.0.pod_ended(work_dir)
    }

    fn pages(
        &self,
        root: PathBuf,
        open_web: bool,
    ) -> ovra_core::services::BoxFuture<'_, ovra_core::services::Result<String>> {
        Box::pin(self.1.serve(root, open_web))
    }
}

/// The e2e bridge of remote windows, with `--fake-ssh` only.
#[cfg(feature = "fake-agent")]
fn fake_ssh(args: &Args, access: Access) -> axum::Router {
    if args.fake_ssh {
        fake_ssh::routes(access, &args.data_dir)
    } else {
        axum::Router::new()
    }
}

#[cfg(not(feature = "fake-agent"))]
fn fake_ssh(_: &Args, _: Access) -> axum::Router {
    axum::Router::new()
}

fn new_token() -> String {
    let bytes: [u8; 16] = rand::rng().random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The UI page's `frame-src`: the app window's own (`app/tauri.conf.json`).
const UI_FRAMES: &str = "frame-src http://localhost:*";

async fn frames_only_loopback<B>(mut response: axum::http::Response<B>) -> axum::http::Response<B> {
    response.headers_mut().insert(
        axum::http::header::CONTENT_SECURITY_POLICY,
        axum::http::HeaderValue::from_static(UI_FRAMES),
    );
    response
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::Args;

    #[tokio::test]
    async fn the_ui_page_frames_what_the_app_window_frames() {
        let response = super::frames_only_loopback(axum::http::Response::new(())).await;
        let csp = response.headers()[axum::http::header::CONTENT_SECURITY_POLICY].clone();
        assert_eq!(csp, super::UI_FRAMES);
        let window = include_str!("../../../app/tauri.conf.json");
        assert!(window.contains(&format!("; {}; ", super::UI_FRAMES)));
    }

    #[test]
    fn a_remote_core_keeps_its_data_in_the_users_data_folder() {
        let args = Args::parse_from(["ovra-daemon", "--stdio"]).absolute();
        let args = args.unwrap_or_else(|e| panic!("{e}"));
        assert!(args.data_dir.is_absolute());
        assert!(
            args.data_dir.ends_with("ovra"),
            "{}",
            args.data_dir.display()
        );
        let given = if cfg!(windows) { r"C:\d" } else { "/d" };
        let args = Args::parse_from(["ovra-daemon", "--stdio", "--data-dir", given]).absolute();
        assert_eq!(
            args.map(|a| a.data_dir).ok(),
            Some(std::path::PathBuf::from(given))
        );
    }

    #[test]
    fn the_core_and_attach_are_wired_as_a_remote_machines_side() {
        for flag in ["--core", "--attach"] {
            let args = Args::parse_from(["ovra-daemon", flag]).absolute();
            let args = args.unwrap_or_else(|e| panic!("{e}"));
            assert!(args.remote(), "{flag}");
            assert!(args.data_dir.ends_with("ovra"), "{flag}");
        }
        assert!(!Args::parse_from(["ovra-daemon"]).remote());
        assert!(Args::try_parse_from(["ovra-daemon", "--core", "--stdio"]).is_err());
        assert!(Args::try_parse_from(["ovra-daemon", "--restart"]).is_err());
    }

    #[test]
    fn a_remote_core_never_runs_agents_unsandboxed() {
        use ovra_core::services::{CommandLine, SandboxStatus};
        let none = std::sync::Arc::new(ovra_sandbox::Unsandboxed);
        let line = CommandLine {
            program: "claude".into(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: "/w".into(),
        };
        let profile = ovra_core::services::SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ovra_core::services::ProfileKind::Agent,
            agent_state: None,
            project: None,
            work_env: None,
            grants: Vec::new(),
            work_dir: "/w".into(),
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network: ovra_core::services::ProfileNetwork::Open,
        };
        let remote = super::services_sandbox_from(none.clone(), true);
        assert!(matches!(remote.status(), SandboxStatus::Available { .. }));
        assert_eq!(remote.switch(), None);
        assert!(remote.wrap(&profile, line.clone()).is_err());
        // Headless mode on the person's own computer keeps today's rule.
        let local = super::services_sandbox_from(none, false);
        assert!(matches!(local.status(), SandboxStatus::Unavailable { .. }));
        assert!(local.wrap(&profile, line).is_ok());
    }

    #[tokio::test]
    async fn a_second_remote_core_finds_the_data_taken() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        super::private_dir(dir.path()).unwrap_or_else(|e| panic!("{e}"));
        let first = super::lock_data_dir(dir.path(), 1).await.ok().flatten();
        assert!(first.is_some());
        let second = super::lock_data_dir(dir.path(), 2).await.ok().flatten();
        assert!(second.is_none());
        drop(first);
        assert!(
            super::lock_data_dir(dir.path(), 1)
                .await
                .ok()
                .flatten()
                .is_some()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path()).map(|m| m.permissions().mode() & 0o777);
            assert_eq!(mode.ok(), Some(0o700));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_data_folder_through_a_symlink_is_its_real_path() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap_or_else(|e| panic!("{e}"));
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap_or_else(|e| panic!("{e}"));
        let real = std::fs::canonicalize(&real).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(super::real_path(&link), real);
        // A folder not made yet keeps its name under the real parent.
        assert_eq!(super::real_path(&link.join("data")), real.join("data"));
    }

    #[test]
    fn the_default_data_folder_is_made_absolute() {
        let args = Args::parse_from(["ovra-daemon"]).absolute();
        let args = args.unwrap_or_else(|e| panic!("{e}"));
        assert!(args.data_dir.is_absolute(), "{}", args.data_dir.display());
        assert!(args.data_dir.ends_with(".ovra-data"));
    }
}
