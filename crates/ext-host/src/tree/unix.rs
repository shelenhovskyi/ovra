//! Walking a folder by descriptor: the folder is opened once, and every
//! folder and file under it is opened relative to its parent's descriptor
//! without following a link, so one swapped for a link between the walk
//! and the read is refused instead of followed.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, Stat, fstat, openat, statat};

use super::Kind;

/// What the walk saw of a file, to tell whether the opened one is it.
pub(super) type FileId = Stat;

/// The folder being read, opened without following a link.
#[derive(Debug)]
pub(super) struct Root(OwnedFd);

fn dir_flags() -> OFlags {
    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

fn kind(stat: &Stat) -> Kind {
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Symlink => Kind::Link,
        FileType::Directory => Kind::Dir,
        FileType::RegularFile => Kind::File {
            len: u64::try_from(stat.st_size).unwrap_or(u64::MAX),
            hard_linked: stat.st_nlink > 1,
            id: *stat,
        },
        _ => Kind::Other,
    }
}

pub(super) fn same_file(a: &FileId, b: &FileId) -> bool {
    a.st_dev == b.st_dev && a.st_ino == b.st_ino
}

impl Root {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        Ok(Self(rustix::fs::open(path, dir_flags(), Mode::empty())?))
    }

    /// Runs `f` on the folder `rel` ("" for the root), each folder on the
    /// way opened relative to the one before it, none of them a link.
    fn in_dir<T>(
        &self,
        rel: &str,
        f: impl FnOnce(BorrowedFd<'_>) -> io::Result<T>,
    ) -> io::Result<T> {
        let mut dir: Option<OwnedFd> = None;
        for name in rel.split('/').filter(|n| !n.is_empty()) {
            let parent = dir.as_ref().map_or(self.0.as_fd(), AsFd::as_fd);
            dir = Some(openat(parent, name, dir_flags(), Mode::empty())?);
        }
        f(dir.as_ref().map_or(self.0.as_fd(), AsFd::as_fd))
    }

    /// The entries of the folder `rel`, each looked at without following
    /// a link.
    pub(super) fn list(&self, rel: &str) -> io::Result<Vec<(std::ffi::OsString, Kind)>> {
        self.in_dir(rel, |dir| {
            let mut entries = Vec::new();
            for entry in Dir::read_from(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                if matches!(name.to_bytes(), b"." | b"..") {
                    continue;
                }
                let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
                entries.push((OsStr::from_bytes(name.to_bytes()).to_owned(), kind(&stat)));
            }
            Ok(entries)
        })
    }

    /// Opens the file `rel` for reading: no link on the way or at the end,
    /// and only a plain file (a pipe or device is opened without waiting
    /// and refused).
    pub(super) fn open_file(&self, rel: &str) -> io::Result<(File, Kind)> {
        let (parent, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let fd = self.in_dir(parent, |dir| {
            let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            Ok(openat(dir, name, flags, Mode::empty())?)
        })?;
        let kind = kind(&fstat(&fd)?);
        Ok((File::from(fd), kind))
    }
}
