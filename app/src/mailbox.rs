//! The only way the app tells a window anything: a `tauri::ipc::Channel`
//! per window, handed over by the window itself (`ovra_subscribe`). Tauri
//! events reach every window that listens for them, whatever window they
//! are sent to, so none are used: a remote machine's window must never
//! hear the laptop's frames, drops or menu, nor the laptop's window the
//! machine's.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tauri::ipc::Channel;
use tokio::sync::mpsc;
use tokio::time::Instant;

#[derive(Default)]
pub(crate) struct Mailboxes(Mutex<HashMap<String, Channel<Value>>>);

impl Mailboxes {
    /// `label`'s channel from now on, replacing one it had (a reload).
    pub(crate) fn set(&self, label: &str, channel: Channel<Value>) {
        self.lock().insert(label.to_owned(), channel);
    }

    /// Whether window `label` listens.
    pub(crate) fn has(&self, label: &str) -> bool {
        self.lock().contains_key(label)
    }

    pub(crate) fn forget(&self, label: &str) {
        self.lock().remove(label);
    }

    /// Hands `message` to the window `label` only.
    pub(crate) fn send(&self, label: &str, message: Value) {
        let channel = self.lock().get(label).cloned();
        if let Some(channel) = channel {
            let _ = channel.send(message);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Channel<Value>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The shortest time between two sends of core events to a window: one
/// display frame. Each send is a script the web view runs (WKWebView
/// `evaluateJavaScript`), and a busy agent streams hundreds of events a
/// second; heard as one message per frame, 300 events a second cost the
/// web view about a third of the CPU (measured on WebKitGTK, 2026-12-09).
pub(crate) const FRAME: Duration = Duration::from_millis(16);

/// The most events one message carries; the rest go in the next one.
const MOST: usize = 256;

/// The next core event frames to hand a window as one message. A lone
/// one goes at once; one that comes less than a [`FRAME`] after the last
/// send waits for the frame to pass, and everything that arrived by then
/// goes with it. `None`: the core is gone.
pub(crate) async fn next_batch(
    events: &mut mpsc::Receiver<String>,
    last: Option<Instant>,
) -> Option<Vec<String>> {
    let first = events.recv().await?;
    if let Some(last) = last {
        tokio::time::sleep_until(last + FRAME).await;
    }
    let mut batch = vec![first];
    while batch.len() < MOST {
        match events.try_recv() {
            Ok(event) => batch.push(event),
            Err(_) => break,
        }
    }
    Some(batch)
}

/// Whether `frame` is the core's event `name` (frames are written compact,
/// the type first).
pub(crate) fn is_event(frame: &str, name: &str) -> bool {
    frame
        .strip_prefix(r#"{"event":{"type":""#)
        .and_then(|rest| rest.strip_prefix(name))
        .is_some_and(|rest| rest.starts_with('"'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: &str = r#"{"event":{"type":"info.ready"}}"#;

    #[tokio::test(start_paused = true)]
    async fn a_lone_event_goes_at_once() {
        let (tx, mut rx) = mpsc::channel(16);
        tx.try_send(READY.to_owned()).expect("room");
        let start = Instant::now();
        let batch = next_batch(&mut rx, Some(start - FRAME))
            .await
            .expect("events");
        assert_eq!(batch.len(), 1);
        assert_eq!(start.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn events_within_a_frame_go_together() {
        let (tx, mut rx) = mpsc::channel(16);
        let sent = Instant::now();
        tx.try_send(READY.to_owned()).expect("room");
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            tx.try_send(READY.to_owned()).expect("room");
            tx.try_send(READY.to_owned()).expect("room");
        });
        let batch = next_batch(&mut rx, Some(sent)).await.expect("events");
        assert_eq!(batch.len(), 3);
        assert_eq!(sent.elapsed(), FRAME);
    }

    #[tokio::test]
    async fn none_once_the_core_is_gone() {
        let (tx, mut rx) = mpsc::channel::<String>(2);
        drop(tx);
        assert!(next_batch(&mut rx, None).await.is_none());
    }

    #[test]
    fn an_event_is_known_by_its_type() {
        assert!(is_event(
            r#"{"event":{"type":"ext.changed"}}"#,
            "ext.changed"
        ));
        assert!(!is_event(
            r#"{"event":{"type":"ext.changed_more"}}"#,
            "ext.changed"
        ));
        assert!(!is_event(READY, "ext.changed"));
        assert!(!is_event(
            r#"{"id":1,"result":"ext.changed"}"#,
            "ext.changed"
        ));
    }
}
