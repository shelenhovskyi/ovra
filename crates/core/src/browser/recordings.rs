//! Recordings agents make of a page with `browser_record`: its screencast
//! frames, a few a second, so the person sees in Reviews how the change
//! works without running it. In memory only, the last few of each
//! session, bounded in frames and bytes.

use std::collections::{BTreeMap, VecDeque};

use tokio::time::Instant;

use crate::protocol::agents::SessionId;
use crate::protocol::browser::{PageId, PageInfo, RecordedFrame, RecordingInfo};
use crate::protocol::{ErrorCode, ProtocolError};

type Result<T> = std::result::Result<T, ProtocolError>;

/// At most five frames a second.
const GAP_MS: u64 = 200;
/// At most this many frames: a minute at the full rate.
const MAX_FRAMES: usize = 300;
/// At most this many bytes of frames in one recording.
const MAX_BYTES: usize = 16 << 20;
/// The last this many of a session's recordings.
const PER_SESSION: usize = 2;
/// All sessions' recordings together.
const MAX_ALL: usize = 64 << 20;

#[derive(Debug, Default)]
pub(super) struct Recordings {
    /// Recordings running now, by page.
    live: BTreeMap<PageId, Live>,
    /// Finished ones, oldest first.
    kept: VecDeque<Kept>,
    bytes: usize,
    last_id: u64,
}

#[derive(Debug)]
struct Live {
    session: SessionId,
    url: String,
    title: String,
    started: Instant,
    frames: Vec<RecordedFrame>,
    bytes: usize,
}

#[derive(Debug)]
struct Kept {
    session: SessionId,
    info: RecordingInfo,
    frames: Vec<RecordedFrame>,
    bytes: usize,
}

impl Recordings {
    /// Starts recording `page`; false when it already is.
    pub(super) fn start(&mut self, session: &SessionId, page: &PageInfo) -> bool {
        if self.live.contains_key(&page.id) {
            return false;
        }
        let live = Live {
            session: session.clone(),
            url: page.url.clone(),
            title: page.title.clone(),
            started: Instant::now(),
            frames: Vec::new(),
            bytes: 0,
        };
        self.live.insert(page.id.clone(), live);
        true
    }

    pub(super) fn recording(&self, page: &PageId) -> bool {
        self.live.contains_key(page)
    }

    /// A screencast frame of `page`, kept if it records and the last
    /// frame is old enough.
    pub(super) fn frame(&mut self, page: &PageId, jpeg: &str) {
        let Some(live) = self.live.get_mut(page) else {
            return;
        };
        let ms = live.started.elapsed().as_millis() as u64;
        let due = live.frames.last().is_none_or(|f| ms >= f.ms + GAP_MS);
        if due && live.frames.len() < MAX_FRAMES && live.bytes + jpeg.len() <= MAX_BYTES {
            live.bytes += jpeg.len();
            live.frames.push(RecordedFrame {
                ms,
                jpeg: jpeg.to_owned(),
            });
        }
    }

    /// Stops recording `page` and keeps what it recorded; its info.
    pub(super) fn stop(&mut self, page: &PageId) -> Option<RecordingInfo> {
        let live = self.live.remove(page)?;
        self.last_id += 1;
        let info = RecordingInfo {
            id: self.last_id,
            url: live.url,
            title: live.title,
            frames: live.frames.len() as u32,
            ms: live.started.elapsed().as_millis() as u64,
        };
        self.bytes += live.bytes;
        let session = live.session;
        self.kept.push_back(Kept {
            session: session.clone(),
            info: info.clone(),
            frames: live.frames,
            bytes: live.bytes,
        });
        if self.kept.iter().filter(|r| r.session == session).count() > PER_SESSION {
            let oldest = self.kept.iter().position(|r| r.session == session);
            self.remove(oldest);
        }
        while self.bytes > MAX_ALL {
            self.remove(Some(0));
        }
        Some(info)
    }

    /// The session's pages that record now.
    pub(super) fn live_of(&self, session: &SessionId) -> Vec<PageId> {
        self.live
            .iter()
            .filter(|(_, l)| l.session == *session)
            .map(|(p, _)| p.clone())
            .collect()
    }

    fn remove(&mut self, at: Option<usize>) {
        if let Some(gone) = at.and_then(|i| self.kept.remove(i)) {
            self.bytes -= gone.bytes;
        }
    }

    /// The session's recordings, oldest first.
    pub(super) fn of(&self, session: &SessionId) -> Vec<RecordingInfo> {
        self.kept
            .iter()
            .filter(|r| r.session == *session)
            .map(|r| r.info.clone())
            .collect()
    }

    /// One of the session's recordings, frame by frame.
    pub(super) fn frames(&self, session: &SessionId, id: u64) -> Result<Vec<RecordedFrame>> {
        self.kept
            .iter()
            .find(|r| r.session == *session && r.info.id == id)
            .map(|r| r.frames.clone())
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    "that recording is no longer kept: Ovra keeps the last few",
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(n: u32) -> PageInfo {
        PageInfo {
            id: PageId(format!("pg{n}")),
            session: SessionId("s1".into()),
            url: "http://localhost:5173/".into(),
            title: "Demo".into(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn frames_come_a_few_a_second_and_a_session_keeps_its_last_two() {
        let (mut r, s1) = (Recordings::default(), SessionId("s1".into()));
        assert!(r.start(&s1, &page(1)));
        assert!(!r.start(&s1, &page(1)));
        for _ in 0..10 {
            r.frame(&page(1).id, "jpeg");
            tokio::time::advance(std::time::Duration::from_millis(50)).await;
        }
        let first = r
            .stop(&page(1).id)
            .unwrap_or_else(|| panic!("no recording"));
        // 500 ms at one frame per 200 ms: 0, 200 and 400.
        assert_eq!((first.frames, first.ms), (3, 500));
        let ms: Vec<u64> = r
            .frames(&s1, first.id)
            .unwrap_or_default()
            .iter()
            .map(|f| f.ms)
            .collect();
        assert_eq!(ms, [0, 200, 400]);
        for _ in 0..2 {
            r.start(&s1, &page(1));
            r.stop(&page(1).id);
        }
        let kept: Vec<u64> = r.of(&s1).iter().map(|i| i.id).collect();
        assert_eq!(kept, [2, 3]);
        assert!(r.frames(&s1, first.id).is_err());
        assert!(r.frames(&SessionId("s2".into()), 3).is_err());
        assert!(r.stop(&page(9).id).is_none());
    }
}
