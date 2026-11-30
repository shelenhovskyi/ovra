//! The pseudo-terminal a terminal session's `claude` runs in.

use std::io::{Read, Write};

use ovra_core::protocol::terminals::TermSize;
use ovra_core::services::CommandLine;
use portable_pty::{Child, ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc;

/// How much one read of the screen takes.
const CHUNK: usize = 16 * 1024;

pub(crate) struct Terminal {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    output: mpsc::Receiver<String>,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal").finish_non_exhaustive()
    }
}

fn size(size: TermSize) -> PtySize {
    PtySize {
        rows: size.rows.max(1),
        cols: size.cols.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

impl Terminal {
    /// Starts `line` in a new pseudo-terminal of `start` size.
    pub(crate) fn spawn(line: &CommandLine, start: TermSize) -> Result<Self, String> {
        let pair = native_pty_system()
            .openpty(size(start))
            .map_err(|e| e.to_string())?;
        let mut command = CommandBuilder::new(&line.program);
        command.args(&line.args);
        command.cwd(&line.cwd);
        // The login shell's `PATH`, then the line's: a sandbox's own wins.
        for (name, value) in ovra_core::child_path::env(&line.env) {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            }
        }
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| e.to_string())?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let killer = child.clone_killer();
        let (tx, output) = mpsc::channel(64);
        std::thread::spawn(move || read(reader, &tx));
        Ok(Self {
            master: pair.master,
            writer,
            child,
            killer,
            output,
        })
    }

    pub(crate) fn pid(&self) -> Option<u32> {
        self.child.process_id()
    }

    /// The next piece of the screen; `None` once the process closed it.
    pub(crate) async fn output(&mut self) -> Option<String> {
        self.output.recv().await
    }

    /// Types `keys`. A process that stopped reading loses them.
    pub(crate) fn write(&mut self, keys: &str) {
        let _ = self.writer.write_all(keys.as_bytes());
        let _ = self.writer.flush();
    }

    pub(crate) fn resize(&self, to: TermSize) {
        let _ = self.master.resize(size(to));
    }

    pub(crate) fn kill(&mut self) {
        let _ = self.killer.kill();
    }

    /// Waits for the process; `true` if it exited successfully.
    pub(crate) async fn wait(self) -> std::io::Result<bool> {
        let Self { mut child, .. } = self;
        tokio::task::spawn_blocking(move || child.wait().map(|status| status.success()))
            .await
            .map_err(std::io::Error::other)?
    }
}

/// Passes the screen on as text; a character split between two reads
/// waits for its rest.
fn read(mut reader: Box<dyn Read + Send>, tx: &mpsc::Sender<String>) {
    let mut buf = vec![0; CHUNK];
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        pending.extend_from_slice(&buf[..n]);
        let valid = match std::str::from_utf8(&pending) {
            Ok(_) => pending.len(),
            // A cut character at the end waits; anything else broken is
            // shown as a replacement character.
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => pending.len(),
        };
        let rest = pending.split_off(valid);
        let text = String::from_utf8_lossy(&pending).into_owned();
        pending = rest;
        if !text.is_empty() && tx.blocking_send(text).is_err() {
            return;
        }
    }
}
