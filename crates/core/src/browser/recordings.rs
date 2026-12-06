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
/// A recording ends by itself after a minute.
const MAX_MS: u64 = 60_000;
/// At most this many bytes of frames in one recording.
const MAX_BYTES: usize = 16 << 20;
/// The last this many of a session's recordings.
const PER_SESSION: usize = 2;
/// All sessions' recordings together, running and kept: older kept ones
/// go first, then a running one that would pass it ends.
const MAX_ALL: usize = 64 << 20;

#[derive(Debug, Default)]
pub(super) struct Recordings {
    /// Recordings running now, by page.
    live: BTreeMap<PageId, Live>,
    /// Finished ones, oldest first.
    kept: VecDeque<Kept>,
    /// Bytes of kept and running recordings.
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
    /// Starts recording `page`; one page of a session at a time.
    pub(super) fn start(&mut self, session: &SessionId, page: &PageInfo) -> Result<()> {
        if self.live.values().any(|l| l.session == *session) {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "a page records already: stop it first",
            ));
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
        Ok(())
    }

    /// Drops a recording that could not start, without keeping it.
    pub(super) fn cancel(&mut self, page: &PageId) {
        if let Some(live) = self.live.remove(page) {
            self.bytes -= live.bytes;
        }
    }

    pub(super) fn recording(&self, page: &PageId) -> bool {
        self.live.contains_key(page)
    }

    /// A screencast frame of `page`, kept if it records and the last
    /// frame is old enough. A recording that is full or a minute long
    /// ends here and is kept.
    pub(super) fn frame(&mut self, page: &PageId, jpeg: &str) {
        let Some(live) = self.live.get(page) else {
            return;
        };
        let ms = live.started.elapsed().as_millis() as u64;
        let full =
            ms >= MAX_MS || live.frames.len() >= MAX_FRAMES || live.bytes + jpeg.len() > MAX_BYTES;
        let early = live.frames.last().is_some_and(|f| ms < f.ms + GAP_MS);
        if full {
            self.stop(page);
            return;
        }
        if early {
            return;
        }
        while self.bytes + jpeg.len() > MAX_ALL && !self.kept.is_empty() {
            self.remove(Some(0));
        }
        if self.bytes + jpeg.len() > MAX_ALL {
            self.stop(page);
            return;
        }
        if let Some(live) = self.live.get_mut(page) {
            live.bytes += jpeg.len();
            live.frames.push(RecordedFrame {
                ms,
                jpeg: jpeg.to_owned(),
            });
            self.bytes += jpeg.len();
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
            conditions: Vec::new(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn frames_come_a_few_a_second_and_a_session_keeps_its_last_two() {
        let (mut r, s1) = (Recordings::default(), SessionId("s1".into()));
        assert!(r.start(&s1, &page(1)).is_ok());
        assert!(r.start(&s1, &page(2)).is_err());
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
            assert!(r.start(&s1, &page(1)).is_ok());
            r.stop(&page(1).id);
        }
        let kept: Vec<u64> = r.of(&s1).iter().map(|i| i.id).collect();
        assert_eq!(kept, [2, 3]);
        assert!(r.frames(&s1, first.id).is_err());
        assert!(r.frames(&SessionId("s2".into()), 3).is_err());
        assert!(r.stop(&page(9).id).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_recording_ends_by_itself_after_a_minute_and_all_stay_under_the_cap() {
        let mut r = Recordings::default();
        let s1 = SessionId("s1".into());
        assert!(r.start(&s1, &page(1)).is_ok());
        r.frame(&page(1).id, "jpeg");
        tokio::time::advance(std::time::Duration::from_millis(MAX_MS)).await;
        r.frame(&page(1).id, "jpeg");
        assert!(!r.recording(&page(1).id));
        assert_eq!(r.of(&s1).iter().map(|i| i.frames).collect::<Vec<_>>(), [1]);

        // Many sessions' recordings: older kept ones go first.
        let big = "x".repeat(MAX_BYTES / MAX_FRAMES);
        let per = MAX_FRAMES * big.len();
        for n in 0..(MAX_ALL / per + 2) {
            let session = SessionId(format!("t{n}"));
            assert!(r.start(&session, &page(n as u32 + 10)).is_ok());
            for _ in 0..MAX_FRAMES {
                r.frame(&page(n as u32 + 10).id, &big);
                tokio::time::advance(std::time::Duration::from_millis(GAP_MS)).await;
            }
            r.stop(&page(n as u32 + 10).id);
            assert!(r.bytes <= MAX_ALL, "{}", r.bytes);
        }
        assert!(r.of(&s1).is_empty());
        assert!(r.of(&SessionId("t0".into())).is_empty());
    }
}
