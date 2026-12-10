use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{Pinned, PinnedFiles, Result};

use super::lock;

/// Serves whatever bytes the test put under a pin's hash, checked or not,
/// so tests see what the core does with wrong bytes; fails for the rest.
#[derive(Debug, Default)]
pub struct FakePinnedFiles {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    asked: AtomicUsize,
}

impl FakePinnedFiles {
    /// Serves `bytes` for every pin with hash `sha256`.
    pub fn serve(&self, sha256: &str, bytes: &[u8]) {
        lock(&self.files).insert(sha256.to_owned(), bytes.to_vec());
    }

    /// How many times it was asked for a file.
    pub fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl PinnedFiles for FakePinnedFiles {
    fn get(&self, pin: &Pinned) -> Result<Vec<u8>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        lock(&self.files)
            .get(&pin.sha256)
            .cloned()
            .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "offline"))
    }
}
