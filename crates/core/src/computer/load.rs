//! The top bar's load word (`docs/specs/computer-limits.md`): it shows
//! only after memory has been short for [`MEMORY_AFTER`] or the CPU busy
//! for [`BUSY_AFTER`], and goes away after [`CALM_AFTER`] of calm, so a
//! short dip never shows.

use std::time::Duration;

use tokio::time::Instant;

use crate::protocol::computer::LoadState;
use crate::protocol::resources::Pressure;

pub(crate) const MEMORY_AFTER: Duration = Duration::from_secs(60);
/// A busy CPU already takes 30 s to count ([`crate::resources`]); the word
/// waits 90 s more, two minutes in all.
pub(crate) const BUSY_AFTER: Duration = Duration::from_secs(90);
pub(crate) const CALM_AFTER: Duration = Duration::from_secs(120);
/// Work that has waited this long shows as "N wait".
pub(crate) const WAIT_LONG: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub(crate) struct Word {
    memory_since: Option<Instant>,
    busy_since: Option<Instant>,
    calm_since: Option<Instant>,
    waiting_since: Option<Instant>,
    pub(crate) shown: LoadState,
    /// When [`Self::shown`] last changed from calm, in milliseconds since
    /// the epoch.
    pub(crate) since_ms: u64,
}

impl Word {
    /// Takes in a sample's pressure and whether anything waits; whether
    /// the word changed.
    pub(crate) fn see(&mut self, pressure: Option<Pressure>, waits: bool, now: Instant) -> bool {
        let since = |at: &mut Option<Instant>, on: bool| {
            if on {
                *at.get_or_insert(now)
            } else {
                *at = None;
                now
            }
        };
        let memory = since(
            &mut self.memory_since,
            pressure == Some(Pressure::LowMemory),
        );
        let busy = since(&mut self.busy_since, pressure == Some(Pressure::BusyCpu));
        since(&mut self.waiting_since, waits);
        let want = if now.duration_since(memory) >= MEMORY_AFTER {
            LoadState::MemoryShort
        } else if now.duration_since(busy) >= BUSY_AFTER {
            LoadState::Busy
        } else {
            LoadState::Calm
        };
        let before = self.shown;
        if want == LoadState::Calm && pressure.is_some() {
            // A dip too short to show still is no calm minute.
            self.calm_since = None;
        } else if want == LoadState::Calm {
            if self.shown != LoadState::Calm {
                let calm = *self.calm_since.get_or_insert(now);
                if now.duration_since(calm) >= CALM_AFTER {
                    self.shown = LoadState::Calm;
                    self.calm_since = None;
                }
            }
        } else {
            self.calm_since = None;
            // Memory says more than the CPU; a word shown stays until calm
            // unless memory takes its place.
            if self.shown == LoadState::Calm || want == LoadState::MemoryShort {
                self.shown = want;
            }
        }
        if before != self.shown {
            self.since_ms = if self.shown == LoadState::Calm {
                0
            } else {
                crate::agents::now_ms()
            };
        }
        before != self.shown
    }

    /// Something has waited for a place or for memory for over a minute.
    pub(crate) fn waiting_long(&self, now: Instant) -> bool {
        self.waiting_since
            .is_some_and(|at| now.duration_since(at) >= WAIT_LONG)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn the_word_waits_a_minute_and_goes_after_two_calm_ones() {
        let mut word = Word::default();
        let mut at = Instant::now();
        let mut step = |word: &mut Word, secs: u64, p: Option<Pressure>| {
            at += Duration::from_secs(secs);
            word.see(p, false, at);
            word.shown
        };
        let low = Some(Pressure::LowMemory);
        assert_eq!(step(&mut word, 0, low), LoadState::Calm);
        // A short dip shows nothing.
        assert_eq!(step(&mut word, 30, low), LoadState::Calm);
        assert_eq!(step(&mut word, 2, None), LoadState::Calm);
        assert_eq!(step(&mut word, 2, low), LoadState::Calm);
        assert_eq!(step(&mut word, 58, low), LoadState::Calm);
        assert_eq!(step(&mut word, 2, low), LoadState::MemoryShort);
        assert!(word.since_ms > 0);
        // It stays through a calm minute, and goes after two.
        assert_eq!(step(&mut word, 60, None), LoadState::MemoryShort);
        assert_eq!(step(&mut word, 2, low), LoadState::MemoryShort);
        assert_eq!(step(&mut word, 2, None), LoadState::MemoryShort);
        assert_eq!(step(&mut word, 119, None), LoadState::MemoryShort);
        assert_eq!(step(&mut word, 1, None), LoadState::Calm);
        assert_eq!(word.since_ms, 0);

        // A busy CPU shows after 90 s more; low memory then takes its place.
        let busy = Some(Pressure::BusyCpu);
        assert_eq!(step(&mut word, 0, busy), LoadState::Calm);
        assert_eq!(step(&mut word, 89, busy), LoadState::Calm);
        assert_eq!(step(&mut word, 1, busy), LoadState::Busy);
        assert_eq!(step(&mut word, 1, low), LoadState::Busy);
        assert_eq!(step(&mut word, 59, low), LoadState::Busy);
        assert_eq!(step(&mut word, 1, low), LoadState::MemoryShort);
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_counts_after_a_minute() {
        let mut word = Word::default();
        let start = Instant::now();
        word.see(None, true, start);
        assert!(!word.waiting_long(start + Duration::from_secs(59)));
        assert!(word.waiting_long(start + Duration::from_secs(60)));
        word.see(None, false, start + Duration::from_secs(61));
        assert!(!word.waiting_long(start + Duration::from_secs(200)));
    }
}
