//! A core in a background process of its own, reached on a Unix socket in
//! a private data folder: a remote machine's `--core` (ADR 0016,
//! `docs/specs/ssh-remotes.md` section 6) and the core of Ovra's own window
//! (ADR 0040, `docs/specs/background-core.md`). One client at a time; a
//! new one replaces the old. Security code.

use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use ovra_core::Core;
use rustix::fs::{FileType, Mode, OFlags};
use rustix::io::Errno;
use tokio::net::UnixListener;
use tokio::sync::{mpsc, oneshot};

use crate::stdio::{self, Attach, Ended, Hello};

pub mod control;
mod peer;

pub use peer::{CORE_FLAG, Expect, check};

/// How long a core stays with no client while nothing runs.
pub const IDLE_EXIT: Duration = Duration::from_secs(15 * 60);
/// How often a core without a client looks whether it may end.
const IDLE_CHECK: Duration = Duration::from_secs(30);
/// The exit code of a core that found the data folder in use.
pub const EXIT_BUSY: i32 = 3;
/// `core.log` is cut back to this much...
const LOG_KEEP: u64 = 1024 * 1024;
/// ...when it grows past this.
const LOG_MAX: u64 = 2 * 1024 * 1024;
/// The core's socket in `run/`.
pub const SOCKET: &str = "core.sock";
/// The longest socket path where it cannot go through `/proc` (macOS's
/// `sun_path` holds 104 bytes with its closing NUL).
#[cfg(not(target_os = "linux"))]
const SOCKET_PATH_MAX: usize = 103;

/// A folder of this user alone, open: made 0700 on the descriptor.
#[derive(Debug)]
pub struct Private {
    fd: OwnedFd,
    /// Where it is, for binding where there is no `/proc` (macOS).
    at: PathBuf,
}

impl Private {
    /// Opens `path` (an absolute folder) without following a symlink at
    /// its last part, and checks it.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::at(rustix::fs::CWD, path, false, path.to_path_buf())
    }

    /// `name` in this folder, made when missing.
    fn child(&self, name: &str) -> anyhow::Result<Self> {
        Self::at(&self.fd, Path::new(name), true, self.at.join(name))
    }

    /// `run/`, where the core's socket is.
    pub fn child_run(&self) -> anyhow::Result<Self> {
        self.child("run")
    }

    fn at(dir: impl AsFd, name: &Path, create: bool, at: PathBuf) -> anyhow::Result<Self> {
        if create {
            match rustix::fs::mkdirat(&dir, name, Mode::RWXU) {
                Ok(()) | Err(Errno::EXIST) => {}
                Err(e) => return Err(e).with_context(|| format!("making {}", name.display())),
            }
        }
        let fd = rustix::fs::openat(
            &dir,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .with_context(|| format!("{} is not a folder Ovra may use", name.display()))?;
        let stat = rustix::fs::fstat(&fd)?;
        anyhow::ensure!(
            stat.st_uid == rustix::process::geteuid().as_raw(),
            "{} belongs to another user",
            name.display()
        );
        rustix::fs::fchmod(&fd, Mode::RWXU).context("making the folder private")?;
        Ok(Self { fd, at })
    }

    /// A path to `name` in this folder through its descriptor: no race on
    /// the folders above it, and no limit on how long they are.
    #[cfg(target_os = "linux")]
    pub fn path(&self, name: &str) -> anyhow::Result<PathBuf> {
        use std::os::fd::AsRawFd;
        Ok(PathBuf::from(format!(
            "/proc/self/fd/{}/{name}",
            self.fd.as_raw_fd()
        )))
    }

    /// A path to `name` in this folder. Without `/proc` it is the full
    /// path, checked folder by folder when opened; one too long for a
    /// socket address is refused.
    #[cfg(not(target_os = "linux"))]
    pub fn path(&self, name: &str) -> anyhow::Result<PathBuf> {
        let path = self.at.join(name);
        anyhow::ensure!(
            path.as_os_str().len() <= SOCKET_PATH_MAX,
            "{} is too long for a socket",
            path.display()
        );
        Ok(path)
    }
}

/// Opens `core.log` for the core's stderr: no symlink, this user only,
/// cut to its last [`LOG_KEEP`] bytes.
pub fn open_log(data: &Private) -> anyhow::Result<std::fs::File> {
    let fd = rustix::fs::openat(
        &data.fd,
        "core.log",
        OFlags::RDWR | OFlags::CREATE | OFlags::APPEND | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )
    .context("opening core.log")?;
    let stat = rustix::fs::fstat(&fd)?;
    anyhow::ensure!(
        FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
            && stat.st_uid == rustix::process::geteuid().as_raw(),
        "core.log is not a file of this user"
    );
    rustix::fs::fchmod(&fd, Mode::RUSR | Mode::WUSR)?;
    let file = std::fs::File::from(fd);
    cut_log(&file)?;
    Ok(file)
}

/// Keeps only the last [`LOG_KEEP`] bytes of `file`.
fn cut_log(file: &std::fs::File) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() <= LOG_KEEP {
        return Ok(());
    }
    let mut file = file;
    file.seek(SeekFrom::Start(meta.len() - LOG_KEEP))?;
    let mut tail = Vec::new();
    file.take(LOG_KEEP).read_to_end(&mut tail)?;
    file.set_len(0)?;
    // Ignored with O_APPEND, which writes at the end anyway.
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&tail)
}

/// Cuts the core's own stderr when it is `core.log` and too long.
fn cut_own_log() {
    let stderr = std::io::stderr();
    let Ok(fd) = stderr.as_fd().try_clone_to_owned() else {
        return;
    };
    let file = std::fs::File::from(fd);
    if file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() > LOG_MAX)
    {
        let _ = cut_log(&file);
    }
}

/// The core's socket, bound while the data folder's lock is held: a
/// leftover one is removed, anything else in its place is refused.
pub fn bind(run: &Private) -> anyhow::Result<UnixListener> {
    Ok(UnixListener::from_std(bind_at(run, SOCKET)?)?)
}

/// Socket `name` in `run`, this user's alone, as [`bind`] makes the core's.
/// A std listener, so binding needs no Tokio runtime: the app binds before
/// its runtime is entered.
fn bind_at(run: &Private, name: &str) -> anyhow::Result<std::os::unix::net::UnixListener> {
    match rustix::fs::statat(&run.fd, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => {
            anyhow::ensure!(
                FileType::from_raw_mode(stat.st_mode) == FileType::Socket,
                "run/{name} is not a socket"
            );
            rustix::fs::unlinkat(&run.fd, name, rustix::fs::AtFlags::empty())?;
        }
        Err(Errno::NOENT) => {}
        Err(e) => return Err(e).context("checking the socket"),
    }
    let old = rustix::process::umask(Mode::RWXG | Mode::RWXO);
    let bound = std::os::unix::net::UnixListener::bind(run.path(name)?);
    rustix::process::umask(old);
    let listener = bound.with_context(|| format!("binding run/{name}"))?;
    rustix::fs::chmodat(
        &run.fd,
        name,
        Mode::RUSR | Mode::WUSR,
        rustix::fs::AtFlags::empty(),
    )?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// What one client's task tells the core.
#[derive(Debug)]
enum Said {
    /// Client `n` sent its first line: it takes over.
    First(u64),
    Ended(u64, Ended),
}

/// The longest line a client of `expect` may send: Ovra's own window may
/// send a backup to restore in one line; others keep the frame limit.
fn line_max(expect: Expect) -> Option<usize> {
    (expect == Expect::Shell).then_some(stdio::LOCAL_LINE_MAX)
}

/// Whether a core with no client since `since` may end at `now`.
pub fn may_end(since: Option<tokio::time::Instant>, now: tokio::time::Instant, runs: bool) -> bool {
    since.is_some_and(|since| !runs && now.duration_since(since) >= IDLE_EXIT)
}

/// Serves clients of `core` on `listener` until a client sends
/// `{"quit":{}}` or the core has been alone with nothing running for
/// [`IDLE_EXIT`].
pub async fn serve_core(
    core: Core,
    listener: UnixListener,
    hello: Hello,
    expect: Expect,
    app: Option<std::sync::Arc<dyn stdio::AppLines>>,
) {
    let (said_tx, mut said) = mpsc::channel::<Said>(16);
    let mut made = 0u64;
    // The client that took over, and what tells it it was replaced.
    let mut current: Option<(u64, oneshot::Sender<()>)> = None;
    // Clients that have not sent a line yet, with their replace senders.
    let mut waiting: Vec<(u64, oneshot::Sender<()>)> = Vec::new();
    let mut alone_since = Some(tokio::time::Instant::now());
    core.set_attended(false);
    let mut check = tokio::time::interval(IDLE_CHECK);
    let line_max = line_max(expect);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((stream, _)) = accepted else {
                    // Out of descriptors, say: let some close.
                    tracing::warn!("could not accept a client");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                if let Err(why) = peer::check(&stream, expect) {
                    tracing::warn!(why, "closed a connection");
                    continue;
                }
                made += 1;
                let n = made;
                let (replace_tx, replace_rx) = oneshot::channel();
                let (first_tx, first_rx) = oneshot::channel();
                waiting.push((n, replace_tx));
                let attach = Attach { first_line: Some(first_tx), replaced: Some(replace_rx), resync: n > 1, app: app.clone(), line_max };
                let (core, hello, said) = (core.clone(), hello.clone(), said_tx.clone());
                tokio::spawn(async move {
                    let (read, write) = stream.into_split();
                    let told = said.clone();
                    tokio::spawn(async move {
                        if first_rx.await.is_ok() {
                            let _ = told.send(Said::First(n)).await;
                        }
                    });
                    let ended = stdio::serve_client(core, tokio::io::BufReader::new(read), write, &hello, attach).await;
                    let _ = said.send(Said::Ended(n, ended)).await;
                });
            }
            Some(said) = said.recv() => match said {
                Said::First(n) => {
                    if let Some(at) = waiting.iter().position(|(w, _)| *w == n) {
                        // Dropping the old sender ends the old client with `replaced`.
                        current = Some(waiting.swap_remove(at));
                        alone_since = None;
                        core.set_attended(true);
                    }
                }
                Said::Ended(n, ended) => {
                    waiting.retain(|(w, _)| *w != n);
                    if ended == Ended::Quit {
                        tracing::info!("asked to quit");
                        return;
                    }
                    if current.as_ref().is_some_and(|(c, _)| *c == n) {
                        tracing::info!(?ended, "the client left; the core stays");
                        current = None;
                        alone_since = Some(tokio::time::Instant::now());
                        core.set_attended(false);
                    }
                }
            },
            _ = check.tick() => {
                cut_own_log();
                if may_end(alone_since, tokio::time::Instant::now(), core.runs_anything()) {
                    tracing::info!("alone with nothing running; stopping");
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
