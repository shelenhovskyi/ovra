//! The screen of a session that runs in a terminal
//! (`docs/specs/claude-terminal-fallback.md`): its output, numbered like
//! a terminal's, with the tail kept for clients that join late.

/// How much of a session's screen output is kept for `agents.screen`.
const KEEP_BYTES: usize = 1024 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Screen {
    text: String,
    seq: u64,
}

impl Screen {
    /// Keeps `data` and returns its number. Callers hold the sessions'
    /// lock around this and the event, so an `agents.screen` answer and
    /// the events after it never overlap.
    pub(crate) fn push(&mut self, data: &str) -> u64 {
        self.seq += 1;
        self.text.push_str(data);
        // Trim in steps of half the size so long floods copy little.
        if self.text.len() > KEEP_BYTES + KEEP_BYTES / 2 {
            let cut = tail_start(&self.text, KEEP_BYTES);
            self.text.drain(..cut);
        }
        self.seq
    }

    /// At most `KEEP_BYTES` of the latest output, and the last `seq` in it.
    pub(crate) fn tail(&self) -> (String, u64) {
        let start = tail_start(&self.text, KEEP_BYTES);
        (self.text[start..].to_owned(), self.seq)
    }
}

/// Where the last `keep` bytes of `text` start, moved forward to a
/// character boundary.
fn tail_start(text: &str, keep: usize) -> usize {
    let mut start = text.len().saturating_sub(keep);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_the_latest_output_whole_and_numbered() {
        let mut screen = Screen::default();
        assert_eq!(screen.tail(), (String::new(), 0));
        assert_eq!(screen.push("a"), 1);
        assert_eq!(screen.push("b"), 2);
        assert_eq!(screen.tail(), ("ab".to_owned(), 2));
        // A flood keeps only the tail, cut at a character boundary.
        let long = "é".repeat(KEEP_BYTES);
        screen.push(&long);
        let (kept, seq) = screen.tail();
        assert_eq!(seq, 3);
        assert!(kept.len() <= KEEP_BYTES && kept.len() >= KEEP_BYTES - 1);
        assert!(kept.chars().all(|c| c == 'é'));
    }
}
