//! AXe helpers an earlier Ovra left running. Ovra starts `axe serve` and
//! `axe stream-video` per simulator and ends them itself, but an Ovra that
//! quit or crashed leaves them behind: adopted by launchd (parent 1), they
//! hold the simulator, so a later serve is refused ("Another AXe command
//! is using the simulator") and a shutdown can hang (seen 2026-12-07).
//! The first time the Simulator tab is used they are ended. Only commands
//! exactly as Ovra writes them are touched, never another program's AXe.

use std::path::Path;

use crate::{TIMEOUT, run, stream};

/// The ids of left-behind helpers in `ps -axo pid=,ppid=,command=` output.
pub(crate) fn left_behind(ps: &str) -> Vec<String> {
    ps.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (pid, parent) = (words.next()?, words.next()?);
            let program = words.next()?;
            let args: Vec<&str> = words.collect();
            let ours = parent == "1"
                && Path::new(program).file_name().is_some_and(|n| n == "axe")
                && match args.as_slice() {
                    ["serve", "--udid", _] => true,
                    ["stream-video", "--udid", _, "--format", "raw", "--fps", fps] => {
                        *fps == stream::FPS
                    }
                    _ => false,
                };
            (ours && pid.bytes().all(|b| b.is_ascii_digit())).then(|| pid.to_owned())
        })
        .collect()
}

/// Ends the helpers an earlier Ovra left running; best effort.
pub(crate) async fn reap() {
    let Ok(ps) = run(
        Path::new(crate::PS),
        ["-axo", "pid=,ppid=,command="].map(String::from).to_vec(),
        TIMEOUT,
    )
    .await
    else {
        return;
    };
    let pids = left_behind(&String::from_utf8_lossy(&ps));
    if pids.is_empty() {
        return;
    }
    // They hung once already: a plain kill was ignored on the owner's Mac.
    let mut args = vec!["-9".to_owned()];
    args.extend(pids);
    let _ = run(Path::new("/bin/kill"), args, TIMEOUT).await;
}
