//! Public links to a port on this computer through the person's own
//! `cloudflared` (a quick tunnel, no account) or, when that is missing,
//! `ngrok` (`docs/specs/tunnels.md`). Ovra installs neither. The core
//! decides who may open a link; this crate only runs the program.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ovra_services::protocol::tunnels::TunnelId;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{BoxFuture, Result, Tunnels};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};

/// How long a program has to print its link.
const LIMIT: Duration = Duration::from_secs(30);
/// The longest output line read; a longer one is cut.
const MAX_LINE: usize = 16 * 1024;

/// Where installers put these programs that a login `PATH` may lack.
const USUAL_DIRS: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];

/// Which program gives the link, and how its output names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Cloudflared,
    Ngrok,
}

impl Kind {
    fn program(self) -> &'static str {
        match self {
            Self::Cloudflared => "cloudflared",
            Self::Ngrok => "ngrok",
        }
    }

    fn args(self, port: u16) -> Vec<OsString> {
        let target = format!("http://localhost:{port}");
        let args: Vec<String> = match self {
            Self::Cloudflared => vec![
                "tunnel".into(),
                "--no-autoupdate".into(),
                "--url".into(),
                target,
            ],
            Self::Ngrok => vec![
                "http".into(),
                target,
                "--log".into(),
                "stdout".into(),
                "--log-format".into(),
                "json".into(),
            ],
        };
        args.into_iter().map(OsString::from).collect()
    }

    /// The public link a line of output names, if any.
    fn link(self, line: &str) -> Option<String> {
        match self {
            Self::Cloudflared => line
                .split(|c: char| c.is_whitespace() || c == '|')
                .find(|word| {
                    word.strip_prefix("https://")
                        .is_some_and(|host| host.ends_with(".trycloudflare.com") && plain(host))
                })
                .map(str::to_owned),
            Self::Ngrok => {
                let value: serde_json::Value = serde_json::from_str(line).ok()?;
                if value.get("msg")?.as_str()? != "started tunnel" {
                    return None;
                }
                let url = value.get("url")?.as_str()?;
                let host = url.strip_prefix("https://")?;
                plain(host).then(|| url.to_owned())
            }
        }
    }
}

/// A host name and nothing else: letters, digits, dots and dashes.
fn plain(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// `name` on the absolute directories of the login `PATH`, then the usual
/// ones. On Windows only `<name>.exe`.
fn find(name: &str) -> Option<PathBuf> {
    let path = ovra_services::child_path::absolute(std::env::var_os("PATH"));
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        dirs.extend(USUAL_DIRS.map(PathBuf::from));
        name.to_owned()
    };
    dirs.into_iter()
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
}

/// The program to run: `cloudflared` first, then `ngrok`.
fn which() -> Option<(Kind, PathBuf)> {
    [Kind::Cloudflared, Kind::Ngrok]
        .into_iter()
        .find_map(|kind| find(kind.program()).map(|path| (kind, path)))
}

fn unavailable(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, message)
}

/// A running link: how to stop its watcher, and its program's process
/// group (its pid; the program leads its own group).
#[derive(Debug)]
struct Running {
    stop: oneshot::Sender<()>,
    group: Option<u32>,
}

type Open = Arc<Mutex<HashMap<TunnelId, Running>>>;

/// Runs one program per open link, each leading its own process group, so
/// a program that starts another (a wrapper) goes with it. A link closes on
/// [`Tunnels::close`], [`PersonTunnels::close_all`] (the app and the daemon
/// call it when they quit) and when this is dropped. A crash of Ovra leaves
/// them running.
#[derive(Debug, Default)]
pub struct PersonTunnels {
    open: Open,
}

impl PersonTunnels {
    /// Kills every link's program and its group at once, without waiting
    /// for the runtime: for the moment Ovra quits.
    pub fn close_all(&self) {
        let all: Vec<Running> = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .map(|(_, running)| running)
            .collect();
        for running in all {
            kill_group(running.group);
            let _ = running.stop.send(());
        }
    }
}

impl Drop for PersonTunnels {
    fn drop(&mut self) {
        self.close_all();
    }
}

/// Kills the process group `group` leads; on Windows the watcher's kill of
/// the program itself is all there is.
fn kill_group(group: Option<u32>) {
    #[cfg(unix)]
    if let Some(pid) = group
        .and_then(|id| i32::try_from(id).ok())
        .and_then(rustix::process::Pid::from_raw)
    {
        // Gone already when this fails.
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    #[cfg(not(unix))]
    let _ = group;
}

impl Tunnels for PersonTunnels {
    fn open<'a>(
        &'a self,
        id: &'a TunnelId,
        port: u16,
        ended: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let (kind, path) = which().ok_or_else(|| {
                unavailable(
                    "neither cloudflared nor ngrok is installed on this computer: \
                     ask the person to install cloudflared",
                )
            })?;
            run(&self.open, id, kind, path, kind.args(port), LIMIT, ended).await
        })
    }

    fn close(&self, id: &TunnelId) {
        let stop = self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        if let Some(running) = stop {
            kill_group(running.group);
            let _ = running.stop.send(());
        }
    }
}

/// Starts `path` and waits up to `limit` for the line naming its link;
/// then keeps it running until [`Tunnels::close`] or until it stops on its
/// own, which runs `ended`.
async fn run(
    open: &Open,
    id: &TunnelId,
    kind: Kind,
    path: PathBuf,
    args: Vec<OsString>,
    limit: Duration,
    ended: Box<dyn FnOnce() + Send>,
) -> Result<String> {
    let mut command = Command::new(&path);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .args(args)
        .env(
            "PATH",
            ovra_services::child_path::absolute(std::env::var_os("PATH")),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| unavailable(format!("could not start {}: {e}", kind.program())))?;
    let (lines, mut read) = mpsc::unbounded_channel();
    if let Some(out) = child.stdout.take() {
        tokio::spawn(forward(out, lines.clone()));
    }
    if let Some(err) = child.stderr.take() {
        tokio::spawn(forward(err, lines));
    }
    let mut last = String::new();
    let found = tokio::time::timeout(limit, async {
        while let Some(line) = read.recv().await {
            if let Some(link) = kind.link(&line) {
                return Some(link);
            }
            if !line.trim().is_empty() {
                last = line;
            }
        }
        None
    })
    .await;
    if !matches!(found, Ok(Some(_))) {
        // A wrapper's own children go too; `kill_on_drop` ends the program.
        kill_group(child.id());
    }
    let link = match found {
        Ok(Some(link)) => link,
        Ok(None) => {
            let said = if last.is_empty() {
                String::new()
            } else {
                format!(": {}", last.trim())
            };
            return Err(unavailable(format!(
                "{} stopped without a link{said}",
                kind.program()
            )));
        }
        Err(_) => {
            return Err(unavailable(format!(
                "{} gave no link in {} s",
                kind.program(),
                limit.as_secs()
            )));
        }
    };
    let (stop, stopped) = oneshot::channel();
    let group = child.id();
    if let Some(old) = open
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id.clone(), Running { stop, group })
    {
        kill_group(old.group);
        let _ = old.stop.send(());
    }
    tokio::spawn(watch(
        Arc::clone(open),
        id.clone(),
        child,
        group,
        read,
        stopped,
        ended,
    ));
    Ok(link)
}

/// Sends each line of `from` on; a pipe kept read so the program never
/// blocks on a full one.
async fn forward(from: impl AsyncRead + Unpin, to: mpsc::UnboundedSender<String>) {
    let mut from = BufReader::new(from);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match (&mut from)
            .take(MAX_LINE as u64)
            .read_until(b'\n', &mut buf)
            .await
        {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                let _ = to.send(String::from_utf8_lossy(&buf).into_owned());
            }
        }
    }
}

async fn watch(
    open: Open,
    id: TunnelId,
    mut child: Child,
    group: Option<u32>,
    mut read: mpsc::UnboundedReceiver<String>,
    stopped: oneshot::Receiver<()>,
    ended: Box<dyn FnOnce() + Send>,
) {
    // Later output is read and dropped.
    let drain = async { while read.recv().await.is_some() {} };
    tokio::select! {
        _ = child.wait() => {
            // Taken first, so a concurrent close no longer kills the group.
            let ours = open.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
            if ours.is_some() {
                // What a wrapper started goes with it. The group's id is not
                // reused while any of it lives.
                kill_group(group);
                ended();
            }
        }
        _ = stopped => {
            kill_group(child.id());
            let _ = child.kill().await;
        }
        () = async { drain.await; std::future::pending::<()>().await } => {}
    }
}

#[cfg(test)]
mod tests;
