//! The window's link to its core (ADR 0040, `docs/specs/background-core.md`,
//! "The shell"): one stream of JSON lines, framed as a remote `--core`'s
//! (`ovra_transport::stdio`). The page's frames go over it with ids of the
//! link's own, written again by the window so a page never writes a raw
//! line; the window's own [`Call`]s go as app lines; events come back in
//! order. The core is in this process for now ([`CoreLink::in_process`]),
//! served over an in-memory stream as a core process serves its socket.
//! Security code.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ovra_core::Core;
use ovra_core::protocol::info::InfoEvent;
use ovra_transport::stdio::{
    AppCall, AppLine, AppReply, Attach, Hello, HelloLine, LOCAL_LINE_MAX, Line, Lines, PING, QUIT,
    REPLACED,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

use crate::core_calls::{Call, Calls};

/// How long a call made while the person waits (a quit, a drag) may take.
const NOW: Duration = Duration::from_secs(5);

/// How long Quit waits for a core being started again to answer.
const RESTART_WAIT: Duration = Duration::from_secs(45);

/// How long Quit waits for the core to end.
const QUIT_WAIT: Duration = Duration::from_secs(10);

/// How long a core may take to say hello: it builds its stores first.
const HELLO_WAIT: Duration = Duration::from_secs(30);

/// How often the window pings: the core gives up on a client quiet for
/// `ovra_transport::stdio::IDLE`.
const PING_EVERY: Duration = Duration::from_secs(20);

/// The core's events held for the window before newer ones are skipped
/// (the page then hears `info.resync`).
pub(crate) const EVENTS_HELD: usize = 4096;

/// The window's link to its core.
#[derive(Clone)]
pub(crate) struct CoreLink {
    /// The connection now; a new one replaces it when the core restarts.
    current: Arc<Mutex<Arc<Shared>>>,
    /// What [`Self::tell`] sends, answered one after another in order.
    told: mpsc::UnboundedSender<Told>,
    /// The window asked its core to quit: a link that ends is not restarted.
    quitting: Arc<AtomicBool>,
    /// Held while a new connection is made: a Quit waits for it, so it
    /// reaches a core started meanwhile.
    restarting: Arc<tokio::sync::Mutex<()>>,
}

struct Shared {
    /// Lines for the core, written by one task in order.
    out: mpsc::UnboundedSender<String>,
    next: AtomicU64,
    /// Page frames sent, by the link's id: the page's id and its reply.
    frames: Mutex<HashMap<u64, (u64, oneshot::Sender<String>)>>,
    /// App lines sent, by id.
    calls: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    /// The core's side ended: nothing sent from now on is answered.
    gone: AtomicBool,
    /// The longest line either side reads.
    line_max: usize,
    /// Becomes true once the core's side ended.
    ended: tokio::sync::watch::Sender<bool>,
}

enum Told {
    Call(Call),
    /// Answered once every call told before it was.
    #[cfg(test)]
    Drained(oneshot::Sender<()>),
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl CoreLink {
    /// A link to `core` in this process, its app lines answered by
    /// `calls`; the core's event frames go to `events`.
    pub(crate) async fn in_process(
        core: Core,
        calls: Calls,
        hello: Hello,
        events: mpsc::Sender<String>,
    ) -> Result<Self, String> {
        let (window_side, core_side) = tokio::io::duplex(1 << 16);
        let (core_read, core_write) = tokio::io::split(core_side);
        let attach = Attach {
            app: Some(Arc::new(calls)),
            line_max: Some(LOCAL_LINE_MAX),
            ..Attach::default()
        };
        tokio::spawn(async move {
            let ended = ovra_transport::stdio::serve_client(
                core,
                tokio::io::BufReader::new(core_read),
                core_write,
                &hello,
                attach,
            )
            .await;
            eprintln!("ovra: the window's link to its core ended: {ended:?}");
        });
        let (read, write) = tokio::io::split(window_side);
        let read = tokio::io::BufReader::new(read);
        let (link, _) = Self::open(read, write, events, LOCAL_LINE_MAX).await?;
        Ok(link)
    }

    /// Reads the core's hello on `read` and starts moving lines both ways,
    /// none longer than `line_max`.
    async fn open<R, W>(
        read: R,
        write: W,
        events: mpsc::Sender<String>,
        line_max: usize,
    ) -> Result<(Self, Hello), String>
    where
        R: AsyncBufRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (shared, hello) = connect(read, write, events, line_max).await?;
        Ok((Self::new(shared), hello))
    }

    fn new(shared: Arc<Shared>) -> Self {
        let (told, queue) = mpsc::unbounded_channel();
        let link = Self {
            current: Arc::new(Mutex::new(shared)),
            told,
            quitting: Arc::new(AtomicBool::new(false)),
            restarting: Arc::default(),
        };
        tokio::spawn(answer_told(link.clone(), queue));
        link
    }

    fn shared(&self) -> Arc<Shared> {
        Arc::clone(&lock(&self.current))
    }

    /// Goes on over `shared`, a new connection to a restarted core.
    #[cfg(any(unix, test))]
    fn replace(&self, shared: Arc<Shared>) {
        *lock(&self.current) = shared;
    }

    /// Whether the core's side of the connection now has ended.
    pub(crate) fn gone(&self) -> bool {
        self.shared().gone.load(Ordering::SeqCst)
    }

    /// Waits until the connection now ends.
    #[cfg(any(unix, test))]
    async fn ended(&self) {
        let mut ended = self.shared().ended.subscribe();
        let _ = ended.wait_for(|ended| *ended).await;
    }

    /// Carries one page frame to the core and returns its reply. The
    /// frame is read as a request (`id`, `method`, `params`) and written
    /// again with the link's own id, so a page writes no line of its own.
    pub(crate) async fn call(&self, frame: &str) -> String {
        let shared = self.shared();
        let Some((page_id, mut request)) = request(frame) else {
            let id = serde_json::from_str::<Value>(frame)
                .ok()
                .and_then(|v| v.get("id")?.as_u64());
            return answer_error(id, "bad_request", "not a request frame");
        };
        let id = shared.next.fetch_add(1, Ordering::Relaxed);
        request.insert("id".to_owned(), json!(id));
        let line = Value::Object(request).to_string();
        // A longer line would end the link, every later call with it.
        if line.len() > shared.line_max {
            return answer_error(Some(page_id), "bad_request", "the request is too large");
        }
        let (reply_tx, reply) = oneshot::channel();
        lock(&shared.frames).insert(id, (page_id, reply_tx));
        let sent = shared.out.send(line);
        // Read after the insert: once the reader is gone, nobody answers.
        if sent.is_err() || shared.gone.load(Ordering::SeqCst) {
            lock(&shared.frames).remove(&id);
        }
        reply.await.unwrap_or_else(|_| {
            answer_error(Some(page_id), "unavailable", "Ovra's core is not running.")
        })
    }

    /// Asks the core `call` and reads its answer as `T`.
    pub(crate) async fn ask<T: DeserializeOwned>(&self, call: Call) -> Result<T, String> {
        let shared = self.shared();
        let call = serde_json::to_value(&call).map_err(|e| e.to_string())?;
        let id = shared.next.fetch_add(1, Ordering::Relaxed);
        let line = serde_json::to_string(&AppLine {
            app: AppCall { id, call },
        })
        .map_err(|e| e.to_string())?;
        if line.len() > shared.line_max {
            return Err("the call is too large".to_owned());
        }
        let (answer_tx, answer) = oneshot::channel();
        lock(&shared.calls).insert(id, answer_tx);
        let sent = shared.out.send(line);
        if sent.is_err() || shared.gone.load(Ordering::SeqCst) {
            lock(&shared.calls).remove(&id);
        }
        let answer = answer
            .await
            .map_err(|_| "Ovra's core is not running.".to_owned())??;
        serde_json::from_value(answer).map_err(|e| format!("not an answer: {e}"))
    }

    /// [`Self::ask`] from code that cannot wait on the async runtime: the
    /// Quit question, a drag the person holds. Never call it from an async
    /// task (`block_on` panics there), nor for a call the core answers on
    /// the main thread.
    pub(crate) fn ask_now<T: DeserializeOwned + Send + 'static>(
        &self,
        call: Call,
    ) -> Result<T, String> {
        let link = self.clone();
        tauri::async_runtime::block_on(async move {
            tokio::time::timeout(NOW, link.ask(call))
                .await
                .map_err(|_| "Ovra's core did not answer.".to_owned())?
        })
    }

    /// Asks the core to quit, which stops its agents (the person's Quit,
    /// an idle core of another build), and waits up to [`QUIT_WAIT`] for
    /// it to close the link.
    pub(crate) async fn quit(&self) {
        self.quitting.store(true, Ordering::SeqCst);
        // A core being started again gets the Quit once it answers.
        let restarting = tokio::time::timeout(RESTART_WAIT, self.restarting.lock()).await;
        let shared = self.shared();
        let mut ended = shared.ended.subscribe();
        let _ = shared.out.send(QUIT.to_owned());
        drop(restarting);
        let _ = tokio::time::timeout(QUIT_WAIT, ended.wait_for(|ended| *ended)).await;
    }

    /// [`Self::quit`] from the app's last moment, on the main thread.
    pub(crate) fn quit_now(&self) {
        let link = self.clone();
        tauri::async_runtime::block_on(async move { link.quit().await });
    }

    /// Tells the core `call` without waiting for its answer; told calls
    /// reach the core in the order they were told.
    pub(crate) fn tell(&self, call: Call) {
        let _ = self.told.send(Told::Call(call));
    }

    /// Waits until every call told so far was answered.
    #[cfg(test)]
    async fn drained(&self) {
        let (done, drained) = oneshot::channel();
        let _ = self.told.send(Told::Drained(done));
        let _ = drained.await;
    }
}

/// Reads the core's hello on `read`, within [`HELLO_WAIT`], and starts
/// moving lines both ways, none longer than `line_max`.
async fn connect<R, W>(
    read: R,
    write: W,
    events: mpsc::Sender<String>,
    line_max: usize,
) -> Result<(Arc<Shared>, Hello), String>
where
    R: AsyncBufRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let mut lines = Lines::with_limit(read, line_max);
    let first = tokio::time::timeout(HELLO_WAIT, lines.next())
        .await
        .map_err(|_| "Ovra's core did not say hello within 30 s.".to_owned())?;
    let Line::Text(first) = first else {
        return Err("Ovra's core closed the link before it said hello.".to_owned());
    };
    let hello = serde_json::from_str::<HelloLine>(&first)
        .map_err(|_| "Ovra's core said something other than hello.".to_owned())?
        .hello;
    let (out, to_write) = mpsc::unbounded_channel();
    let shared = Arc::new(Shared {
        out,
        next: AtomicU64::new(1),
        frames: Mutex::default(),
        calls: Mutex::default(),
        gone: AtomicBool::new(false),
        line_max,
        ended: tokio::sync::watch::Sender::new(false),
    });
    tokio::spawn(write_lines(write, to_write));
    tokio::spawn(read_lines(lines, Arc::clone(&shared), events));
    Ok((shared, hello))
}

/// Answers told calls one after another.
async fn answer_told(link: CoreLink, mut queue: mpsc::UnboundedReceiver<Told>) {
    while let Some(told) = queue.recv().await {
        match told {
            Told::Call(call) => {
                if let Err(why) = link.ask::<Value>(call).await {
                    eprintln!("ovra: the core refused a call: {why}");
                }
            }
            #[cfg(test)]
            Told::Drained(done) => {
                let _ = done.send(());
            }
        }
    }
}

/// The page's id and the request of `frame`, if it is exactly a request
/// frame: a whole-number `id`, a `method` and maybe `params`.
fn request(frame: &str) -> Option<(u64, Map<String, Value>)> {
    let Value::Object(object) = serde_json::from_str(frame).ok()? else {
        return None;
    };
    let id = object.get("id")?.as_u64()?;
    object.get("method")?.as_str()?;
    let known = object
        .keys()
        .all(|key| matches!(key.as_str(), "id" | "method" | "params"));
    known.then_some((id, object))
}

fn answer_error(id: Option<u64>, code: &str, message: &str) -> String {
    json!({ "id": id, "error": { "code": code, "message": message } }).to_string()
}

/// Writes the window's lines, and a ping every [`PING_EVERY`], until the
/// link ends.
async fn write_lines<W: AsyncWrite + Unpin>(
    mut write: W,
    mut lines: mpsc::UnboundedReceiver<String>,
) {
    let start = tokio::time::Instant::now() + PING_EVERY;
    let mut ping = tokio::time::interval_at(start, PING_EVERY);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let line = tokio::select! {
            line = lines.recv() => match line {
                Some(line) => line,
                None => return,
            },
            _ = ping.tick() => PING.to_owned(),
        };
        let written = async {
            write.write_all(line.as_bytes()).await?;
            write.write_all(b"\n").await?;
            write.flush().await
        };
        if written.await.is_err() {
            return;
        }
    }
}

/// Hands each line of the core to whoever waits for it until the link
/// ends; then every call still waiting hears that the core is gone.
async fn read_lines<R: AsyncBufRead + Unpin>(
    mut lines: Lines<R>,
    shared: Arc<Shared>,
    events: mpsc::Sender<String>,
) {
    let mut skipped: u64 = 0;
    while let Line::Text(text) = lines.next().await {
        if text == REPLACED {
            break;
        }
        match read_line(&text) {
            Some(Read::App(reply)) => {
                let waiting = lock(&shared.calls).remove(&reply.app.id);
                if let Some(waiting) = waiting {
                    let answer = match (reply.app.result, reply.app.error) {
                        (_, Some(error)) => Err(error),
                        (result, None) => Ok(result.unwrap_or(Value::Null)),
                    };
                    let _ = waiting.send(answer);
                }
            }
            Some(Read::Reply(id, mut object)) => {
                let waiting = lock(&shared.frames).remove(&id);
                if let Some((page_id, waiting)) = waiting {
                    object.insert("id".to_owned(), json!(page_id));
                    let _ = waiting.send(Value::Object(object).to_string());
                }
            }
            Some(Read::Event) => {
                if skipped > 0 {
                    let resync = ovra_transport::event_frame(InfoEvent::Resync { skipped }.into());
                    if events.try_send(resync).is_ok() {
                        skipped = 0;
                    }
                }
                // With nobody listening, events are dropped; calls go on.
                if let Err(mpsc::error::TrySendError::Full(_)) = events.try_send(text) {
                    skipped += 1;
                }
            }
            None => eprintln!("ovra: the core sent a line the window does not read"),
        }
    }
    // Dropping the senders answers every waiting call: the core is gone.
    shared.gone.store(true, Ordering::SeqCst);
    lock(&shared.frames).clear();
    lock(&shared.calls).clear();
    shared.ended.send_replace(true);
}

enum Read {
    App(AppReply),
    Reply(u64, Map<String, Value>),
    Event,
}

/// What a line of the core is: the answer to an app line (looked for
/// first), an event, or a reply to a page frame by the link's id.
fn read_line(text: &str) -> Option<Read> {
    let Value::Object(object) = serde_json::from_str(text).ok()? else {
        return None;
    };
    if object.contains_key("app") {
        return serde_json::from_value(Value::Object(object))
            .ok()
            .map(Read::App);
    }
    if object.contains_key("event") {
        return (object.len() == 1).then_some(Read::Event);
    }
    let id = object.get("id")?.as_u64()?;
    Some(Read::Reply(id, object))
}

#[cfg(unix)]
pub(crate) mod apart;

#[cfg(test)]
#[path = "core_link/tests.rs"]
mod tests;
