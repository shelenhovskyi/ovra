//! macOS side of `files_out`: a drag session that carries file URLs, as
//! Finder's does, and the general pasteboard holding file URLs, as Finder's
//! Copy leaves it. Both run on the main thread.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession,
    NSDraggingSource, NSEvent, NSEventModifierFlags, NSEventType, NSPasteboard,
    NSPasteboardWriting, NSView, NSWorkspace,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};

/// The side of the icon shown under the pointer, in points.
const ICON: f64 = 48.0;

thread_local! {
    /// The last drag's source, kept alive while AppKit may still message it
    /// (the session is not documented to retain it); the next drag replaces it.
    static SOURCE: std::cell::RefCell<Option<Retained<Source>>> = const { std::cell::RefCell::new(None) };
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
        fn ended(&self, _session: &NSDraggingSession, _at: NSPoint, _operation: NSDragOperation) {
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

fn url(path: &std::path::Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// Starts dragging `files` (absolute, existing) out of the window whose
/// content view is `ns_view`, from where the pointer is. `ended` runs when
/// the drag is over, dropped or not.
pub(crate) fn start_drag(
    ns_view: *mut c_void,
    files: &[PathBuf],
    ended: Box<dyn Fn()>,
) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    if ns_view.is_null() || files.is_empty() {
        return Err("nothing to drag".to_owned());
    }
    // SAFETY: `ns_view` is the live content view of a Tauri window
    // (`Window::ns_view`), used on the main thread while the window is open.
    let view: &NSView = unsafe { &*ns_view.cast::<NSView>() };
    let window = view.window().ok_or("the window is gone")?;
    let content = window.contentView().ok_or("the window has no content")?;
    let in_window = window.mouseLocationOutsideOfEventStream();
    let at = content.convertPoint_fromView(in_window, None);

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

    let app = NSApplication::sharedApplication(mtm);
    let time = app.currentEvent().map_or(0.0, |e| e.timestamp());
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseDragged,
        in_window,
        NSEventModifierFlags::empty(),
        time,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    )
    .ok_or("could not make the drag's event")?;
    let source = Source::new(mtm, ended);
    let _session = content.beginDraggingSessionWithItems_event_source(
        &NSArray::from_retained_slice(&items),
        &event,
        ProtocolObject::from_ref(&*source),
    );
    SOURCE.with(|kept| *kept.borrow_mut() = Some(source));
    Ok(())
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
        Ok(())
    } else {
        Err("macOS did not take the files".to_owned())
    }
}
