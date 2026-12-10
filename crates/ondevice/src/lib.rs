//! Dictation and a small text model on the computer itself
//! (`docs/specs/on-device.md`). On macOS 26 a Swift helper
//! (`swift/helper.swift`, built by `build.rs` and embedded here) uses
//! SpeechAnalyzer and Foundation Models; Ovra writes it to its data folder
//! and runs it once per job, reading one JSON object per line. Anywhere
//! else the helper is empty and the computer can do neither.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ovra_core::protocol::ondevice::OnDeviceEvent;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    BoxFuture, EventSink, NameAsk, NamedTask, OnDevice, OnDeviceCan, Result,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};

/// The helper `build.rs` built for this target; empty where there is none.
static HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/helper"));

/// How long the helper may take to say what the computer can do.
const CAN_WAIT: Duration = Duration::from_secs(10);
/// How long the model may take for one answer.
const ASK_WAIT: Duration = Duration::from_secs(60);
/// How long listening may take to start: the first time on a Mac, macOS
/// may download the speech model for the language.
const LISTEN_WAIT: Duration = Duration::from_secs(180);

/// The real [`OnDevice`].
pub struct SwiftOnDevice {
    helper: &'static [u8],
    dir: PathBuf,
    can: tokio::sync::OnceCell<OnDeviceCan>,
    /// The listening helper's stdin (closing it stops it), with its number.
    listening: Arc<Mutex<Option<(u64, ChildStdin)>>>,
    started: AtomicU64,
}

impl fmt::Debug for SwiftOnDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SwiftOnDevice")
            .field("helper_bytes", &self.helper.len())
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl SwiftOnDevice {
    /// Keeps the helper in `<data_dir>/ondevice`.
    pub fn new(data_dir: &Path) -> Self {
        Self::with_helper(data_dir, HELPER)
    }

    fn with_helper(data_dir: &Path, helper: &'static [u8]) -> Self {
        Self {
            helper,
            dir: data_dir.join("ondevice"),
            can: tokio::sync::OnceCell::new(),
            listening: Arc::default(),
            started: AtomicU64::new(0),
        }
    }

    /// The helper on disk, written again whenever it is missing or differs
    /// from the one built in; `None` in a build without one.
    fn helper_path(&self) -> Option<PathBuf> {
        if self.helper.is_empty() {
            return None;
        }
        let path = self.dir.join("ovra-ondevice");
        if std::fs::read(&path).ok().as_deref() == Some(self.helper) {
            return Some(path);
        }
        let written = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(&self.dir)?;
            let fresh = self
                .dir
                .join(format!("ovra-ondevice.{}", std::process::id()));
            std::fs::write(&fresh, self.helper)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&fresh, std::fs::Permissions::from_mode(0o755))?;
            }
            std::fs::rename(&fresh, &path)
        })();
        match written {
            Ok(()) => Some(path),
            Err(e) => {
                tracing::warn!("could not write the on-device helper: {e}");
                None
            }
        }
    }

    fn command(&self, job: &str) -> Result<Command> {
        let path = self.helper_path().ok_or_else(cannot)?;
        let mut command = Command::new(path);
        command
            .arg(job)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        Ok(command)
    }

    async fn find_can(&self) -> OnDeviceCan {
        let Ok(mut command) = self.command("can") else {
            return OnDeviceCan::default();
        };
        command.stdin(Stdio::null());
        let output = tokio::time::timeout(CAN_WAIT, command.output()).await;
        let Ok(Ok(output)) = output else {
            return OnDeviceCan::default();
        };
        let line = String::from_utf8_lossy(&output.stdout);
        let said = said(line.lines().last().unwrap_or_default());
        let yes = |key| said.get(key).and_then(serde_json::Value::as_bool) == Some(true);
        OnDeviceCan {
            dictation: yes("dictation"),
            model: yes("model"),
        }
    }

    async fn run_name(&self, ask: NameAsk) -> Result<NamedTask> {
        let mut child = self
            .command("name")?
            .spawn()
            .map_err(|e| problem(&e.to_string()))?;
        let job = serde_json::json!({
            "instructions": ask.instructions,
            "prompt": ask.prompt,
            "kinds": ask.kinds,
        });
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(job.to_string().as_bytes())
                .await
                .map_err(|e| problem(&e.to_string()))?;
        }
        let output = tokio::time::timeout(ASK_WAIT, child.wait_with_output())
            .await
            .map_err(|_| problem("the model took too long"))?
            .map_err(|e| problem(&e.to_string()))?;
        let line = String::from_utf8_lossy(&output.stdout);
        let said = said(line.lines().last().unwrap_or_default());
        let text = |key| said.get(key).and_then(serde_json::Value::as_str);
        match (text("name"), text("kind")) {
            (Some(name), Some(kind)) => Ok(NamedTask {
                name: name.to_owned(),
                kind: kind.to_owned(),
            }),
            _ => Err(problem(text("error").unwrap_or("the model did not answer"))),
        }
    }

    async fn start_listening(&self, sink: EventSink) -> Result<()> {
        self.stop();
        let mut child = self
            .command("listen")?
            .spawn()
            .map_err(|e| problem(&e.to_string()))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or_else(|| problem("no output"))?;
        let mut lines = BufReader::new(stdout).lines();
        let first = tokio::time::timeout(LISTEN_WAIT, lines.next_line())
            .await
            .map_err(|_| problem("the microphone took too long to start"))?
            .map_err(|e| problem(&e.to_string()))?;
        let said = said(first.as_deref().unwrap_or_default());
        if said.get("listening").is_none() {
            return Err(problem(
                said.get("error")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("could not listen"),
            ));
        }
        let number = self.started.fetch_add(1, Ordering::Relaxed);
        if let Some(stdin) = stdin {
            *lock(&self.listening) = Some((number, stdin));
        }
        let listening = self.listening.clone();
        tokio::spawn(async move {
            let mut problem = None;
            while let Ok(Some(line)) = lines.next_line().await {
                let said = self::said(&line);
                if let Some(text) = said.get("heard").and_then(serde_json::Value::as_str) {
                    sink.emit(OnDeviceEvent::Heard {
                        text: text.to_owned(),
                    });
                } else if let Some(e) = said.get("error").and_then(serde_json::Value::as_str) {
                    problem = Some(e.to_owned());
                }
            }
            let _ = child.wait().await;
            let mut now = lock(&listening);
            if now.as_ref().is_some_and(|(n, _)| *n == number) {
                *now = None;
            }
            drop(now);
            sink.emit(OnDeviceEvent::Stopped { problem });
        });
        Ok(())
    }
}

impl OnDevice for SwiftOnDevice {
    fn can(&self) -> BoxFuture<'_, OnDeviceCan> {
        Box::pin(async move { *self.can.get_or_init(|| self.find_can()).await })
    }

    fn name_task(&self, ask: NameAsk) -> BoxFuture<'_, Result<NamedTask>> {
        Box::pin(self.run_name(ask))
    }

    fn listen(&self, sink: EventSink) -> BoxFuture<'_, Result<()>> {
        Box::pin(self.start_listening(sink))
    }

    fn stop(&self) {
        // Closing its stdin stops the helper; it still says the last words.
        lock(&self.listening).take();
    }
}

fn said(line: &str) -> serde_json::Map<String, serde_json::Value> {
    match serde_json::from_str(line) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn cannot() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        "this computer has no dictation or model of its own",
    )
}

fn problem(why: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, why)
}

#[cfg(all(test, unix))]
mod tests;
