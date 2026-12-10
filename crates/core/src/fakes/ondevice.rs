use std::sync::Mutex;

use crate::protocol::ondevice::OnDeviceEvent;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{BoxFuture, EventSink, NameAsk, NamedTask, OnDevice, OnDeviceCan, Result};

use super::lock;

/// A computer that can do what `can` says. `listen` hears `words` at once,
/// one more word in each `ondevice.heard`; `stop` ends it. `name_task`
/// answers `answer` ("name\nkind"), or refuses without one.
#[derive(Debug, Default)]
pub struct FakeOnDevice {
    pub can: OnDeviceCan,
    pub words: Vec<String>,
    pub answer: Option<String>,
    /// Every naming ask, in order.
    pub asked: Mutex<Vec<NameAsk>>,
    listening: Mutex<Option<EventSink>>,
}

impl FakeOnDevice {
    /// One that can do both, hears `words` and answers `answer`.
    pub fn new(words: &str, answer: Option<&str>) -> Self {
        Self {
            answer: answer.map(str::to_owned),
            can: OnDeviceCan {
                dictation: true,
                model: true,
            },
            words: words.split_whitespace().map(str::to_owned).collect(),
            asked: Mutex::default(),
            listening: Mutex::default(),
        }
    }

    /// One that can do both and hears `words`.
    pub fn hearing(words: &str) -> Self {
        Self::new(words, None)
    }

    pub fn listening(&self) -> bool {
        lock(&self.listening).is_some()
    }
}

impl OnDevice for FakeOnDevice {
    fn can(&self) -> BoxFuture<'_, OnDeviceCan> {
        let can = self.can;
        Box::pin(async move { can })
    }

    fn name_task(&self, ask: NameAsk) -> BoxFuture<'_, Result<NamedTask>> {
        lock(&self.asked).push(ask);
        let answer = self
            .answer
            .as_deref()
            .map(|a| {
                let (name, kind) = a.split_once('\n').unwrap_or((a, "other"));
                NamedTask {
                    name: name.to_owned(),
                    kind: kind.to_owned(),
                }
            })
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::Unavailable,
                    "this computer has no model of its own",
                )
            });
        Box::pin(async move { answer })
    }

    fn listen(&self, sink: EventSink) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if !self.can.dictation {
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "this computer cannot take dictation",
                ));
            }
            self.stop();
            for n in 1..=self.words.len() {
                sink.emit(OnDeviceEvent::Heard {
                    text: self.words[..n].join(" "),
                });
            }
            *lock(&self.listening) = Some(sink);
            Ok(())
        })
    }

    fn stop(&self) {
        if let Some(sink) = lock(&self.listening).take() {
            sink.emit(OnDeviceEvent::Stopped { problem: None });
        }
    }
}
