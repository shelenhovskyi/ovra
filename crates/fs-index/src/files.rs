//! Reading and writing single files.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use ovra_services::Result;
use ovra_services::path::RelPath;
use ovra_services::protocol::fs::{FileBody, FileContent};
use ovra_services::protocol::{ErrorCode, ProtocolError};

use crate::resolve::{self, io_error};

/// Files larger than this are answered with [`FileBody::TooLarge`].
pub(crate) const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

/// Suffix of the temporary files used for atomic writes; the watcher skips them.
pub(crate) const TMP_SUFFIX: &str = ".ovra-tmp";

pub(crate) fn mtime_ms(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn not_a_file(path: &RelPath) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, format!("{path} is not a plain file"))
}

pub(crate) fn read(root: &Path, path: &RelPath) -> Result<FileContent> {
    let (_, real) = resolve::existing(root, path)?;
    // A device or pipe reports no size and may never end (`/dev/zero`):
    // asked before opening, as opening a pipe waits for a writer, and again
    // of what was opened, in case it was swapped in between.
    if !fs::metadata(&real)
        .map_err(|e| io_error(path, &e))?
        .is_file()
    {
        return Err(not_a_file(path));
    }
    let file = fs::File::open(&real).map_err(|e| io_error(path, &e))?;
    let meta = file.metadata().map_err(|e| io_error(path, &e))?;
    if !meta.is_file() {
        return Err(not_a_file(path));
    }
    let body = if meta.len() > MAX_FILE_BYTES {
        FileBody::TooLarge
    } else {
        use std::io::Read as _;
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES)
            .read_to_end(&mut bytes)
            .map_err(|e| io_error(path, &e))?;
        FileBody::of(path.as_str(), bytes)
    };
    Ok(FileContent {
        path: path.to_string(),
        size: meta.len(),
        mtime_ms: mtime_ms(&meta),
        body,
    })
}

/// Up to `max` bytes of a file from byte `offset` on, and its size.
pub(crate) fn read_part(
    root: &Path,
    path: &RelPath,
    offset: u64,
    max: u64,
) -> Result<(Vec<u8>, u64)> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let (_, real) = resolve::existing(root, path)?;
    // Asked before opening: Windows refuses to open a folder as a file, and
    // a pipe would never answer.
    if !fs::metadata(&real)
        .map_err(|e| io_error(path, &e))?
        .is_file()
    {
        return Err(not_a_file(path));
    }
    let mut file = fs::File::open(&real).map_err(|e| io_error(path, &e))?;
    let meta = file.metadata().map_err(|e| io_error(path, &e))?;
    if !meta.is_file() {
        return Err(not_a_file(path));
    }
    let size = meta.len();
    file.seek(SeekFrom::Start(offset.min(size)))
        .map_err(|e| io_error(path, &e))?;
    let mut bytes = Vec::new();
    file.take(max)
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(path, &e))?;
    Ok((bytes, size))
}

/// Writes `text` atomically (temporary file + rename), keeping the old
/// file's permissions. Missing parent directories are created. With
/// `expected_mtime_ms`, the file must still exist and have that mtime.
pub(crate) fn write(
    root: &Path,
    path: &RelPath,
    text: &str,
    expected_mtime_ms: Option<u64>,
) -> Result<u64> {
    let target = resolve::for_write(root, path)?;
    let permissions = match fs::metadata(&target) {
        Ok(meta) if meta.is_dir() => return Err(not_a_file(path)),
        Ok(meta) => {
            if expected_mtime_ms.is_some_and(|expected| expected != mtime_ms(&meta)) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("{path} changed on disk"),
                ));
            }
            Some(meta.permissions())
        }
        // The client saw this file, so it was deleted or renamed since:
        // writing would silently bring it back.
        Err(e) if e.kind() == io::ErrorKind::NotFound && expected_mtime_ms.is_some() => {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{path} was deleted on disk"),
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(io_error(path, &e)),
    };
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(not_a_file(path));
    };
    fs::create_dir_all(dir).map_err(|e| io_error(path, &e))?;

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let tmp = dir.join(format!(
        ".{}.{}-{}{TMP_SUFFIX}",
        name.to_string_lossy(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let written = fs::write(&tmp, text)
        .and_then(|()| permissions.map_or(Ok(()), |p| fs::set_permissions(&tmp, p)))
        .and_then(|()| fs::rename(&tmp, &target));
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(io_error(path, &e));
    }
    let meta = fs::metadata(&target).map_err(|e| io_error(path, &e))?;
    Ok(mtime_ms(&meta))
}
