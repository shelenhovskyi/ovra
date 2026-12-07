//! A language-server service whose servers are driven by the test.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::{lock, not_found};
use crate::protocol::lsp::KnownServer;
use crate::protocol::projects::ProjectId;
use crate::services::{
    BackgroundJob, BoxFuture, ExtServer, LanguageServers, Result, RunningServer, ServerHost,
    ServerSpec, StartedServer, ToolOutput, ToolRun,
};

/// Starts a [`FakeServer`] for every language in `known` that has a path,
/// then for the first extension server the core offers (as installed),
/// and `not_found` for any other. The test reads what the core sent each
/// server and makes it say things. Formatters and linters are the
/// programs given an output with [`FakeLanguageServers::tool`]; any other
/// is not installed. Without a sandbox (`sandbox: None`) it refuses what
/// the real service refuses: an extension's server or a tool the core did
/// not allow to run unsandboxed.
#[derive(Debug)]
pub struct FakeLanguageServers {
    pub known: Vec<KnownServer>,
    pub sandbox: Option<String>,
    /// The sandbox background runs go in; `None`: they run only where the
    /// core allowed them unsandboxed.
    pub background_sandbox: Option<String>,
    jobs: Mutex<Vec<BackgroundJob>>,
    /// Why every background run fails, when set.
    job_fails: Mutex<Option<String>>,
    /// Background runs wait for a permit when set.
    job_gate: Mutex<Option<Arc<tokio::sync::Semaphore>>>,
    started: Mutex<Vec<FakeServer>>,
    forgotten: Mutex<Vec<ProjectId>>,
    forgotten_exts: Mutex<Vec<String>>,
    /// Starts wait for a permit when set.
    gate: Mutex<Option<Arc<tokio::sync::Semaphore>>>,
    tools: Mutex<BTreeMap<String, Result<ToolOutput>>>,
    runs: Mutex<Vec<ToolRun>>,
    offered: Mutex<Vec<ExtServer>>,
}

impl Default for FakeLanguageServers {
    /// `fake-ls` for `rust`, installed, in the sandbox `fake`.
    fn default() -> Self {
        Self::new(vec![KnownServer {
            language: "rust".into(),
            name: "fake-ls".into(),
            path: Some(crate::test_path!("/bin/fake-ls").into()),
            install: "install fake-ls".into(),
            builtin: false,
            files: vec!["*.rs".into()],
        }])
    }
}

impl FakeLanguageServers {
    pub fn new(known: Vec<KnownServer>) -> Self {
        Self {
            known,
            sandbox: Some("fake".into()),
            background_sandbox: Some("fake".into()),
            jobs: Mutex::default(),
            job_fails: Mutex::default(),
            job_gate: Mutex::default(),
            started: Mutex::default(),
            forgotten: Mutex::default(),
            forgotten_exts: Mutex::default(),
            gate: Mutex::default(),
            tools: Mutex::default(),
            runs: Mutex::default(),
            offered: Mutex::default(),
        }
    }

    /// Makes `program` an installed formatter or linter that answers `out`.
    pub fn tool(&self, program: &str, out: Result<ToolOutput>) {
        lock(&self.tools).insert(program.to_owned(), out);
    }

    /// Every formatter and linter run so far, installed or not, first first.
    pub fn runs(&self) -> Vec<ToolRun> {
        lock(&self.runs).clone()
    }

    /// The extension servers the core offered with its last start or
    /// `known`.
    pub fn offered(&self) -> Vec<ExtServer> {
        lock(&self.offered).clone()
    }

    /// Makes every later start wait until the test adds a permit to the
    /// returned semaphore.
    pub fn hold_starts(&self) -> Arc<tokio::sync::Semaphore> {
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *lock(&self.gate) = Some(gate.clone());
        gate
    }

    /// Every background run so far, first first, also those refused.
    pub fn jobs(&self) -> Vec<BackgroundJob> {
        lock(&self.jobs).clone()
    }

    /// Makes every later background run fail with `why`, or succeed.
    pub fn fail_jobs(&self, why: Option<&str>) {
        *lock(&self.job_fails) = why.map(str::to_owned);
    }

    /// Makes every later background run wait, once recorded, until the
    /// test adds a permit to the returned semaphore.
    pub fn hold_jobs(&self) -> Arc<tokio::sync::Semaphore> {
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        *lock(&self.job_gate) = Some(gate.clone());
        gate
    }

    /// Every server started so far, first first.
    pub fn started(&self) -> Vec<FakeServer> {
        lock(&self.started).clone()
    }

    /// The projects the core asked it to forget, first first.
    pub fn forgotten(&self) -> Vec<ProjectId> {
        lock(&self.forgotten).clone()
    }

    /// The extensions whose caches the core asked it to forget, first
    /// first.
    pub fn forgotten_exts(&self) -> Vec<String> {
        lock(&self.forgotten_exts).clone()
    }
}

impl LanguageServers for FakeLanguageServers {
    fn known(&self, extra: Vec<ExtServer>) -> BoxFuture<'_, Vec<KnownServer>> {
        Box::pin(async move {
            let mut known = self.known.clone();
            for e in &extra {
                if !known.iter().any(|k| k.language == e.language) {
                    known.push(KnownServer {
                        language: e.language.clone(),
                        name: e.server.program.clone(),
                        path: Some(e.server.program.clone()),
                        install: e.server.install.clone(),
                        builtin: false,
                        files: e.files.clone(),
                    });
                }
            }
            *lock(&self.offered) = extra;
            known
        })
    }

    fn sandbox(&self) -> Option<String> {
        self.sandbox.clone()
    }

    fn start(&self, spec: ServerSpec, host: ServerHost) -> BoxFuture<'_, Result<StartedServer>> {
        Box::pin(async move {
            // Set before the gate, so a test sees a held start's offer.
            *lock(&self.offered) = spec.extra.clone();
            let gate = lock(&self.gate).clone();
            if let Some(gate) = gate {
                let _ = gate.acquire().await;
            }
            let own = self
                .known
                .iter()
                .find(|k| k.language == spec.language && k.path.is_some())
                .map(|k| (k.name.clone(), None));
            let (name, ext) = own
                .or_else(|| {
                    let e = spec.extra.first()?;
                    Some((e.server.program.clone(), Some(e.clone())))
                })
                .ok_or_else(|| not_found(format!("a language server for {}", spec.language)))?;
            // Like the real service: an extension's runs unsandboxed only
            // where the core allowed it.
            if self.sandbox.is_none() && ext.as_ref().is_some_and(|e| !e.unsandboxed) {
                return Err(sandbox_only(&name));
            }
            let ext = ext.map(|e| e.ext);
            let server = FakeServer {
                spec,
                host,
                sent: Arc::default(),
                stopped: Arc::default(),
            };
            lock(&self.started).push(server.clone());
            Ok(StartedServer {
                process: Box::new(server),
                name,
                sandbox: self.sandbox.clone(),
                ext,
            })
        })
    }

    fn run_tool(&self, run: ToolRun) -> BoxFuture<'_, Result<ToolOutput>> {
        Box::pin(async move {
            let out = lock(&self.tools).get(&run.program).cloned();
            let program = run.program.clone();
            let refused = self.sandbox.is_none() && !run.unsandboxed;
            lock(&self.runs).push(run);
            if refused {
                return Err(sandbox_only(&program));
            }
            out.unwrap_or_else(|| Err(not_found(program)))
        })
    }

    fn background_sandbox(&self) -> Option<String> {
        self.background_sandbox.clone()
    }

    fn run_background(&self, job: BackgroundJob) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let refused = self.background_sandbox.is_none() && !job.unsandboxed;
            let ext = job.ext.clone();
            lock(&self.jobs).push(job);
            if refused {
                return Err(sandbox_only(&ext));
            }
            let gate = lock(&self.job_gate).clone();
            if let Some(gate) = gate {
                let _ = gate.acquire().await;
            }
            match lock(&self.job_fails).clone() {
                Some(why) => Err(crate::protocol::ProtocolError::new(
                    crate::protocol::ErrorCode::Unavailable,
                    why,
                )),
                None => Ok(()),
            }
        })
    }

    fn forget(&self, project: &ProjectId) {
        lock(&self.forgotten).push(project.clone());
    }

    fn forget_ext(&self, ext: &str) {
        lock(&self.forgotten_exts).push(ext.to_owned());
    }
}

fn sandbox_only(name: &str) -> crate::protocol::ProtocolError {
    crate::protocol::ProtocolError::new(
        crate::protocol::ErrorCode::Unavailable,
        format!("{name} runs only with the sandbox or with Run without the sandbox on"),
    )
}

/// One fake server: records what it was sent, says what the test tells it.
#[derive(Debug, Clone)]
pub struct FakeServer {
    pub spec: ServerSpec,
    host: ServerHost,
    sent: Arc<Mutex<Vec<serde_json::Value>>>,
    stopped: Arc<AtomicBool>,
}

impl FakeServer {
    /// Every message the core sent, in order.
    pub fn sent(&self) -> Vec<serde_json::Value> {
        lock(&self.sent).clone()
    }

    /// Hands `message` to the core as if the server wrote it.
    pub fn say(&self, message: serde_json::Value) {
        let size = message.to_string().len();
        self.host.message(message, size);
    }

    /// Hands `message` to the core as if the server wrote it in `size`
    /// bytes.
    pub fn say_sized(&self, message: serde_json::Value, size: usize) {
        self.host.message(message, size);
    }

    /// Whether the core asks the server to hold its output back.
    pub fn busy(&self) -> bool {
        self.host.busy()
    }

    /// Ends the server as if it exited by itself.
    pub fn exit(&self, code: Option<i32>, reason: Option<String>) {
        self.host.exited(code, reason);
    }

    /// Whether the core stopped it.
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

impl RunningServer for FakeServer {
    fn send(&self, message: serde_json::Value) -> Result<()> {
        lock(&self.sent).push(message);
        Ok(())
    }

    fn stop(&self) {
        if !self.stopped.swap(true, Ordering::SeqCst) {
            self.host.exited(None, None);
        }
    }
}

/// What a [`ServerHost::recording`] host was handed.
#[derive(Debug, Default)]
pub struct HostRecord {
    messages: Mutex<Vec<(serde_json::Value, usize)>>,
    exited: Mutex<Option<(Option<i32>, Option<String>)>>,
    changed: tokio::sync::Notify,
    /// What [`ServerHost::busy`] answers.
    pub busy: AtomicBool,
}

impl HostRecord {
    pub(crate) fn message(&self, message: serde_json::Value, size: usize) {
        lock(&self.messages).push((message, size));
        self.changed.notify_waiters();
    }

    pub(crate) fn exited(&self, code: Option<i32>, reason: Option<String>) {
        *lock(&self.exited) = Some((code, reason));
        self.changed.notify_waiters();
    }

    pub(crate) fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// The messages so far.
    pub fn messages(&self) -> Vec<serde_json::Value> {
        lock(&self.messages)
            .iter()
            .map(|(m, _)| m.clone())
            .collect()
    }

    /// The length each message so far was said to have.
    pub fn sizes(&self) -> Vec<usize> {
        lock(&self.messages).iter().map(|(_, s)| *s).collect()
    }

    /// How the server ended, once it has.
    pub fn exit(&self) -> Option<(Option<i32>, Option<String>)> {
        lock(&self.exited).clone()
    }

    /// Waits until `done` holds for this record. Tests end on the test
    /// runner's time limit if it never does.
    pub async fn wait(&self, done: impl Fn(&Self) -> bool) {
        loop {
            // Created before the check, so a change in between still wakes it.
            let changed = self.changed.notified();
            if done(self) {
                return;
            }
            changed.await;
        }
    }
}
