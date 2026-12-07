//! The SimulatorKit side of [`super`], on its own thread: every Objective-C
//! object here is made, used and dropped on that thread. Private classes
//! and functions are looked up by name at run time (nothing links against
//! them), and every private message is sent only to an object that says
//! it answers it: an Xcode that renamed one finds nothing (and touches go
//! through AXe) instead of raising an exception that would end Ovra.
#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use ovra_core::protocol::simulator::DeviceId;
use tokio::sync::oneshot;

use super::{Step, Touched};

/// The guest answers a sent touch in well under 1 ms; one that takes this
/// long went nowhere.
const ACK: Duration = Duration::from_secs(1);
/// Touch messages for the main screen (a foldable "iPhone Duo" takes
/// another target, serve-sim's 0x40000001: not handled, so its touches go
/// nowhere and then through AXe).
const TARGET: u32 = 0x32;
/// `NSEventType` values the message builder takes.
const DOWN: i32 = 1;
const UP: i32 = 2;

type Id = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CgPoint {
    x: f64,
    y: f64,
}

/// `IndigoHIDMessageForMouseNSEvent(point, other point, target, event
/// type, size, edge)`: with a size of 1 x 1 the point is in 0..1.
type MouseFn =
    unsafe extern "C" fn(*const CgPoint, *const CgPoint, u32, i32, f64, f64, u32) -> *mut c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Id;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> Id;
}

fn sel(name: &CStr) -> Id {
    // SAFETY: a NUL-terminated selector name; the runtime keeps selectors
    // for the life of the process.
    unsafe { sel_registerName(name.as_ptr()) }
}

/// Whether `receiver` (an object, or a class for its class methods)
/// answers `name`; false for nil.
fn responds(receiver: Id, name: &CStr) -> bool {
    if receiver.is_null() {
        return false;
    }
    // SAFETY: `respondsToSelector:` is NSObject's, which every object and
    // class here descends from; it takes a selector and answers a BOOL.
    unsafe {
        let call: unsafe extern "C" fn(Id, Id, Id) -> i8 =
            std::mem::transmute(objc_msgSend as *const ());
        call(receiver, sel(c"respondsToSelector:"), sel(name)) != 0
    }
}

/// `[receiver selector]` answering an object (or nil).
fn send0(receiver: Id, name: &CStr) -> Id {
    if !responds(receiver, name) {
        return std::ptr::null_mut();
    }
    // SAFETY: `objc_msgSend` called with the prototype of a method that
    // takes no arguments and answers an object, which every selector
    // passed here is.
    unsafe {
        let call: unsafe extern "C" fn(Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        call(receiver, sel(name))
    }
}

/// `[receiver selector:argument]` answering an object (or nil).
fn send1(receiver: Id, name: &CStr, argument: Id) -> Id {
    if !responds(receiver, name) {
        return std::ptr::null_mut();
    }
    // SAFETY: as in `send0`, for one object (or pointer) argument.
    unsafe {
        let call: unsafe extern "C" fn(Id, Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        call(receiver, sel(name), argument)
    }
}

/// `[receiver selector:a error:&error]` answering an object (or nil).
fn send_error(receiver: Id, name: &CStr, argument: Id) -> Id {
    if !responds(receiver, name) {
        return std::ptr::null_mut();
    }
    let mut error: Id = std::ptr::null_mut();
    // SAFETY: as in `send0`, for an object argument and an `NSError **`.
    unsafe {
        let call: unsafe extern "C" fn(Id, Id, Id, *mut Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        call(receiver, sel(name), argument, &mut error)
    }
}

fn ns_string(text: &str) -> Id {
    let Ok(text) = CString::new(text) else {
        return std::ptr::null_mut();
    };
    // SAFETY: NSString exists in every process that has Foundation, which
    // CoreSimulator brings; the C string outlives the call (the string is
    // copied).
    let class = unsafe { objc_getClass(c"NSString".as_ptr()) };
    send1(
        class,
        c"stringWithUTF8String:",
        text.as_ptr().cast_mut().cast(),
    )
}

fn rust_string(ns: Id) -> Option<String> {
    let utf8 = send0(ns, c"UTF8String");
    if utf8.is_null() {
        return None;
    }
    // SAFETY: `UTF8String` answers a NUL-terminated string that lives as
    // long as the autorelease pool around this call.
    Some(
        unsafe { CStr::from_ptr(utf8.cast()) }
            .to_string_lossy()
            .into_owned(),
    )
}

fn developer_dir() -> String {
    std::process::Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|dir| !dir.is_empty())
        .unwrap_or_else(|| "/Applications/Xcode.app/Contents/Developer".to_owned())
}

/// Loads CoreSimulator and SimulatorKit (which moved in Xcode 27) and finds
/// the message builder; `None` when either is missing.
fn load(dev: &str) -> Option<MouseFn> {
    for path in [
        "/Library/Developer/PrivateFrameworks/CoreSimulator.framework/CoreSimulator".to_owned(),
        format!("{dev}/Library/PrivateFrameworks/CoreSimulator.framework/CoreSimulator"),
        format!("{dev}/../SharedFrameworks/SimulatorKit.framework/SimulatorKit"),
        format!("{dev}/Library/PrivateFrameworks/SimulatorKit.framework/SimulatorKit"),
    ] {
        if let Ok(path) = CString::new(path) {
            // SAFETY: loading a system framework by path; a missing one
            // answers null, which is fine.
            unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW) };
        }
    }
    // SAFETY: looking a symbol up by its NUL-terminated name.
    let found = unsafe {
        libc::dlsym(
            libc::RTLD_DEFAULT,
            c"IndigoHIDMessageForMouseNSEvent".as_ptr(),
        )
    };
    if found.is_null() {
        return None;
    }
    // SAFETY: the symbol is SimulatorKit's message builder, whose C
    // prototype `MouseFn` spells out (as Simulator.app and serve-sim call it).
    Some(unsafe { std::mem::transmute::<*mut c_void, MouseFn>(found) })
}

/// The `SimDevice` with `udid` in Xcode's default device set.
fn device(dev: &str, udid: &str) -> Id {
    // SAFETY: looking a class up by name; null when CoreSimulator is missing.
    let context_class = unsafe { objc_getClass(c"SimServiceContext".as_ptr()) };
    let context = send_error(
        context_class,
        c"sharedServiceContextForDeveloperDir:error:",
        ns_string(dev),
    );
    let set = {
        if !responds(context, c"defaultDeviceSetWithError:") {
            return std::ptr::null_mut();
        }
        let mut error: Id = std::ptr::null_mut();
        // SAFETY: as in `send0`, for an `NSError **` argument.
        unsafe {
            let call: unsafe extern "C" fn(Id, Id, *mut Id) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            call(context, sel(c"defaultDeviceSetWithError:"), &mut error)
        }
    };
    let devices = send0(set, c"devices");
    if !responds(devices, c"count") || !responds(devices, c"objectAtIndex:") {
        return std::ptr::null_mut();
    }
    // SAFETY: `count` on an NSArray answers an NSUInteger.
    let count = unsafe {
        let call: unsafe extern "C" fn(Id, Id) -> usize =
            std::mem::transmute(objc_msgSend as *const ());
        call(devices, sel(c"count"))
    };
    for i in 0..count {
        // SAFETY: `objectAtIndex:` with an index below `count`.
        let one = unsafe {
            let call: unsafe extern "C" fn(Id, Id, usize) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            call(devices, sel(c"objectAtIndex:"), i)
        };
        let id = rust_string(send0(send0(one, c"UDID"), c"UUIDString"));
        if id.is_some_and(|id| id.eq_ignore_ascii_case(udid)) {
            return one;
        }
    }
    std::ptr::null_mut()
}

/// A new `SimDeviceLegacyHIDClient` for the device's current boot, owned
/// (+1): released with `release`.
fn client(dev: &str, udid: &str) -> Option<Id> {
    let device = device(dev, udid);
    if device.is_null() {
        return None;
    }
    // SAFETY: looking the class up by its Swift-mangled name.
    let class = unsafe { objc_getClass(c"_TtC12SimulatorKit24SimDeviceLegacyHIDClient".as_ptr()) };
    // SAFETY: `instancesRespondToSelector:` is NSObject's class method.
    let can_init = !class.is_null()
        && unsafe {
            let call: unsafe extern "C" fn(Id, Id, Id) -> i8 =
                std::mem::transmute(objc_msgSend as *const ());
            call(
                class,
                sel(c"instancesRespondToSelector:"),
                sel(c"initWithDevice:error:"),
            ) != 0
        };
    if !can_init {
        return None;
    }
    let made = send0(class, c"alloc");
    let client = send_error(made, c"initWithDevice:error:", device);
    (!client.is_null()).then_some(client)
}

fn release(object: Id) {
    send0(object, c"release");
}

/// What the guest said to a touch.
#[derive(PartialEq)]
enum Answer {
    Took,
    /// An error: the client is stale (the device rebooted).
    Refused,
    /// No answer in time: the touch may still land, so it is not sent again.
    Silent,
}

const SEND: &CStr = c"sendWithMessage:freeWhenDone:completionQueue:completion:";

/// Hands one touch to `client` and waits for the guest's answer.
fn send_touch(client: Id, queue: Id, mouse: MouseFn, step: Step) -> Answer {
    if !responds(client, SEND) {
        return Answer::Refused;
    }
    let point = CgPoint {
        x: step.x,
        y: step.y,
    };
    let kind = if step.up { UP } else { DOWN };
    // SAFETY: SimulatorKit's builder answers a malloc'd message (or null);
    // with `freeWhenDone` the client frees it.
    let message = unsafe { mouse(&point, std::ptr::null(), TARGET, kind, 1.0, 1.0, 0) };
    if message.is_null() {
        return Answer::Refused;
    }
    let (said, heard) = mpsc::channel::<bool>();
    let done = RcBlock::new(move |error: *mut c_void| {
        let _ = said.send(error.is_null());
    });
    // SAFETY: `sendWithMessage:freeWhenDone:completionQueue:completion:`
    // takes the message pointer, a BOOL, a dispatch queue and a block
    // taking an NSError (nil on success); the block lives until the
    // call returns and is copied by the client.
    unsafe {
        let call: unsafe extern "C" fn(Id, Id, *mut c_void, bool, Id, *const c_void) =
            std::mem::transmute(objc_msgSend as *const ());
        call(
            client,
            sel(SEND),
            message,
            true,
            queue,
            RcBlock::as_ptr(&done).cast(),
        );
    }
    match heard.recv_timeout(ACK) {
        Ok(true) => Answer::Took,
        Ok(false) => Answer::Refused,
        Err(_) => Answer::Silent,
    }
}

enum Job {
    Touch(DeviceId, Step, oneshot::Sender<Touched>),
    Forget(DeviceId),
}

/// Sends jobs to the SimulatorKit thread, which loads SimulatorKit at the
/// first touch.
#[derive(Debug, Clone)]
pub(super) struct Sender {
    jobs: mpsc::Sender<Job>,
}

impl Sender {
    pub(super) fn start() -> Self {
        let (jobs, inbox) = mpsc::channel();
        // A thread that cannot start leaves `inbox` dropped: every touch
        // then answers false and goes through AXe.
        let _ = std::thread::Builder::new()
            .name("simulator-hid".into())
            .spawn(move || run(&inbox));
        Self { jobs }
    }

    /// Whether `step` reached `device`.
    pub(super) async fn touch(&self, device: &DeviceId, step: Step) -> Touched {
        let (said, heard) = oneshot::channel();
        if self
            .jobs
            .send(Job::Touch(device.clone(), step, said))
            .is_err()
        {
            return Touched::Refused;
        }
        // A thread stuck in SimulatorKit (a device shutting down can hold
        // its lock for seconds) holds up this touch no longer than this.
        match tokio::time::timeout(3 * ACK, heard).await {
            Ok(Ok(touched)) => touched,
            // The thread ended (it never sent it).
            Ok(Err(_)) => Touched::Refused,
            Err(_) => Touched::Unknown,
        }
    }

    pub(super) fn forget(&self, device: &DeviceId) {
        let _ = self.jobs.send(Job::Forget(device.clone()));
    }
}

/// What the first touch loads: Xcode's folder, the message builder and a
/// serial dispatch queue for the clients' answers, kept for the life of
/// the thread.
struct Loaded {
    dev: String,
    mouse: Option<MouseFn>,
    queue: Id,
}

fn run(inbox: &mpsc::Receiver<Job>) {
    let mut loaded: Option<Loaded> = None;
    let mut clients: HashMap<DeviceId, Id> = HashMap::new();
    while let Ok(job) = inbox.recv() {
        // SAFETY: pairs with the pop below; objects autoreleased by the
        // lookups go with it.
        let pool = unsafe { objc_autoreleasePoolPush() };
        match job {
            Job::Forget(device) => {
                if let Some(old) = clients.remove(&device) {
                    release(old);
                }
            }
            // Its caller gave up waiting and went on: sending it now
            // would land late.
            Job::Touch(_, _, said) if said.is_closed() => {}
            Job::Touch(device, step, said) => {
                let Loaded { dev, mouse, queue } = loaded.get_or_insert_with(|| {
                    let dev = developer_dir();
                    let mouse = load(&dev);
                    // SAFETY: a serial queue with a NUL-terminated label.
                    let queue = unsafe {
                        dispatch_queue_create(c"ovra.simulator-hid".as_ptr(), std::ptr::null())
                    };
                    Loaded { dev, mouse, queue }
                });
                let (dev, queue) = (dev.as_str(), *queue);
                let sent = mouse.map_or(Touched::Refused, |mouse| {
                    // A client from an earlier boot fails: one new client
                    // and one more try.
                    for fresh in [false, true] {
                        if fresh && let Some(old) = clients.remove(&device) {
                            release(old);
                        }
                        let client = match clients.get(&device) {
                            Some(client) => *client,
                            None => match client(dev, device.as_str()) {
                                Some(made) => *clients.entry(device.clone()).or_insert(made),
                                None => return Touched::Refused,
                            },
                        };
                        match send_touch(client, queue, mouse, step) {
                            Answer::Took => return Touched::Took,
                            Answer::Silent => return Touched::Unknown,
                            Answer::Refused => {}
                        }
                    }
                    Touched::Refused
                });
                let _ = said.send(sent);
            }
        }
        // SAFETY: pops the pool pushed above, on the same thread.
        unsafe { objc_autoreleasePoolPop(pool) };
    }
}
