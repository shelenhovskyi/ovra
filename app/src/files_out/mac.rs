//! macOS side of `files_out`: a drag session that carries file URLs, as
//! Finder's does, and the general pasteboard holding file URLs, as Finder's
//! Copy leaves it. All of it runs on the main thread.
//!
//! A drag starts from the real mouse event, never a made-up one: the page
//! arms a drag when the button goes down on a file (`arm`), and a local
//! event monitor (`install`) starts the session on the first mouse-dragged
//! event past a few points, then swallows that event so WebKit does not
//! start its own drag or selection. A drag session started from the page's
//! `dragstart` (after WebKit's own drag was cancelled, an IPC round trip
//! later, with a synthesized event) did nothing in WKWebView.
//!
//! What happened is written to a short log (`files-out.log` in the app's
//! cache folder), as nothing in the window shows why a drag did not start.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession, NSDraggingSource,
    NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSPasteboard, NSPasteboardWriting,
    NSWorkspace,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};

use super::{Gesture, Mouse};

/// The side of the icon shown under the pointer, in points.
const ICON: f64 = 48.0;
/// The log starts over past this size.
const LOG_MAX: u64 = 64 * 1024;

/// What happens to an armed drag, for the page.
pub(crate) enum Drag {
    Started,
    Ended,
    Failed(String),
}

/// The files of the drag the page armed, and who hears what happens to it.
struct Armed {
    files: Vec<PathBuf>,
    tell: Rc<dyn Fn(Drag)>,
}

#[derive(Default)]
struct State {
    /// The button and the pointer, as the monitor saw them.
    gesture: Gesture,
    armed: Option<Armed>,
    /// The last drag's source, kept alive while AppKit may still message it
    /// (the session is not documented to retain it); the next drag replaces it.
    source: Option<Retained<Source>>,
    /// The event monitor, kept for the life of the app.
    monitor: Option<Retained<AnyObject>>,
    log: Option<PathBuf>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Adds a line to the log, if there is one.
fn log(line: &str) {
    let Some(path) = STATE.with(|s| s.borrow().log.clone()) else {
        return;
    };
    let fresh = std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!fresh)
        .truncate(fresh)
        .open(&path);
    if let Ok(mut file) = file {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = writeln!(file, "{secs} {line}");
    }
}

struct SourceIvars {
    ended: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Source` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OvraFilesOutSource"]
    #[ivars = SourceIvars]
    struct Source;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Source {}

    // SAFETY: the methods match the protocol's signatures.
    unsafe impl NSDraggingSource for Source {
        /// Other apps get a copy, and so does Ovra's own window: a file
        /// leaves the project only through a move the page does itself.
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operation_mask(
            &self,
            _session: &NSDraggingSession,
            _context: NSDraggingContext,
        ) -> NSDragOperation {
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _session: &NSDraggingSession, _at: NSPoint, operation: NSDragOperation) {
            log(&format!("drag ended, operation {}", operation.0));
            (self.ivars().ended)();
        }
    }
);

impl Source {
    fn new(mtm: MainThreadMarker, ended: Box<dyn Fn()>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SourceIvars { ended });
        // SAFETY: NSObject's `init` on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

fn url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// Watches the app's own mouse events, so an armed drag starts from a real
/// one. Call once, on the main thread; `log_path` is where the log goes.
pub(crate) fn install(log_path: Option<PathBuf>) {
    if MainThreadMarker::new().is_none() {
        return;
    }
    STATE.with(|s| s.borrow_mut().log = log_path);
    let handler = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands the monitor a live event.
        let event = unsafe { event.as_ref() };
        if on_event(event) {
            std::ptr::null_mut()
        } else {
            std::ptr::from_ref(event).cast_mut()
        }
    });
    let mask =
        NSEventMask::LeftMouseDown | NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
    // SAFETY: the handler returns the event it was given or null, as a
    // local monitor must; AppKit keeps the block while the monitor lives.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) };
    match monitor {
        Some(monitor) => {
            STATE.with(|s| s.borrow_mut().monitor = Some(monitor));
            log("watching for drags");
        }
        None => log("could not watch for drags"),
    }
}

/// One mouse event of the app; true when it started a drag and should go
/// no further.
fn on_event(event: &NSEvent) -> bool {
    let kind = match event.r#type() {
        NSEventType::LeftMouseDown => Mouse::Down,
        NSEventType::LeftMouseDragged => Mouse::Dragged,
        NSEventType::LeftMouseUp => Mouse::Up,
        _ => return false,
    };
    let at = event.locationInWindow();
    let start = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let go = s.gesture.follow(kind, (at.x, at.y), event.windowNumber());
        if kind != Mouse::Dragged {
            s.armed = None;
        }
        if go { s.armed.take() } else { None }
    });
    let Some(armed) = start else {
        return false;
    };
    let tell = Rc::clone(&armed.tell);
    match begin(event, &armed.files, armed.tell) {
        Ok(()) => {
            log(&format!("drag started with {} file(s)", armed.files.len()));
            tell(Drag::Started);
            true
        }
        Err(err) => {
            log(&format!("drag did not start: {err}"));
            tell(Drag::Failed(err));
            false
        }
    }
}

/// Arms a drag of `files` (absolute, existing) for the button held down
/// now: it starts once the pointer moves. `tell` hears when it starts, when
/// it is over (dropped or not) and why it could not start.
pub(crate) fn arm(files: Vec<PathBuf>, tell: Box<dyn Fn(Drag)>) -> Result<(), String> {
    MainThreadMarker::new().ok_or("not on the main thread")?;
    if files.is_empty() {
        return Err("nothing to drag".to_owned());
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.monitor.is_none() {
            return Err("Ovra is not watching for drags.".to_owned());
        }
        // The click may be over before the page asked: then nothing drags.
        if NSEvent::pressedMouseButtons() & 1 != 0 && s.gesture.arm() {
            s.armed = Some(Armed {
                files,
                tell: Rc::from(tell),
            });
        }
        Ok(())
    })
}

/// Starts the session from `event`, a real mouse-dragged event.
fn begin(event: &NSEvent, files: &[PathBuf], tell: Rc<dyn Fn(Drag)>) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let window = event.window(mtm).ok_or("the event has no window")?;
    let content = window.contentView().ok_or("the window has no content")?;
    let at = content.convertPoint_fromView(event.locationInWindow(), None);

    let names: Vec<Retained<NSString>> = files
        .iter()
        .map(|p| NSString::from_str(&p.to_string_lossy()))
        .collect();
    let icon = NSWorkspace::sharedWorkspace().iconForFiles(&NSArray::from_retained_slice(&names));
    if let Some(icon) = &icon {
        icon.setSize(NSSize::new(ICON, ICON));
    }
    let items: Vec<Retained<NSDraggingItem>> = files
        .iter()
        .enumerate()
        .map(|(n, path)| {
            let writer = ProtocolObject::<dyn NSPasteboardWriting>::from_retained(url(path));
            let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), &writer);
            // A small fan, so several files read as several.
            let shift = (n.min(4) as f64) * 3.0;
            let frame = NSRect::new(
                NSPoint::new(at.x - ICON / 2.0 + shift, at.y - ICON / 2.0 - shift),
                NSSize::new(ICON, ICON),
            );
            // SAFETY: the contents of a dragging frame are an NSImage or nil.
            unsafe { item.setDraggingFrame_contents(frame, icon.as_deref().map(|i| &***i)) };
            item
        })
        .collect();

    // The session takes the button-up, so the page would think the button
    // is still down: hand the window one when the drag is over.
    let window_number = window.windowNumber();
    let ended = Box::new(move || {
        release(window_number);
        tell(Drag::Ended);
    });
    let source = Source::new(mtm, ended);
    let _session = content.beginDraggingSessionWithItems_event_source(
        &NSArray::from_retained_slice(&items),
        event,
        ProtocolObject::from_ref(&*source),
    );
    STATE.with(|s| s.borrow_mut().source = Some(source));
    Ok(())
}

/// Sends the window `number` a button-up where the pointer is now.
fn release(number: isize) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    let Some(window) = app.windowWithWindowNumber(number) else {
        return;
    };
    let up = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseUp,
        window.mouseLocationOutsideOfEventStream(),
        NSEventModifierFlags::empty(),
        app.currentEvent().map_or(0.0, |e| e.timestamp()),
        number,
        None,
        0,
        1,
        0.0,
    );
    if let Some(up) = up {
        window.sendEvent(&up);
    }
}

/// Puts `files` (absolute, existing) on the general pasteboard as file URLs,
/// so Finder pastes the files and a chat attaches them.
pub(crate) fn copy(files: &[PathBuf]) -> Result<(), String> {
    MainThreadMarker::new().ok_or("not on the main thread")?;
    let urls: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = files
        .iter()
        .map(|p| ProtocolObject::from_retained(url(p)))
        .collect();
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    if board.writeObjects(&NSArray::from_retained_slice(&urls)) {
        log(&format!("copied {} file(s)", files.len()));
        Ok(())
    } else {
        log("the pasteboard did not take the files");
        Err("macOS did not take the files".to_owned())
    }
}
