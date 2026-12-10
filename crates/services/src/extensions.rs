//! Extensions on disk.

use super::*;
use crate::path::RelPath;
use std::fmt::Debug;
use std::path::Path;

/// An extension's folder as read (ADR 0031): its manifest and a hash of
/// its files (`files` of them, `bytes` in all).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtFolder {
    pub manifest: crate::ext::manifest::Manifest,
    /// SHA-256 over every file's path and bytes, in path order.
    pub hash: String,
    pub files: usize,
    pub bytes: u64,
}

/// One folder in Ovra's extensions folder: what it holds now, or why it
/// cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtListed {
    /// The folder's name, which is the id of the extension it holds.
    pub id: String,
    pub read: std::result::Result<ExtFolder, String>,
}

/// Extensions copied into Ovra's data folder (implemented by
/// `ovra-ext-host`; `docs/specs/extensions.md`). Every read refuses links,
/// special files and folders over the limits; nothing here runs anything.
pub trait Extensions: Send + Sync + Debug {
    /// Reads the manifest and hashes the files of `folder` without copying.
    fn inspect(&self, folder: &Path) -> Result<ExtFolder>;
    /// [`Extensions::inspect`] for an agent's draft: `folder` must be
    /// inside `root` (an agent's own folder), with no link on the way from
    /// `root` to it, so a draft never names a folder elsewhere.
    fn inspect_draft(&self, root: &Path, folder: &Path) -> Result<ExtFolder>;
    /// Copies `folder` in through a staging folder and puts it in place in
    /// one step, replacing the extension with its id. Refused unless the
    /// copy's hash is `expect`, the hash the person saw.
    fn add(&self, folder: &Path, expect: &str) -> Result<ExtFolder>;
    /// What is in Ovra's extensions folder now.
    fn list(&self) -> Vec<ExtListed>;
    /// Moves the extension aside until Ovra starts again.
    fn remove(&self, id: &str) -> Result<()>;
    /// Puts back an extension [`Extensions::remove`] moved aside.
    fn undo_remove(&self, id: &str) -> Result<()>;
    /// The person's choices, kept beside the extensions.
    fn accepted(&self) -> Result<crate::ext::accepted::Accepted>;
    fn set_accepted(&self, accepted: &crate::ext::accepted::Accepted) -> Result<()>;
    /// The bytes of the file at `path` in extension `id`'s folder, for its
    /// screen (level 4). Refused when the file, or a folder on the way to
    /// it, is a link or anything but a plain file or folder.
    fn read_file(&self, id: &str, path: &RelPath) -> Result<Vec<u8>>;
    /// The bytes of the plain file `path` in `folder`, which is `root` or
    /// inside it with no link on the way from it: no link on the way to the
    /// file or at its end, opened without following any, so a link swapped
    /// in after a check is never read (a draft's script, a Python tool's
    /// `read_file`).
    fn read_plain(&self, root: &Path, folder: &Path, path: &RelPath) -> Result<Vec<u8>>;
    /// The entries of folder `path` in `root`, each folder on the way
    /// opened following no link; a link among the entries is listed as one.
    fn list_plain(
        &self,
        root: &Path,
        path: &RelPath,
    ) -> Result<Vec<(String, crate::protocol::fs::EntryKind)>>;
}

impl Extensions for Unavailable {
    fn inspect(&self, _: &Path) -> Result<ExtFolder> {
        self.err()
    }
    fn inspect_draft(&self, _: &Path, _: &Path) -> Result<ExtFolder> {
        self.err()
    }
    fn add(&self, _: &Path, _: &str) -> Result<ExtFolder> {
        self.err()
    }
    fn list(&self) -> Vec<ExtListed> {
        Vec::new()
    }
    fn remove(&self, _: &str) -> Result<()> {
        self.err()
    }
    fn undo_remove(&self, _: &str) -> Result<()> {
        self.err()
    }
    fn accepted(&self) -> Result<crate::ext::accepted::Accepted> {
        Ok(crate::ext::accepted::Accepted::default())
    }
    fn set_accepted(&self, _: &crate::ext::accepted::Accepted) -> Result<()> {
        self.err()
    }
    fn read_plain(&self, _: &Path, _: &Path, _: &RelPath) -> Result<Vec<u8>> {
        self.err()
    }
    fn list_plain(
        &self,
        _: &Path,
        _: &RelPath,
    ) -> Result<Vec<(String, crate::protocol::fs::EntryKind)>> {
        self.err()
    }
    fn read_file(&self, _: &str, _: &RelPath) -> Result<Vec<u8>> {
        self.err()
    }
}
