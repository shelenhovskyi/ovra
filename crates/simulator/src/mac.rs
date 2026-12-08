//! Objective-C plumbing the SimulatorKit paths share (touches in
//! `hid_mac.rs`, frames in `fb_mac.rs`): private classes are looked up by
//! name at run time and every private message is sent only to an object
//! that says it answers it, so an Xcode that renamed one finds nothing
//! instead of raising an exception that would end Ovra.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_void};

pub(crate) type Id = *mut c_void;

#[link(name = "objc")]
unsafe extern "C" {
    pub(crate) fn objc_getClass(name: *const c_char) -> Id;
    pub(crate) fn sel_registerName(name: *const c_char) -> Id;
    pub(crate) fn objc_msgSend();
    pub(crate) fn objc_autoreleasePoolPush() -> *mut c_void;
    pub(crate) fn objc_autoreleasePoolPop(pool: *mut c_void);
}

pub(crate) fn sel(name: &CStr) -> Id {
    // SAFETY: a NUL-terminated selector name; the runtime keeps selectors
    // for the life of the process.
    unsafe { sel_registerName(name.as_ptr()) }
}

/// Whether `receiver` (an object, or a class for its class methods)
/// answers `name`; false for nil.
pub(crate) fn responds(receiver: Id, name: &CStr) -> bool {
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
pub(crate) fn send0(receiver: Id, name: &CStr) -> Id {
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
pub(crate) fn send1(receiver: Id, name: &CStr, argument: Id) -> Id {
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
pub(crate) fn send_error(receiver: Id, name: &CStr, argument: Id) -> Id {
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

pub(crate) fn ns_string(text: &str) -> Id {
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

pub(crate) fn rust_string(ns: Id) -> Option<String> {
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

pub(crate) fn developer_dir() -> String {
    std::process::Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|dir| !dir.is_empty())
        .unwrap_or_else(|| "/Applications/Xcode.app/Contents/Developer".to_owned())
}

/// Loads CoreSimulator and SimulatorKit (which moved in Xcode 27); a
/// missing one is left out.
pub(crate) fn load_frameworks(dev: &str) {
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
}

/// The `SimDevice` with `udid` in Xcode's default device set.
pub(crate) fn device(dev: &str, udid: &str) -> Id {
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
    items(send0(set, c"devices"))
        .into_iter()
        .find(|one| {
            rust_string(send0(send0(*one, c"UDID"), c"UUIDString"))
                .is_some_and(|id| id.eq_ignore_ascii_case(udid))
        })
        .unwrap_or(std::ptr::null_mut())
}

/// The objects in an `NSArray` (none for nil or another object).
pub(crate) fn items(array: Id) -> Vec<Id> {
    if !responds(array, c"count") || !responds(array, c"objectAtIndex:") {
        return Vec::new();
    }
    // SAFETY: `count` on an NSArray answers an NSUInteger.
    let count = unsafe {
        let call: unsafe extern "C" fn(Id, Id) -> usize =
            std::mem::transmute(objc_msgSend as *const ());
        call(array, sel(c"count"))
    };
    (0..count)
        .map(|i| {
            // SAFETY: `objectAtIndex:` with an index below `count`.
            unsafe {
                let call: unsafe extern "C" fn(Id, Id, usize) -> Id =
                    std::mem::transmute(objc_msgSend as *const ());
                call(array, sel(c"objectAtIndex:"), i)
            }
        })
        .collect()
}

/// Sends `release` to an object this side owns.
pub(crate) fn release(object: Id) {
    send0(object, c"release");
}
