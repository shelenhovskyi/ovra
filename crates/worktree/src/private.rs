//! The bytes a file takes on disk that it shares with no other file
//! (`docs/specs/worktree-setup.md`, "Disk use"): a clone of a project's
//! file takes none until one of them changes, so this is what removing a
//! copy frees. The only `unsafe` in this crate: the volume answers through
//! `getattrlist(2)` (APFS, `ATTR_CMNEXT_PRIVATESIZE`) and the `FIEMAP`
//! ioctl (Linux, extents not marked shared), which have no safe binding.
#![allow(unsafe_code)]

use std::path::Path;

/// The bytes of the regular file at `path` that no other file shares, never
/// through a link; `None` when the volume cannot say.
#[cfg(target_os = "macos")]
pub(crate) fn private_bytes(path: &Path) -> Option<u64> {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt as _;

    /// `struct attrlist` (`<sys/attr.h>`).
    #[repr(C)]
    struct AttrList {
        bitmapcount: u16,
        reserved: u16,
        commonattr: u32,
        volattr: u32,
        dirattr: u32,
        fileattr: u32,
        forkattr: u32,
    }
    /// The answer: its length, which attributes it holds
    /// (`attribute_set_t`), then the private size (`off_t`).
    #[repr(C)]
    #[derive(Default)]
    struct Reply {
        length: u32,
        returned: [u32; 5],
        private: i64,
    }
    const ATTR_BIT_MAP_COUNT: u16 = 5;
    const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
    const ATTR_CMNEXT_PRIVATESIZE: u32 = 0x0000_0008;
    const FSOPT_NOFOLLOW: u32 = 0x0000_0001;
    const FSOPT_ATTR_CMN_EXTENDED: u32 = 0x0000_0020;
    unsafe extern "C" {
        fn getattrlist(
            path: *const c_char,
            list: *mut AttrList,
            buf: *mut c_void,
            size: usize,
            options: u32,
        ) -> c_int;
    }

    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut list = AttrList {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: ATTR_CMN_RETURNED_ATTRS,
        volattr: 0,
        dirattr: 0,
        fileattr: 0,
        forkattr: ATTR_CMNEXT_PRIVATESIZE,
    };
    let mut reply = Reply::default();
    // SAFETY: `path` is a NUL-terminated string, `list` a valid
    // `struct attrlist`, and `reply` is writable for the size given; all
    // three outlive the call.
    let done = unsafe {
        getattrlist(
            path.as_ptr(),
            &mut list,
            (&raw mut reply).cast(),
            size_of::<Reply>(),
            FSOPT_NOFOLLOW | FSOPT_ATTR_CMN_EXTENDED,
        )
    };
    let full = usize::try_from(reply.length).is_ok_and(|n| n >= size_of::<Reply>());
    if done != 0 || !full || reply.returned[4] & ATTR_CMNEXT_PRIVATESIZE == 0 {
        return None;
    }
    u64::try_from(reply.private).ok()
}

/// The bytes of the regular file at `path` that no other file shares, never
/// through a link; `None` when the volume cannot say.
#[cfg(target_os = "linux")]
pub(crate) fn private_bytes(path: &Path) -> Option<u64> {
    use rustix::fs::{FileType, Mode, OFlags, fstat, open};
    use rustix::ioctl::{Opcode, Updater, ioctl, opcode};

    /// `struct fiemap_extent` (`<linux/fiemap.h>`).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Extent {
        logical: u64,
        physical: u64,
        length: u64,
        reserved64: [u64; 2],
        flags: u32,
        reserved: [u32; 3],
    }
    const EXTENTS: usize = 64;
    /// At most this many asks of one file: an agent can make a sparse file
    /// of millions of extents cheaply.
    const ROUNDS: usize = 64;
    /// `struct fiemap` itself, which the ioctl's number is made from.
    #[repr(C)]
    struct Header {
        start: u64,
        length: u64,
        flags: u32,
        mapped: u32,
        count: u32,
        reserved: u32,
    }
    /// `struct fiemap` with room for [`EXTENTS`] extents.
    #[repr(C)]
    struct Map {
        start: u64,
        length: u64,
        flags: u32,
        mapped: u32,
        count: u32,
        reserved: u32,
        extents: [Extent; EXTENTS],
    }
    /// `_IOWR('f', 11, struct fiemap)`.
    const FS_IOC_FIEMAP: Opcode = opcode::read_write::<Header>(b'f', 11);
    const LAST: u32 = 0x0000_0001;
    /// Compressed or otherwise encoded: its length is not what it takes.
    const ENCODED: u32 = 0x0000_0008;
    const SHARED: u32 = 0x0000_2000;

    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = open(path, flags, Mode::empty()).ok()?;
    if FileType::from_raw_mode(fstat(&file).ok()?.st_mode) != FileType::RegularFile {
        return None;
    }
    let mut private = 0;
    let mut start = 0;
    for _ in 0..ROUNDS {
        let mut map = Map {
            start,
            length: u64::MAX,
            flags: 0,
            mapped: 0,
            count: EXTENTS as u32,
            reserved: 0,
            extents: [Extent::default(); EXTENTS],
        };
        // SAFETY: `FS_IOC_FIEMAP` reads and writes a `struct fiemap`
        // followed by `count` extents, which `Map` is, laid out as C does.
        unsafe { ioctl(&file, Updater::<FS_IOC_FIEMAP, Map>::new(&mut map)) }.ok()?;
        let mapped = usize::try_from(map.mapped).ok()?.min(EXTENTS);
        if mapped == 0 {
            return Some(private);
        }
        for extent in &map.extents[..mapped] {
            if extent.flags & ENCODED != 0 {
                return None;
            }
            if extent.flags & SHARED == 0 {
                private += extent.length;
            }
            if extent.flags & LAST != 0 {
                return Some(private);
            }
            let next = extent.logical.saturating_add(extent.length);
            if next <= start {
                return None;
            }
            start = next;
        }
    }
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn private_bytes(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::private_bytes;
    use crate::tests::put;

    /// A plain file's bytes are its own, wherever the volume can say;
    /// a folder, a link or a missing file has none to tell.
    #[test]
    fn a_plain_file_owns_its_bytes_and_nothing_else_is_asked() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = tmp.path();
        put(dir, "a.bin", &"a".repeat(100_000));
        // Windows flushes only a handle opened for writing.
        fs::OpenOptions::new()
            .write(true)
            .open(dir.join("a.bin"))
            .and_then(|f| f.sync_all())
            .unwrap_or_else(|e| panic!("{e}"));
        if let Some(bytes) = private_bytes(&dir.join("a.bin")) {
            assert!(bytes >= 100_000, "{bytes}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("a.bin"), dir.join("link"))
            .unwrap_or_else(|e| panic!("{e}"));
        #[cfg(target_os = "linux")]
        assert_eq!(private_bytes(&dir.join("link")), None);
        assert_eq!(private_bytes(&dir.join("gone")), None);
    }

    /// A fresh clone shares every block with its original (APFS).
    #[cfg(target_os = "macos")]
    #[test]
    fn a_fresh_clone_owns_nothing() {
        use rustix::fs::{CloneFlags, Mode, OFlags, fclonefileat, open};
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = tmp.path();
        put(dir, "a.bin", &"a".repeat(100_000));
        let from = open(dir.join("a.bin"), OFlags::RDONLY, Mode::empty());
        let to = open(dir, OFlags::DIRECTORY, Mode::empty());
        let (Ok(from), Ok(to)) = (from, to) else {
            panic!("cannot open");
        };
        if fclonefileat(&from, &to, "b.bin", CloneFlags::empty()).is_err() {
            return; // Not APFS.
        }
        assert_eq!(private_bytes(&dir.join("b.bin")), Some(0));
    }
}
