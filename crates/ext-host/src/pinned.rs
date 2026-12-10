//! Files fetched on first use (`docs/specs/grammars-on-demand.md`): the
//! language grammars pinned in `languages/downloads.json`, kept in
//! `<data>/grammars/<sha256>` once fetched. Nothing here runs anything; the
//! editor loads a grammar only after the core checked its hash again.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{Pinned, PinnedFiles, Result};
use sha2::{Digest, Sha256};

type Fetch = dyn Fn(&str, u64) -> std::result::Result<Vec<u8>, String> + Send + Sync;

/// The real [`PinnedFiles`] over `<data>/grammars/`, fetching over HTTPS.
pub struct PinnedDownloads {
    dir: PathBuf,
    fetch: Box<Fetch>,
}

impl std::fmt::Debug for PinnedDownloads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PinnedDownloads")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl PinnedDownloads {
    /// Keeps fetched files in `<data_dir>/grammars/`, made when first needed.
    pub fn new(data_dir: &Path) -> Self {
        let agent = agent();
        Self::with_fetch(
            data_dir,
            Box::new(move |url, size| fetch(&agent, url, size)),
        )
    }

    fn with_fetch(data_dir: &Path, fetch: Box<Fetch>) -> Self {
        Self {
            dir: data_dir.join("grammars"),
            fetch,
        }
    }

    fn kept(&self, pin: &Pinned) -> Option<Vec<u8>> {
        let path = self.dir.join(&pin.sha256);
        let meta = fs::symlink_metadata(&path).ok()?;
        // Only a plain file of the pinned size is read; a link or a broken copy is fetched again.
        if meta.is_file() && meta.len() == pin.size {
            let bytes = fs::read(&path).ok()?;
            if matches(pin, &bytes) {
                return Some(bytes);
            }
        }
        let _ = fs::remove_file(&path);
        None
    }

    /// Removes copies a crash left half written.
    fn drop_parts(&self, pin: &Pinned) {
        let prefix = format!(".{}.", pin.sha256);
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".part"))
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    fn keep(&self, pin: &Pinned, bytes: &[u8]) -> std::io::Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(&self.dir)?;
        let part = self.dir.join(format!(
            ".{}.{}.{}.part",
            pin.sha256,
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let written = fs::File::create(&part).and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        });
        let kept = written.and_then(|()| fs::rename(&part, self.dir.join(&pin.sha256)));
        if kept.is_err() {
            let _ = fs::remove_file(&part);
        }
        kept
    }
}

impl PinnedFiles for PinnedDownloads {
    fn get(&self, pin: &Pinned) -> Result<Vec<u8>> {
        if !is_hash(&pin.sha256) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "not a SHA-256 pin",
            ));
        }
        if let Some(bytes) = self.kept(pin) {
            return Ok(bytes);
        }
        self.drop_parts(pin);
        let mut failed = Vec::new();
        for url in &pin.urls {
            match (self.fetch)(url, pin.size) {
                Ok(bytes) if matches(pin, &bytes) => {
                    if let Err(e) = self.keep(pin, &bytes) {
                        tracing::warn!("could not keep a grammar in {}: {e}", self.dir.display());
                    }
                    return Ok(bytes);
                }
                Ok(_) => failed.push(format!("{url}: not the pinned file")),
                Err(e) => failed.push(format!("{url}: {e}")),
            }
        }
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!("could not fetch the grammar ({})", failed.join("; ")),
        ))
    }
}

/// HTTPS only (on every redirect too), certificates checked by the
/// system's verifier (so a company proxy's own CA works), and the proxy in
/// `HTTPS_PROXY` / `ALL_PROXY` when one is set.
fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .new_agent()
}

/// The body of `url`, refused past `size` bytes.
fn fetch(agent: &ureq::Agent, url: &str, size: u64) -> std::result::Result<Vec<u8>, String> {
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    response
        .body_mut()
        .with_config()
        .limit(size)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

fn is_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn matches(pin: &Pinned, bytes: &[u8]) -> bool {
    u64::try_from(bytes.len()).is_ok_and(|n| n == pin.size)
        && Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            == pin.sha256
}

#[cfg(test)]
mod tests;
