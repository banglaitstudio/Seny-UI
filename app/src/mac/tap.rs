//! Listens to what the Mac plays, for widgets with a spectrum. macOS allows
//! this from 14.2 on and asks the person first. Nothing is recorded or kept.

use crate::shared::Shared;
use crate::sound::Analyser;
use crate::sys::{read, read_text, speaker, symbol};
use crate::win::log;
use objc2::rc::{autoreleasepool, Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::msg_send;
use objc2_foundation::*;
use seny_core::data::BANDS;
use std::ffi::c_void;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[repr(C)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *const f32,
}
#[repr(C)]
struct Buffers {
    count: u32,
    first: [Buffer; 1],
}
type Proc = extern "C" fn(u32, *const c_void, *const Buffers, *const c_void, *mut c_void, *const c_void, *mut c_void) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioHardwareCreateAggregateDevice(d: *const c_void, out: *mut u32) -> i32;
    fn AudioHardwareDestroyAggregateDevice(id: u32) -> i32;
    fn AudioDeviceCreateIOProcID(id: u32, p: Proc, d: *mut c_void, out: *mut *mut c_void) -> i32;
    fn AudioDeviceDestroyIOProcID(id: u32, p: *mut c_void) -> i32;
    fn AudioDeviceStart(id: u32, p: *mut c_void) -> i32;
    fn AudioDeviceStop(id: u32, p: *mut c_void) -> i32;
}

pub fn spectrum(sh: Arc<Shared>) {
    let mut wait = 5;
    while !sh.quit.load(Ordering::Relaxed) {
        if !sh.audio.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        if let Err(e) = autoreleasepool(|_| listen(&sh)) {
            log(&format!("spectrum: {e}"));
            // Asking again and again would not change the answer.
            wait = (wait * 4).min(3600);
            let until = Instant::now() + Duration::from_secs(wait);
            while Instant::now() < until && !sh.quit.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        sh.edit(|l| (l.bands, l.level) = ([0.0; BANDS], 0.0));
    }
}

/// Called by Core Audio with fresh sound. Must never wait for anything.
extern "C" fn heard(_: u32, _: *const c_void, b: *const Buffers, _: *const c_void, _: *mut c_void, _: *const c_void, me: *mut c_void) -> i32 {
    // SAFETY: Core Audio passes valid buffers of 32 bit floats, and the queue
    // lives until this procedure has been stopped and removed.
    unsafe {
        let q = &*(me as *const Mutex<Vec<f32>>);
        if b.is_null() || (*b).count == 0 {
            return 0;
        }
        // A headset puts its microphone in front; the tap always comes last.
        let f = &*(*b).first.as_ptr().add((*b).count as usize - 1);
        let ch = f.channels.max(1) as usize;
        if f.data.is_null() {
            return 0;
        }
        let s = std::slice::from_raw_parts(f.data, f.bytes as usize / 4);
        if let Ok(mut q) = q.try_lock() {
            if q.len() < 48_000 {
                q.extend(s.chunks_exact(ch).map(|c| c.iter().sum::<f32>() / ch as f32));
            }
        }
    }
    0
}

struct Tap(u32, *mut c_void);
impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: OSStatus AudioHardwareDestroyProcessTap(AudioObjectID).
        unsafe { std::mem::transmute::<*mut c_void, extern "C" fn(u32) -> i32>(self.1)(self.0) };
    }
}
struct Device(u32);
impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: a device we created.
        unsafe { AudioHardwareDestroyAggregateDevice(self.0) };
    }
}
struct Running(u32, *mut c_void);
impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: as above. After this the procedure is never called again.
        unsafe {
            AudioDeviceStop(self.0, self.1);
            AudioDeviceDestroyIOProcID(self.0, self.1);
        }
    }
}

fn ok(what: &str, r: i32) -> Result<(), String> {
    if r == 0 { Ok(()) } else { Err(format!("{what}: {r}")) }
}

fn dict(v: &[(&str, &AnyObject)]) -> Retained<NSDictionary<NSString, AnyObject>> {
    let k: Vec<Retained<NSString>> = v.iter().map(|x| NSString::from_str(x.0)).collect();
    let k: Vec<&NSString> = k.iter().map(|k| &**k).collect();
    let o: Vec<&AnyObject> = v.iter().map(|x| x.1).collect();
    NSDictionary::from_slices(&k, &o)
}

fn listen(sh: &Shared) -> Result<(), String> {
    const LIB: &std::ffi::CStr = c"/System/Library/Frameworks/CoreAudio.framework/CoreAudio";
    let (Some(make), Some(unmake), Some(cls)) = (symbol(LIB, c"AudioHardwareCreateProcessTap"), symbol(LIB, c"AudioHardwareDestroyProcessTap"), AnyClass::get(c"CATapDescription")) else {
        return Err("needs macOS 14.2 or newer".into());
    };
    let dev = speaker().ok_or("no speaker")?;
    let uid = NSString::from_str(&read_text(dev, b"uid ").ok_or("the speaker has no name")?);
    let none = NSArray::<NSNumber>::new();
    // SAFETY: the documented initialiser and properties of CATapDescription.
    let (desc, id) = unsafe {
        let a: Allocated<NSObject> = msg_send![cls, alloc];
        let d: Retained<NSObject> = msg_send![a, initStereoGlobalTapButExcludeProcesses: &*none];
        let _: () = msg_send![&d, setPrivate: true];
        let u: Retained<NSUUID> = msg_send![&d, UUID];
        (d, u.UUIDString())
    };
    let mut tap = 0u32;
    // SAFETY: OSStatus AudioHardwareCreateProcessTap(CATapDescription *, AudioObjectID *).
    ok("tap", unsafe { std::mem::transmute::<*mut c_void, extern "C" fn(*const NSObject, *mut u32) -> i32>(make)(&*desc, &mut tap) })?;
    let _tap = Tap(tap, unmake);
    let (yes, no) = (NSNumber::new_bool(true), NSNumber::new_bool(false));
    let sub = dict(&[("uid", &uid)]);
    let part = dict(&[("uid", &id), ("drift", &yes)]);
    let (subs, parts) = (NSArray::from_slice(&[&*sub]), NSArray::from_slice(&[&*part]));
    let name = NSUUID::UUID().UUIDString();
    let all = dict(&[
        ("name", ns_string!("Seny UI")), ("uid", &name), ("master", &uid), ("private", &yes), ("stacked", &no),
        ("tapautostart", &yes), ("subdevices", &subs), ("taps", &parts),
    ]);
    let mut ag = 0u32;
    // SAFETY: a dictionary with the documented keys; NSDictionary is a CFDictionary.
    ok("device", unsafe { AudioHardwareCreateAggregateDevice(&*all as *const _ as _, &mut ag) })?;
    let _dev = Device(ag);
    let hz = read::<f64>(ag, b"nsrt", b"glob").filter(|h| *h > 0.0).unwrap_or(48_000.0);
    let q: Box<Mutex<Vec<f32>>> = Box::default();
    let mut p = std::ptr::null_mut();
    // SAFETY: the queue outlives `_run`, which is dropped before it.
    ok("listener", unsafe { AudioDeviceCreateIOProcID(ag, heard, &*q as *const _ as _, &mut p) })?;
    let run = Running(ag, p);
    ok("start", unsafe { AudioDeviceStart(ag, p) })?;
    let mut an = Analyser::new(hz as f32);
    let mut check = Instant::now();
    while sh.audio.load(Ordering::Relaxed) && !sh.quit.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(16));
        if check.elapsed().as_secs() >= 2 {
            check = Instant::now();
            // Headphones plugged in: start over on the new device.
            if speaker() != Some(dev) {
                break;
            }
        }
        let new = q.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        an.push(new.into_iter());
        an.publish(sh);
    }
    drop(run);
    Ok(())
}
