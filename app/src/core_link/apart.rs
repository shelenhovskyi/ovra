//! The core in a process of its own (ADR 0040, `docs/specs/background-core.md`,
//! "The shell"): the window finds its core on `<data>/run/core.sock`,
//! starts `ovra --ovra-core <data>` when none answers, checks the peer is
//! that core before writing a line, and replaces an idle core of another
//! build. Security code.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use ovra_core::protocol::info::InfoEvent;
use ovra_transport::local::{self, CORE_FLAG, EXIT_BUSY, Expect, Private, SOCKET};
use ovra_transport::stdio::{Hello, LOCAL_LINE_MAX, QUIT};
use tokio::net::UnixStream;
use tokio::sync::mpsc;

use super::{CoreLink, NOW, Shared, connect};
use crate::core_calls::Call;

/// How long the window waits for a core it started to answer.
const START_WAIT: Duration = Duration::from_secs(10);
/// How long a core that is ending has to let go of the data folder.
const REPLACE_WAIT: Duration = Duration::from_secs(30);
/// How long a core that found the data folder taken waits for the one
/// that holds it to answer.
const BUSY_GRACE: Duration = Duration::from_secs(1);
/// How often the core may be started again in a minute before the window
/// gives up.
const RESTARTS_PER_MINUTE: usize = 2;
/// Why the window cannot reach a core.
const BUSY: &str = "Another Ovra is using this data folder. It stops by itself within \
                    15 minutes once nothing runs.";

/// Whether this Ovra can keep its core in a process of its own: not on
/// Windows (below), nor where the executable's path does not last (a
/// macOS app run from a translocated copy, a Linux AppImage).
/// macOS waits for its checks on a Mac (TCC, the keychain) before it
/// switches over.
pub(crate) fn possible() -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    cfg!(target_os = "linux") && lasts(&exe, std::env::var_os("APPIMAGE").is_some())
}

fn lasts(exe: &Path, appimage: bool) -> bool {
    let translocated = exe.to_string_lossy().contains("/AppTranslocation/");
    !translocated && !appimage
}

/// The link to the core of `data_dir`, started when none runs; an idle
/// core of another build is replaced first. The core's events go to
/// `events`.
pub(crate) async fn attach(
    data_dir: &Path,
    events: mpsc::Sender<String>,
) -> Result<CoreLink, String> {
    let own = crate::core_main::build_id();
    let mut replaced = false;
    loop {
        let (shared, hello) = connect_checked(data_dir, events.clone()).await?;
        let link = CoreLink::new(shared);
        if replaced || hello.build == own {
            return Ok(link);
        }
        // Another build (a rebuild, an update): replaced once it is idle,
        // so its helpers never run beside this build's. One that does not
        // answer in time counts as working.
        let asked = tokio::time::timeout(NOW, link.ask(Call::QuitWarning {})).await;
        let warning = asked.unwrap_or_else(|_| Err("no answer".to_owned()));
        if !idle(&warning) {
            eprintln!("ovra: the core is of another build and works; the window uses it as it is");
            return Ok(link);
        }
        link.quit().await;
        wait_for_lock(data_dir).await?;
        replaced = true;
    }
}

/// Whether a core that answered `warning` to `quit_warning` may be
/// replaced now.
fn idle(warning: &Result<Option<String>, String>) -> bool {
    matches!(warning, Ok(None))
}

/// Keeps `link` to the core of `data_dir`: when the core ends without the
/// window's Quit (it crashed, it was killed), a new one is started and
/// the page hears `info.resync`. Past [`RESTARTS_PER_MINUTE`] restarts, or
/// when none starts, `failed` is told why.
pub(crate) fn keep(
    link: CoreLink,
    data_dir: PathBuf,
    events: mpsc::Sender<String>,
    failed: impl FnOnce(String) + Send + 'static,
) {
    tokio::spawn(async move {
        let mut restarts = VecDeque::new();
        loop {
            link.ended().await;
            if link.quitting.load(Ordering::SeqCst) {
                return;
            }
            if !may_restart(&mut restarts, tokio::time::Instant::now()) {
                failed("Ovra's core kept stopping.".to_owned());
                return;
            }
            eprintln!("ovra: the core ended; starting it again");
            let restarting = link.restarting.lock().await;
            if link.quitting.load(Ordering::SeqCst) {
                return;
            }
            let connected = connect_checked(&data_dir, events.clone()).await;
            match connected {
                Ok((shared, _)) => link.replace(shared),
                Err(why) => {
                    drop(restarting);
                    failed(why);
                    return;
                }
            }
            drop(restarting);
            // A Quit that stopped waiting for this start still reaches the
            // new core.
            if link.quitting.load(Ordering::SeqCst) {
                let _ = link.shared().out.send(QUIT.to_owned());
                return;
            }
            let resync = InfoEvent::Resync { skipped: 0 }.into();
            let _ = events.try_send(ovra_transport::event_frame(resync));
        }
    });
}

/// Whether the core may be started again at `now`, given the times it
/// was (kept for the last minute).
fn may_restart(restarts: &mut VecDeque<tokio::time::Instant>, now: tokio::time::Instant) -> bool {
    while restarts
        .front()
        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60))
    {
        restarts.pop_front();
    }
    if restarts.len() >= RESTARTS_PER_MINUTE {
        return false;
    }
    restarts.push_back(now);
    true
}

/// A checked connection to the core of `data_dir`, its hello read.
async fn connect_checked(
    data_dir: &Path,
    events: mpsc::Sender<String>,
) -> Result<(Arc<Shared>, Hello), String> {
    let stream = connect_or_start(data_dir).await?;
    let (read, write) = stream.into_split();
    let read = tokio::io::BufReader::new(read);
    connect(read, write, events, LOCAL_LINE_MAX).await
}

/// A checked connection to the core's socket, starting the core when
/// none answers.
async fn connect_or_start(data_dir: &Path) -> Result<UnixStream, String> {
    let data = Private::open(data_dir).map_err(|e| e.to_string())?;
    // Kept open while connecting: on Linux the path goes through it.
    let run = data.child_run().map_err(|e| e.to_string())?;
    let socket = run.path(SOCKET).map_err(|e| e.to_string())?;
    let stream = match UnixStream::connect(&socket).await {
        Ok(stream) => stream,
        Err(e) if no_core(&e) => start(data_dir, &data, &socket).await?,
        Err(e) => return Err(format!("Ovra's core could not be reached: {e}")),
    };
    local::check(&stream, Expect::Core).map_err(|why| {
        format!("Something other than Ovra's core answers on its socket ({why}).")
    })?;
    Ok(stream)
}

fn no_core(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
    )
}

/// Starts this executable as the core of `data_dir`, in a process group
/// of its own so it outlives the window, and connects once it answers. A
/// core still ending (it was asked to quit) holds the data folder a
/// moment: the new one is started again once it let go.
async fn start(data_dir: &Path, data: &Private, socket: &Path) -> Result<UnixStream, String> {
    if let Some(stream) = start_once(data_dir, data, socket).await? {
        return Ok(stream);
    }
    wait_for_lock(data_dir).await?;
    start_once(data_dir, data, socket)
        .await?
        .ok_or_else(|| BUSY.to_owned())
}

/// One start of the core; `None` when it found the data folder taken and
/// no core answers.
async fn start_once(
    data_dir: &Path,
    data: &Private,
    socket: &Path,
) -> Result<Option<UnixStream>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let log = local::open_log(data).map_err(|e| e.to_string())?;
    let mut command = tokio::process::Command::new(exe);
    command
        .arg(CORE_FLAG)
        .arg(data_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log)
        .process_group(0);
    if let Some(home) = std::env::var_os("HOME") {
        command.current_dir(home);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("Ovra's core could not start: {e}"))?;
    let mut until = tokio::time::Instant::now() + START_WAIT;
    let mut ended = None;
    let found = loop {
        match UnixStream::connect(socket).await {
            Ok(stream) => break Ok(Some(stream)),
            Err(e) if no_core(&e) => {}
            Err(e) => break Err(format!("Ovra's core could not be reached: {e}")),
        }
        if ended.is_none() {
            ended = child.try_wait().ok().flatten();
            // A core that holds the lock binds right after taking it:
            // a moment for that one, then the holder is ending.
            if ended.is_some_and(|status| status.code() == Some(EXIT_BUSY)) {
                until = until.min(tokio::time::Instant::now() + BUSY_GRACE);
            }
        }
        match ended {
            Some(status) if status.code() != Some(EXIT_BUSY) => {
                break Err(format!(
                    "Ovra's core stopped ({status}); see {}",
                    data_dir.join("core.log").display()
                ));
            }
            _ => {}
        }
        if tokio::time::Instant::now() >= until {
            break match ended {
                Some(_) => Ok(None),
                None => Err("Ovra's core did not answer within 10 s.".to_owned()),
            };
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    // Reaped when it ends, so it never lingers as a zombie.
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    found
}

/// Waits until no core holds `data_dir`'s lock.
async fn wait_for_lock(data_dir: &Path) -> Result<(), String> {
    let until = tokio::time::Instant::now() + REPLACE_WAIT;
    while tokio::time::Instant::now() < until {
        if crate::core_main::lock_free(data_dir) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(BUSY.to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::path::Path;
    use std::time::Duration;

    use super::{idle, lasts, may_restart};

    #[test]
    fn only_an_idle_core_of_another_build_is_replaced() {
        assert!(idle(&Ok(None)));
        assert!(!idle(&Ok(Some("2 agents are working.".into()))));
        // No answer in time counts as working.
        assert!(!idle(&Err("no answer".into())));
    }

    #[test]
    fn the_core_is_started_again_at_most_twice_a_minute() {
        let start = tokio::time::Instant::now();
        let mut restarts = VecDeque::new();
        assert!(may_restart(&mut restarts, start));
        assert!(may_restart(&mut restarts, start + Duration::from_secs(10)));
        assert!(!may_restart(&mut restarts, start + Duration::from_secs(20)));
        // A minute after the first, one more may go.
        assert!(may_restart(&mut restarts, start + Duration::from_secs(60)));
        assert!(!may_restart(&mut restarts, start + Duration::from_secs(61)));
    }

    #[test]
    fn only_an_executable_whose_path_lasts_keeps_its_core_apart() {
        assert!(lasts(
            Path::new("/Applications/Ovra.app/Contents/MacOS/ovra"),
            false
        ));
        let moved = "/private/var/folders/x/T/AppTranslocation/1/d/Ovra.app/Contents/MacOS/ovra";
        assert!(!lasts(Path::new(moved), false));
        assert!(!lasts(Path::new("/tmp/.mount_Ovra/usr/bin/ovra"), true));
    }
}
