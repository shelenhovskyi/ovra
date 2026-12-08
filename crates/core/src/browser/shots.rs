//! The screenshots agents take with `browser_screenshot`, `browser_sizes`
//! and `simulator_screenshot`, and the pictures they show with
//! `show_image`, kept so the person sees in Reviews what the agent saw. In
//! memory only, the last few of each session, and a bound on them all: the
//! oldest go first.

use std::collections::VecDeque;

use base64::Engine as _;

use super::Result;
use crate::protocol::agents::SessionId;
use crate::protocol::browser::{PageInfo, ShotInfo};
use crate::protocol::{ErrorCode, ProtocolError};

/// The last this many of a session's screenshots: one `browser_sizes`
/// takes three of them, and a burst of reads of screenshots (each kept as
/// one, so the person sees them in the conversation) takes many.
const PER_SESSION: usize = 16;
/// A larger screenshot (a long full page) is not kept.
const MAX_SHOT: usize = 8 << 20;
/// All sessions' screenshots together.
const MAX_ALL: usize = 64 << 20;

#[derive(Debug, Default)]
pub(super) struct Shots {
    /// Oldest first.
    kept: VecDeque<Shot>,
    bytes: usize,
    last_id: u64,
}

#[derive(Debug)]
struct Shot {
    session: SessionId,
    info: ShotInfo,
    png: Vec<u8>,
}

impl Shots {
    /// Keeps the screenshot; its id, or `None` for one too large to keep.
    pub(super) fn keep(&mut self, session: &SessionId, page: PageInfo, png: &[u8]) -> Option<u64> {
        self.keep_named(session, page.url, page.title, png)
    }

    /// [`Shots::keep`] of a picture that is not of a page: `title` says
    /// what it shows, `url` may be empty.
    pub(super) fn keep_named(
        &mut self,
        session: &SessionId,
        url: String,
        title: String,
        png: &[u8],
    ) -> Option<u64> {
        if png.is_empty() || png.len() > MAX_SHOT {
            return None;
        }
        self.last_id += 1;
        let info = ShotInfo {
            id: self.last_id,
            url,
            title,
        };
        self.bytes += png.len();
        self.kept.push_back(Shot {
            session: session.clone(),
            info,
            png: png.to_vec(),
        });
        if self.kept.iter().filter(|s| s.session == *session).count() > PER_SESSION {
            let oldest = self.kept.iter().position(|s| s.session == *session);
            self.remove(oldest);
        }
        while self.bytes > MAX_ALL {
            self.remove(Some(0));
        }
        Some(self.last_id)
    }

    fn remove(&mut self, at: Option<usize>) {
        if let Some(shot) = at.and_then(|i| self.kept.remove(i)) {
            self.bytes -= shot.png.len();
        }
    }

    /// The session's screenshots, oldest first.
    pub(super) fn of(&self, session: &SessionId) -> Vec<ShotInfo> {
        self.kept
            .iter()
            .filter(|s| s.session == *session)
            .map(|s| s.info.clone())
            .collect()
    }

    /// One of the session's screenshots, base64.
    pub(super) fn png(&self, session: &SessionId, id: u64) -> Result<String> {
        self.bytes_of(session, id)
            .map(|png| base64::engine::general_purpose::STANDARD.encode(png))
    }

    /// One of the session's screenshots.
    pub(super) fn bytes_of(&self, session: &SessionId, id: u64) -> Result<&[u8]> {
        self.kept
            .iter()
            .find(|s| s.session == *session && s.info.id == id)
            .map(|s| s.png.as_slice())
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    "that screenshot is no longer kept: Ovra keeps the last few",
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::browser::PageId;

    fn page(n: u32) -> PageInfo {
        PageInfo {
            id: PageId("pg1".into()),
            session: SessionId("s1".into()),
            url: format!("http://localhost:5173/{n}"),
            title: format!("Page {n}"),
            conditions: Vec::new(),
        }
    }

    #[test]
    fn a_session_keeps_its_last_few_and_a_big_one_is_skipped() {
        let mut shots = Shots::default();
        let (s1, s2) = (SessionId("s1".into()), SessionId("s2".into()));
        for n in 0..PER_SESSION + 2 {
            shots.keep(&s1, page(n as u32), b"png");
        }
        shots.keep(&s2, page(9), b"other");
        shots.keep(&s1, page(7), &vec![0; MAX_SHOT + 1]);
        let titles: Vec<_> = shots.of(&s1).into_iter().map(|s| s.title).collect();
        let last: Vec<_> = (2..PER_SESSION + 2).map(|n| format!("Page {n}")).collect();
        assert_eq!(titles, last);
        let theirs = shots.of(&s2);
        assert_eq!(theirs.len(), 1);
        assert_eq!(
            shots.png(&s2, theirs[0].id).ok().as_deref(),
            Some("b3RoZXI=")
        );
        // Another session's id is not this one's.
        assert!(shots.png(&s1, theirs[0].id).is_err());
        assert!(shots.png(&s1, 1).is_err());
    }

    #[test]
    fn the_oldest_go_when_all_together_are_too_big() {
        let mut shots = Shots::default();
        let big = vec![1; MAX_SHOT];
        for n in 0..9 {
            shots.keep(&SessionId(format!("s{n}")), page(n), &big);
        }
        assert!(shots.of(&SessionId("s0".into())).is_empty());
        assert_eq!(shots.of(&SessionId("s8".into())).len(), 1);
        assert!(shots.bytes <= MAX_ALL);
    }
}
