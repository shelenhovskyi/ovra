//! The window's way to its core for what is not the page's (ADR 0040,
//! `docs/specs/background-core.md`, "The shell"): every [`Call`] goes
//! through here, written as the app line the core's process reads, so
//! the window never holds the core's services itself. Security code.

use std::time::Duration;

use serde::de::DeserializeOwned;
use tokio::sync::mpsc;

use crate::core_calls::{Call, Calls};

/// How long a call made while the person waits (a quit, a drag) may take.
const NOW: Duration = Duration::from_secs(5);

/// The window's link to its core.
#[derive(Clone)]
pub(crate) struct CoreLink {
    calls: Calls,
    /// What [`Self::tell`] sends, answered one after another in order.
    told: mpsc::UnboundedSender<Told>,
}

enum Told {
    Call(Call),
    /// Answered once every call told before it was.
    #[cfg(test)]
    Drained(tokio::sync::oneshot::Sender<()>),
}

impl CoreLink {
    /// A link to a core in this process.
    pub(crate) fn in_process(calls: Calls) -> Self {
        let (told, mut queue) = mpsc::unbounded_channel();
        let link = Self { calls, told };
        let answering = link.clone();
        tauri::async_runtime::spawn(async move {
            while let Some(told) = queue.recv().await {
                match told {
                    Told::Call(call) => {
                        if let Err(why) = answering.ask::<serde_json::Value>(call).await {
                            eprintln!("ovra: the core refused a call: {why}");
                        }
                    }
                    #[cfg(test)]
                    Told::Drained(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        link
    }

    /// Asks the core `call` and reads its answer as `T`.
    pub(crate) async fn ask<T: DeserializeOwned>(&self, call: Call) -> Result<T, String> {
        // As written on the line, so both sides keep to it.
        let call = serde_json::to_value(&call).map_err(|e| e.to_string())?;
        let answer = self.calls.answer(call).await?;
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

    /// Tells the core `call` without waiting for its answer; told calls
    /// reach the core in the order they were told.
    pub(crate) fn tell(&self, call: Call) {
        let _ = self.told.send(Told::Call(call));
    }

    /// Waits until every call told so far was answered.
    #[cfg(test)]
    async fn drained(&self) {
        let (done, drained) = tokio::sync::oneshot::channel();
        let _ = self.told.send(Told::Drained(done));
        let _ = drained.await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ovra_core::Core;
    use ovra_core::protocol::Event;
    use ovra_core::protocol::ext::ExtEvent;
    use ovra_fs_index::FsIndex;
    use ovra_store::Store;

    use super::CoreLink;
    use crate::core_calls::{Call, Calls, Here};

    #[tokio::test]
    async fn told_calls_reach_the_core_in_order() {
        let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let store = Arc::new(Store::open(data.path()).unwrap_or_else(|e| panic!("{e}")));
        let fs = Arc::new(FsIndex::new());
        let core = Core::builder("test").projects(store.clone()).build();
        let mut events = core.subscribe();
        let link = CoreLink::in_process(Calls::new(core, fs, store));
        // Each call changes what the one before set, so the core says so
        // each time; two swapped calls would set one value twice.
        for n in 0..20 {
            let here = if n % 2 == 0 { Here::Off } else { Here::On };
            link.tell(Call::SetScreens { here });
        }
        link.drained().await;
        let mut changes = 0;
        while let Ok(event) = events.try_recv() {
            if matches!(event, Event::Ext(ExtEvent::Changed)) {
                changes += 1;
            }
        }
        assert_eq!(changes, 20);
    }
}
