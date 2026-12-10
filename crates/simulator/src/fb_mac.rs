//! The SimulatorKit side of [`super`]: one thread per grab finds the
//! device's main screen surface (`SimDevice.io.ioPorts`, the first port
//! whose descriptor has a `framebufferSurface`, as Simulator.app draws it)
//! and reads it each time its IOSurface seed moves. Every private message
//! goes through `crate::mac`, which sends it only to an object that
//! answers it: a renamed one finds no surface and AXe streams instead.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ovra_services::protocol::simulator::DeviceId;
use tokio::sync::watch;

use super::{Grab, Latest, half_rgb, jpeg};
use crate::mac::{
    developer_dir, device, items, load_frameworks, objc_autoreleasePoolPop,
    objc_autoreleasePoolPush, responds, send0,
};

/// How often the surface's seed is read: a changed screen shows within this.
const POLL: Duration = Duration::from_millis(8);
/// How often the surface is looked up again (a reboot or rotation makes
/// a new one).
const LOOK_AGAIN: Duration = Duration::from_secs(1);
/// `kIOSurfaceLockReadOnly`.
const READ_ONLY: u32 = 1;
/// The pixel format read here, `'BGRA'`.
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");

type Surface = *mut c_void;

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceGetSeed(surface: Surface) -> u32;
    fn IOSurfaceLock(surface: Surface, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(surface: Surface, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceGetBaseAddress(surface: Surface) -> *mut c_void;
    fn IOSurfaceGetAllocSize(surface: Surface) -> usize;
    fn IOSurfaceGetBytesPerRow(surface: Surface) -> usize;
    fn IOSurfaceGetWidth(surface: Surface) -> usize;
    fn IOSurfaceGetHeight(surface: Surface) -> usize;
    fn IOSurfaceGetPixelFormat(surface: Surface) -> u32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRetain(object: *const c_void) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

pub(super) fn start(device: &DeviceId) -> Option<Grab> {
    let (sender, jpegs) = watch::channel(None);
    let stop = Arc::new(AtomicBool::new(false));
    let (udid, halt) = (device.as_str().to_owned(), stop.clone());
    std::thread::Builder::new()
        .name("simulator-frames".into())
        .spawn(move || run(&udid, &halt, &sender))
        .ok()?;
    Some(Grab { jpegs, stop })
}

/// The device's main screen surface, retained (+1): released with
/// `CFRelease`.
fn surface(dev: &str, udid: &str) -> Option<Surface> {
    // SAFETY: pairs with the pop below, on this thread; the objects looked
    // up are autoreleased into it, the surface kept is retained first.
    let pool = unsafe { objc_autoreleasePoolPush() };
    let ports = items(send0(send0(device(dev, udid), c"io"), c"ioPorts"));
    let found = ports.into_iter().find_map(|port| {
        let descriptor = send0(port, c"descriptor");
        if !responds(descriptor, c"framebufferSurface") {
            return None;
        }
        let surface = send0(descriptor, c"framebufferSurface");
        (!surface.is_null()).then(|| {
            // SAFETY: an IOSurfaceRef, a CoreFoundation object.
            unsafe { CFRetain(surface) };
            surface
        })
    });
    // SAFETY: pops the pool pushed above.
    unsafe { objc_autoreleasePoolPop(pool) };
    found
}

/// The surface as a half-size JPEG, with the seed it was read at; `None`
/// for a format not read here.
fn encode(surface: Surface) -> Option<(u32, Vec<u8>)> {
    // SAFETY: a retained IOSurfaceRef.
    if unsafe { IOSurfaceGetPixelFormat(surface) } != BGRA {
        return None;
    }
    let mut seed = 0;
    // SAFETY: a read-only lock, paired with the unlock below; the slice
    // covers no more than the surface's allocation from its base address
    // and is read only while it is locked.
    let half = unsafe {
        if IOSurfaceLock(surface, READ_ONLY, &mut seed) != 0 {
            return None;
        }
        let base = IOSurfaceGetBaseAddress(surface);
        let row = IOSurfaceGetBytesPerRow(surface);
        let (width, height) = (IOSurfaceGetWidth(surface), IOSurfaceGetHeight(surface));
        let size = IOSurfaceGetAllocSize(surface);
        let half = (!base.is_null()).then(|| {
            let len = row.checked_mul(height)?.min(size);
            let pixels = std::slice::from_raw_parts(base.cast::<u8>(), len);
            half_rgb(pixels, width, height, row)
        });
        IOSurfaceUnlock(surface, READ_ONLY, std::ptr::null_mut());
        half.flatten()
    };
    let (rgb, width, height) = half?;
    Some((seed, jpeg(&rgb, width, height)?))
}

fn run(udid: &str, stop: &AtomicBool, sender: &Latest) {
    let dev = developer_dir();
    load_frameworks(&dev);
    let mut held: Option<Surface> = None;
    let mut looked: Option<Instant> = None;
    let mut seen: Option<u32> = None;
    while !stop.load(Ordering::Relaxed) && !sender.is_closed() {
        if looked.is_none_or(|at| at.elapsed() >= LOOK_AGAIN) {
            looked = Some(Instant::now());
            let Some(found) = surface(&dev, udid) else {
                // Shut down, or no such surface in this Xcode.
                break;
            };
            if held == Some(found) {
                // SAFETY: the extra retain `surface` took.
                unsafe { CFRelease(found) };
            } else {
                if let Some(old) = held.replace(found) {
                    // SAFETY: the retain taken when it was found.
                    unsafe { CFRelease(old) };
                }
                seen = None;
            }
        }
        let Some(surface) = held else { break };
        // SAFETY: a retained IOSurfaceRef.
        let seed = unsafe { IOSurfaceGetSeed(surface) };
        if seen != Some(seed) {
            let Some((read_at, jpeg)) = encode(surface) else {
                break;
            };
            seen = Some(read_at);
            sender.send_replace(Some(Arc::new(jpeg)));
        }
        std::thread::sleep(POLL);
    }
    if let Some(surface) = held {
        // SAFETY: the retain taken when it was found.
        unsafe { CFRelease(surface) };
    }
}
