//! Files macOS hands over only to the app that took the drop. A screenshot
//! dragged from its floating thumbnail is a file promise: macOS writes it
//! into `$TMPDIR/TemporaryItems/NSIRD_screencaptureui_*/` and Ovra may not
//! open that path later (`Operation not permitted`). Tauri gives the window
//! only the paths, so right at the drop this reads what it cannot open in
//! other ways, into Ovra's own folder for drops, and the drop names those
//! copies instead:
//!
//! 1. the path as a security-scoped URL from the drag's pasteboard;
//! 2. the promise itself, received from the drag's pasteboard
//!    (`NSFilePromiseReceiver`), which macOS writes where Ovra asks;
//! 3. a PNG or JPEG the pasteboard carries as data.
//!
//! What none of them reads stays as dropped, and the import says that
//! macOS refused it. Each try is written to `drops.log` in that folder.
#![allow(unsafe_code)]

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{ClassType, msg_send};
use objc2_app_kit::{NSFilePromiseReceiver, NSPasteboard, NSPasteboardNameDrag};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSOperationQueue, NSString, NSURL};

/// How long a promise may take to arrive before the drop goes on without it.
const PROMISE_WAIT: Duration = Duration::from_secs(5);

/// Whether macOS refuses Ovra the file at `path` (it exists but cannot be opened).
fn refused(path: &Path) -> bool {
    matches!(
        fs::File::open(path),
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied
    )
}

/// Reads the paths of `paths` that Ovra may not open into `into` (emptied
/// first) and calls `done` with the paths to use: the copies where a try
/// worked, the dropped paths elsewhere. Returns `false`, without calling
/// `done`, when every path opens (the drop goes on as it is). Called on the
/// main thread at the drop; `done` may run on another thread, at most
/// `PROMISE_WAIT` later.
pub(crate) fn rescue(
    paths: &[PathBuf],
    into: &Path,
    done: impl FnOnce(Vec<PathBuf>) + Send + 'static,
) -> bool {
    // A drag that carries only promises (the screenshot thumbnail on newer
    // macOS) reaches the window with no paths at all.
    let promised_only = paths.is_empty();
    if !promised_only && !paths.iter().any(|p| refused(p)) {
        return false;
    }
    // SAFETY: `NSPasteboardNameDrag` is a constant AppKit defines; this
    // runs on the main thread at the drop, where the drag's pasteboard
    // still holds what was dropped.
    let pasteboard = NSPasteboard::pasteboardWithName(unsafe { NSPasteboardNameDrag });
    // A text or link drag has no paths either: leave the last rescue alone.
    if promised_only && promises(&pasteboard).is_empty() && image_kind(&pasteboard).is_none() {
        return false;
    }
    let _ = fs::remove_dir_all(into);
    if fs::create_dir_all(into).is_err() {
        return false;
    }
    let log = Log::new(into);
    let mut out = paths.to_vec();
    if promised_only {
        return promised(&pasteboard, into, log, done);
    }
    for (at, path) in paths.iter().enumerate() {
        if !refused(path) {
            continue;
        }
        if let Some(copy) = scoped_copy(&pasteboard, path, into, &log) {
            out[at] = copy;
        }
    }
    let left: Vec<usize> = (0..paths.len())
        .filter(|&at| out[at] == paths[at] && refused(&paths[at]))
        .collect();
    if left.is_empty() {
        done(out);
        return true;
    }
    let receivers = promises(&pasteboard);
    log.line(&format!(
        "{} refused after scoped urls, {} promises",
        left.len(),
        receivers.len()
    ));
    if receivers.is_empty() {
        image_data(&pasteboard, paths, &left, &mut out, into, &log);
        done(out);
        return true;
    }
    receive(
        receivers,
        paths.to_vec(),
        left,
        out,
        into.to_path_buf(),
        log,
        done,
    );
    true
}

/// Try 1: the dropped URL, opened as security-scoped, copied to `into`.
fn scoped_copy(pasteboard: &NSPasteboard, path: &Path, into: &Path, log: &Log) -> Option<PathBuf> {
    let classes = NSArray::from_slice(&[NSURL::class()]);
    // SAFETY: the classes array holds NSURL's class and no options are
    // given, as `readObjectsForClasses:options:` expects.
    let items = unsafe { pasteboard.readObjectsForClasses_options(&classes, None) }?;
    for item in items.iter() {
        let Some(url) = item.downcast_ref::<NSURL>() else {
            continue;
        };
        let same = url
            .filePathURL()
            .and_then(|u| u.path())
            .is_some_and(|p| Path::new(&p.to_string()) == path);
        if !same {
            continue;
        }
        // SAFETY: balanced by `stopAccessingSecurityScopedResource` below
        // on the same URL; a URL without a scope answers false and nothing
        // changes.
        let scoped = unsafe { url.startAccessingSecurityScopedResource() };
        let copy = copy_into(path, into);
        if scoped {
            // SAFETY: see above.
            unsafe { url.stopAccessingSecurityScopedResource() };
        }
        log.line(&format!(
            "scoped url (scope {scoped}) {}: {}",
            path.display(),
            copy.as_ref()
                .map_or_else(|e| e.to_string(), |_| "copied".into())
        ));
        return copy.ok();
    }
    log.line(&format!("no pasteboard url for {}", path.display()));
    None
}

fn copy_into(path: &Path, into: &Path) -> std::io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("no file name"))?;
    let target = into.join(name);
    fs::copy(path, &target)?;
    Ok(target)
}

/// The drag's file promises.
fn promises(pasteboard: &NSPasteboard) -> Vec<Retained<NSFilePromiseReceiver>> {
    let classes = NSArray::from_slice(&[NSFilePromiseReceiver::class()]);
    // SAFETY: as in `scoped_copy`, with NSFilePromiseReceiver's class.
    let Some(items) = (unsafe { pasteboard.readObjectsForClasses_options(&classes, None) }) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| item.downcast::<NSFilePromiseReceiver>().ok())
        .collect()
}

/// How many files a promise will write. A screenshot thumbnail's promise
/// names none until it is received: `fileNames` is nil then, although
/// objc2-app-kit types it non-null and would panic on it.
fn files_promised(receiver: &NSFilePromiseReceiver) -> usize {
    // SAFETY: `fileNames` takes no arguments and returns an NSArray of
    // NSString or nil.
    let names: Option<Retained<NSArray<NSString>>> = unsafe { msg_send![receiver, fileNames] };
    names.map_or(1, |names| names.count().max(1))
}

/// Try 2: has macOS write each promise into `into`, then matches the
/// files by name to the refused paths and calls `done`, once every
/// promise answered or `PROMISE_WAIT` passed.
#[allow(clippy::too_many_arguments)]
fn receive(
    receivers: Vec<Retained<NSFilePromiseReceiver>>,
    paths: Vec<PathBuf>,
    left: Vec<usize>,
    out: Vec<PathBuf>,
    into: PathBuf,
    log: Log,
    done: impl FnOnce(Vec<PathBuf>) + Send + 'static,
) {
    type Done = Box<dyn FnOnce(Vec<PathBuf>) + Send>;
    struct Waiting {
        expected: usize,
        got: Vec<PathBuf>,
        done: Option<Done>,
    }
    let expected: usize = receivers.iter().map(|r| files_promised(r)).sum();
    let waiting = Arc::new(Mutex::new(Waiting {
        expected,
        got: Vec::new(),
        done: Some(Box::new(done)),
    }));
    let finish = {
        let (paths, left, into, log) = (paths.clone(), left.clone(), into.clone(), log.clone());
        move |got: Vec<PathBuf>, done: Done| {
            let mut out = out.clone();
            for &at in &left {
                let name = paths[at].file_name();
                if let Some(file) = got.iter().find(|g| g.file_name() == name) {
                    out[at] = file.clone();
                }
            }
            // A promise named otherwise than its path: one each, in order.
            if got.len() == left.len() {
                for (&at, file) in left.iter().zip(&got) {
                    if out[at] == paths[at] {
                        out[at] = file.clone();
                    }
                }
            }
            log.line(&format!("promises gave {} files: {got:?}", got.len()));
            // Nothing was dropped by path: the promises are the drop.
            if paths.is_empty() {
                out = got;
            }
            let _ = &into;
            done(out);
        }
    };
    let finish = Arc::new(Mutex::new(Some(finish)));
    let end = {
        let (waiting, finish) = (Arc::clone(&waiting), Arc::clone(&finish));
        move || {
            let (got, done) = {
                let mut w = waiting.lock().unwrap_or_else(|e| e.into_inner());
                (std::mem::take(&mut w.got), w.done.take())
            };
            let finish = finish.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let (Some(done), Some(finish)) = (done, finish) {
                finish(got, done);
            }
        }
    };
    let end = Arc::new(end);
    let reader = {
        let (waiting, end, log) = (Arc::clone(&waiting), Arc::clone(&end), log.clone());
        RcBlock::new(move |url: NonNull<NSURL>, error: *mut NSError| {
            // SAFETY: AppKit passes a valid URL and a valid or null error.
            let (url, error) = unsafe { (url.as_ref(), error.as_ref()) };
            let all = {
                let mut w = waiting.lock().unwrap_or_else(|e| e.into_inner());
                match (error, url.path()) {
                    (None, Some(path)) => w.got.push(PathBuf::from(path.to_string())),
                    (Some(error), _) => log.line(&format!("promise failed: {error:?}")),
                    (None, None) => log.line("promise without a path"),
                }
                w.expected = w.expected.saturating_sub(1);
                w.expected == 0
            };
            if all {
                end();
            }
        })
    };
    let destination = NSURL::fileURLWithPath(&NSString::from_str(&into.to_string_lossy()));
    let queue = NSOperationQueue::new();
    let options = NSDictionary::new();
    for receiver in &receivers {
        // SAFETY: an empty options dictionary, a queue of Ovra's own and a
        // reader that only records what it gets; AppKit keeps the block.
        unsafe {
            receiver.receivePromisedFilesAtDestination_options_operationQueue_reader(
                &destination,
                &options,
                &queue,
                &reader,
            );
        }
    }
    // The drop goes on without the promises that never answer.
    std::thread::spawn(move || {
        std::thread::sleep(PROMISE_WAIT);
        log.line("waited for promises");
        end();
    });
}

/// A drop with no paths: what its promises write into `into`, else a PNG or
/// JPEG the pasteboard carries. Returns `false` when it carries neither.
fn promised(
    pasteboard: &NSPasteboard,
    into: &Path,
    log: Log,
    done: impl FnOnce(Vec<PathBuf>) + Send + 'static,
) -> bool {
    let receivers = promises(pasteboard);
    log.line(&format!("no paths, {} promises", receivers.len()));
    if !receivers.is_empty() {
        receive(
            receivers,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            into.to_path_buf(),
            log,
            done,
        );
        return true;
    }
    let extension = if image_kind(pasteboard) == Some("public.jpeg") {
        "jpg"
    } else {
        "png"
    };
    let paths = [into.join(format!("Dropped image.{extension}"))];
    let mut out = paths.to_vec();
    image_data(pasteboard, &paths, &[0], &mut out, into, &log);
    if out[0].exists() {
        done(out);
        true
    } else {
        false
    }
}

/// The kind of image data the pasteboard carries, if any.
fn image_kind(pasteboard: &NSPasteboard) -> Option<&'static str> {
    ["public.png", "public.jpeg"]
        .into_iter()
        .find(|kind| pasteboard.dataForType(&NSString::from_str(kind)).is_some())
}

/// Try 3: the only refused file, when the pasteboard carries a PNG or JPEG.
fn image_data(
    pasteboard: &NSPasteboard,
    paths: &[PathBuf],
    left: &[usize],
    out: &mut [PathBuf],
    into: &Path,
    log: &Log,
) {
    let [at] = left else {
        return;
    };
    for kind in ["public.png", "public.jpeg"] {
        let Some(data) = pasteboard.dataForType(&NSString::from_str(kind)) else {
            continue;
        };
        let name = paths[*at]
            .file_name()
            .map_or_else(|| PathBuf::from("dropped.png"), PathBuf::from);
        let target = into.join(name);
        let wrote = fs::write(&target, data.to_vec());
        log.line(&format!("{kind} data: {wrote:?}"));
        if wrote.is_ok() {
            out[*at] = target;
        }
        return;
    }
    log.line("no image data");
}

/// `drops.log` in the drops folder: which try read what.
#[derive(Clone)]
struct Log(Arc<Mutex<Option<fs::File>>>);

impl Log {
    fn new(into: &Path) -> Self {
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(into.join("drops.log"))
            .ok();
        Self(Arc::new(Mutex::new(file)))
    }

    fn line(&self, text: &str) {
        if let Some(file) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = writeln!(file, "{text}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_promise_that_names_no_files_counts_as_one() {
        let receiver = NSFilePromiseReceiver::new();
        assert_eq!(files_promised(&receiver), 1);
    }
}
