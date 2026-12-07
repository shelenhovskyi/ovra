//! Walking a folder by path where there is no descriptor walk yet
//! (Windows): each entry, and each folder on the way to it, is checked
//! without following a link (a junction counts as one), but one swapped
//! between the check and the read is not caught, and hard links are not
//! detected. The Windows
//! sandbox work brings handle-relative opens here.

use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use super::Kind;

pub(super) type FileId = ();

#[derive(Debug)]
pub(super) struct Root(PathBuf);

fn kind(meta: &Metadata) -> Kind {
    let kind = meta.file_type();
    if kind.is_symlink() {
        Kind::Link
    } else if kind.is_dir() {
        Kind::Dir
    } else if kind.is_file() {
        Kind::File {
            len: meta.len(),
            hard_linked: false,
            id: (),
        }
    } else {
        Kind::Other
    }
}

pub(super) fn same_file(_: &FileId, _: &FileId) -> bool {
    true
}

impl Root {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        Ok(Self(path.to_path_buf()))
    }

    /// The folder `rel`, each folder on the way checked to be a folder and
    /// not a link.
    fn in_dir(&self, rel: &str) -> io::Result<PathBuf> {
        let mut at = self.0.clone();
        for name in rel.split('/').filter(|n| !n.is_empty()) {
            at.push(name);
            let meta = fs::symlink_metadata(&at)?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(io::Error::other("a link or not a folder on the way"));
            }
        }
        Ok(at)
    }

    pub(super) fn list(&self, rel: &str) -> io::Result<Vec<(OsString, Kind)>> {
        let dir = self.in_dir(rel)?;
        let mut entries = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let meta = fs::symlink_metadata(entry.path())?;
            entries.push((entry.file_name(), kind(&meta)));
        }
        Ok(entries)
    }

    pub(super) fn open_file(&self, rel: &str) -> io::Result<(File, Kind)> {
        let (parent, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let path = self.in_dir(parent)?.join(name);
        if fs::symlink_metadata(&path)?.file_type().is_symlink() {
            return Err(io::Error::other("a link"));
        }
        let file = File::open(&path)?;
        let kind = kind(&file.metadata()?);
        Ok((file, kind))
    }
}
