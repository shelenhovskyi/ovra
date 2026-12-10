//! `--core` and `--attach` (`docs/specs/ssh-remotes.md`, section 6): a
//! remote machine's core that outlives the SSH connection. `--core` serves
//! one client at a time on a Unix socket in the private data folder;
//! `--attach`, which `ssh` runs, starts it when none runs and relays bytes.

use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use ovra_transport::local::{EXIT_BUSY, Private, SOCKET, open_log};
use ovra_transport::stdio;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;

/// How long `--attach` waits for a core to answer.
const START_WAIT: Duration = Duration::from_secs(10);
/// How long `--attach` still tries after its core found the data folder taken.
const BUSY_GRACE: Duration = Duration::from_secs(1);
/// How long `--attach --restart` waits for the old core to let go.
const RESTART_WAIT: Duration = Duration::from_secs(30);
/// Variables of the SSH session the detached core must not keep.
const DROPPED_ENV: &[&str] = &["DISPLAY", "XAUTHORITY", "OVRA_UNUSED"];

/// Relays this process's stdin and stdout to the core of `data`, starting
/// it when none answers. With `restart`, the running core is asked to quit
/// first.
pub(crate) async fn attach(data_dir: &Path, restart: bool) -> anyhow::Result<()> {
    let data = Private::open(data_dir)?;
    let run = data.child_run()?;
    let socket = run.path(SOCKET)?;
    if restart {
        if let Ok(old) = UnixStream::connect(&socket).await {
            // Its lock below says whether it ended; this only asks.
            let _ = tokio::time::timeout(RESTART_WAIT, ask_to_quit(old)).await;
        }
        let freed = crate::lock_data_dir(data_dir, (RESTART_WAIT.as_millis() / 250) as u32).await?;
        anyhow::ensure!(freed.is_some(), "the running Ovra did not stop within 30 s");
    }
    let mut stream = match UnixStream::connect(&socket).await {
        Ok(stream) => stream,
        Err(e) if no_core(&e) => match start(data_dir, &data, &socket).await? {
            Some(stream) => stream,
            None => {
                // A `--stdio` holds the data folder.
                println!("{}", stdio::BUSY);
                return Ok(());
            }
        },
        Err(e) => return Err(e).context("connecting to the core"),
    };
    let mut local = tokio::io::join(tokio::io::stdin(), tokio::io::stdout());
    let _ = tokio::io::copy_bidirectional(&mut local, &mut stream).await;
    Ok(())
}

/// Asks the core on `stream` to quit, as a client: after its hello (which
/// it writes first, so a client that closed already never gets read), and
/// then until it closes.
async fn ask_to_quit(stream: UnixStream) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt};
    let (read, mut write) = stream.into_split();
    let mut read = tokio::io::BufReader::new(read.take(stdio::LINE_MAX as u64 + 1));
    let mut hello = Vec::new();
    read.read_until(b'\n', &mut hello).await?;
    write
        .write_all(format!("{}\n", stdio::QUIT).as_bytes())
        .await?;
    // What it still says goes nowhere; its end is what counts.
    tokio::io::copy(&mut read.into_inner().into_inner(), &mut tokio::io::sink()).await?;
    Ok(())
}

fn no_core(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
    )
}

/// Starts a `--core` on `data_dir`, detached from this SSH session, and
/// connects once it answers; `None` when another process holds the data
/// folder and no core answers.
async fn start(
    data_dir: &Path,
    data: &Private,
    socket: &Path,
) -> anyhow::Result<Option<UnixStream>> {
    let exe = std::env::current_exe().context("finding ovra-daemon")?;
    let log = open_log(data)?;
    let mut command = tokio::process::Command::new(exe);
    command
        .arg("--core")
        .arg("--data-dir")
        .arg(data_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log)
        // Its own process group: without a terminal nothing hangs it up
        // when the SSH session ends.
        .process_group(0);
    if let Some(home) = std::env::var_os("HOME") {
        command.current_dir(home);
    }
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy().into_owned();
        if name.starts_with("SSH_") || DROPPED_ENV.contains(&name.as_str()) {
            command.env_remove(name);
        }
    }
    let mut child = command.spawn().context("starting the core")?;
    let mut until = tokio::time::Instant::now() + START_WAIT;
    let mut busy = false;
    while tokio::time::Instant::now() < until {
        match UnixStream::connect(socket).await {
            Ok(stream) => return Ok(Some(stream)),
            Err(e) if no_core(&e) => {}
            Err(e) => return Err(e).context("connecting to the core"),
        }
        if let Ok(Some(status)) = child.try_wait() {
            // Another core may still be starting: keep trying until the wait ends.
            if status.code() != Some(EXIT_BUSY) {
                anyhow::bail!(
                    "the core stopped: {status}; see {}",
                    data_dir.join("core.log").display()
                );
            }
            if !busy {
                // A core that holds the lock binds its socket right after
                // taking it; give it a moment, then the holder is a `--stdio`.
                busy = true;
                until = until.min(tokio::time::Instant::now() + BUSY_GRACE);
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    anyhow::ensure!(busy, "the core did not answer within 10 s");
    Ok(None)
}
