//! Quiet hours: a phone's own nightly window without pushes. The phone
//! gives the window in its own clock with its offset from UTC, and sends
//! the offset again when it opens, so a change of time zone or summer time
//! moves the window with it.

use serde::{Deserialize, Serialize};

const DAY_MINUTES: i64 = 24 * 60;
/// UTC-14 to UTC+14, the widest offsets in use.
const MAX_OFFSET: i16 = 14 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Quiet {
    /// Minutes after the phone's midnight when quiet begins.
    pub(crate) from: u16,
    /// Minutes after the phone's midnight when it ends; before `from` for a
    /// window over midnight.
    pub(crate) to: u16,
    /// The phone's minutes east of UTC.
    pub(crate) offset: i16,
}

impl Quiet {
    /// Checks what a phone sent; the error says what is wrong.
    pub(crate) fn check(&self) -> Result<(), &'static str> {
        let day = DAY_MINUTES as u16;
        if self.from >= day || self.to >= day {
            return Err("from and to are minutes of a day, 0 to 1439");
        }
        if self.from == self.to {
            return Err("quiet hours need a start and an end apart");
        }
        if !(-MAX_OFFSET..=MAX_OFFSET).contains(&self.offset) {
            return Err("offset is minutes from UTC, at most 14 hours");
        }
        Ok(())
    }

    /// Whether the phone's clock is in the window at `utc_ms`.
    pub(crate) fn covers(&self, utc_ms: u64) -> bool {
        let utc = (utc_ms / 60_000) as i64;
        let local = (utc + i64::from(self.offset)).rem_euclid(DAY_MINUTES);
        let (from, to) = (i64::from(self.from), i64::from(self.to));
        if from < to {
            (from..to).contains(&local)
        } else {
            local >= from || local < to
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Quiet;

    const MINUTE: u64 = 60_000;

    fn at(hour: u64, minute: u64) -> u64 {
        // Some day, at that UTC time.
        20_000 * 24 * 60 * MINUTE + (hour * 60 + minute) * MINUTE
    }

    #[test]
    fn a_night_window_covers_midnight_in_the_phones_own_clock() {
        let night = Quiet {
            from: 23 * 60,
            to: 8 * 60,
            offset: 120,
        };
        // 23:00 at UTC+2 is 21:00 UTC; 08:00 there is 06:00 UTC.
        assert!(!night.covers(at(20, 59)));
        assert!(night.covers(at(21, 0)));
        assert!(night.covers(at(0, 0)));
        assert!(night.covers(at(5, 59)));
        assert!(!night.covers(at(6, 0)));
        let west = Quiet {
            offset: -300,
            ..night
        };
        assert!(west.covers(at(4, 0)), "23:00 at UTC-5");
        assert!(!west.covers(at(13, 0)));
    }

    #[test]
    fn a_day_window_does_not_wrap() {
        let day = Quiet {
            from: 9 * 60,
            to: 17 * 60,
            offset: 0,
        };
        assert!(day.covers(at(9, 0)));
        assert!(!day.covers(at(17, 0)));
        assert!(!day.covers(at(2, 0)));
    }

    #[test]
    fn only_sane_windows_are_kept() {
        let ok = Quiet {
            from: 0,
            to: 1439,
            offset: -840,
        };
        assert_eq!(ok.check(), Ok(()));
        for bad in [
            Quiet { from: 1440, ..ok },
            Quiet { to: 1440, ..ok },
            Quiet { to: 0, ..ok },
            Quiet { offset: 841, ..ok },
            Quiet { offset: -841, ..ok },
            Quiet {
                offset: i16::MIN,
                ..ok
            },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }
}
