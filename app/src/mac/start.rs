//! Starting up on a Mac: one copy only, background threads, the event loop.

use crate::shared::{self, Msg, Shared};
use crate::win::*;
use crate::{app, media, shell, sys, tasks, weather};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::mpsc::channel;
use std::sync::Arc;

define_class!(
    // SAFETY: a plain object that answers two questions of the application.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SenyDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        /// Opened again from Finder or Launchpad: show the settings.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _a: &NSApplication, _v: bool) -> bool {
            push(0, Ev::Hotkey);
            false
        }
        /// Logging out. There is no time for the loop any more.
        #[unsafe(method(applicationWillTerminate:))]
        fn ending(&self, _n: &NSNotification) {
            shell::restore_taskbar();
        }
    }
);

static RUNNING: AtomicBool = AtomicBool::new(false);

/// Puts an empty event in the queue, which ends the wait of the main loop.
pub fn knock() {
    if !RUNNING.load(std::sync::atomic::Ordering::Acquire) {
        return;
    }
    autoreleasepool(|_| {
        let e = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::ApplicationDefined, NSPoint::new(0.0, 0.0), NSEventModifierFlags(0), 0.0, 0, None, 7, 0, 0,
        );
        if let Some(e) = e {
            // SAFETY: the shared application exists by now, and Apple allows
            // posting events from any thread.
            unsafe {
                let a: *mut NSApplication = msg_send![objc2::class!(NSApplication), sharedApplication];
                let _: () = msg_send![a, postEvent: &*e, atStart: false];
            }
        }
    });
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for d in ["skins", "wallpapers", "fonts"] {
        let _ = std::fs::create_dir_all(data_dir().join(d));
    }
    match args.first().map(String::as_str) {
        Some("--restore") => return shell::restore_taskbar(),
        Some("--uninstall") => return shell::uninstall(),
        Some("--guard") => return shell::guard(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0)),
        _ => {}
    }
    // Held until we end; a second copy steps back.
    let Ok(lock) = std::fs::File::create(data_dir().join(".running")) else { return };
    if lock.try_lock().is_err() {
        return;
    }
    std::panic::set_hook(Box::new(|i| {
        log(&format!("crash: {i}"));
        eprintln!("crash: {i}");
        // A background thread may fail alone; only the main one takes the bar with it.
        if std::thread::current().name() == Some("main") {
            shell::restore_taskbar();
        }
    }));
    guide();
    run(args.first().is_some_and(|a| a == "--rehearse"));
    drop(lock);
}

/// Puts the skin guide where people look for skins.
fn guide() {
    let to = data_dir().join("skins").join("Making skins.txt");
    if !to.exists() {
        let _ = std::fs::copy(exe_dir().join("docs").join("Making skins.txt"), to);
    }
}

fn run(rehearse: bool) {
    shared::clock();
    let mtm = mtm();
    let ns = NSApplication::sharedApplication(mtm);
    // No Dock icon and no menus of our own; the star in the menu bar is the way in.
    ns.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let d: Retained<Delegate> = {
        let d = Delegate::alloc(mtm).set_ivars(());
        // SAFETY: the initialiser of NSObject.
        unsafe { msg_send![super(d), init] }
    };
    ns.setDelegate(Some(ProtocolObject::from_ref(&*d)));
    ns.finishLaunching();
    RUNNING.store(true, std::sync::atomic::Ordering::Release);
    // Without this macOS slows our clock down as soon as another app is in front.
    let _awake = NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, ns_string!("Clock, lyrics and wallpaper"));
    if let Ok(exe) = std::env::current_exe() {
        // Brings the Dock back even if this process is killed.
        let _ = std::process::Command::new(exe).arg("--guard").arg(std::process::id().to_string()).spawn();
    }
    let (tx, rx) = channel::<Msg>();
    let sh = Arc::new(Shared::new(tx));
    let (media, r1) = channel();
    let (volume, r2) = channel();
    let (control, r3) = channel();
    let (sky, r4) = channel();
    let (wall, _r5) = channel();
    let (icons, r6) = channel::<String>();
    let go = |n: &str, f: Box<dyn FnOnce() + Send>| {
        let _ = std::thread::Builder::new().name(n.into()).spawn(f);
    };
    let s = sh.clone();
    go("media", Box::new(move || media::run(s, r1)));
    let s = sh.clone();
    go("volume", Box::new(move || sys::volume(s, r2)));
    let (s, i) = (sh.clone(), icons.clone());
    go("control", Box::new(move || sys::control(s, r3, i)));
    let s = sh.clone();
    go("weather", Box::new(move || weather::weather(s, r4)));
    let s = sh.clone();
    go("stats", Box::new(move || sys::stats(s)));
    let s = sh.clone();
    go("spectrum", Box::new(move || crate::tap::spectrum(s)));
    let s = sh.clone();
    go(
        "icons",
        Box::new(move || {
            let mut seen = HashSet::new();
            while let Ok(k) = r6.recv() {
                if seen.insert(k.clone()) {
                    let (n, p) = autoreleasepool(|_| tasks::look_up(&k));
                    s.send(Msg::App(k, n, p));
                }
            }
        }),
    );
    let mut a = app::App::new(sh.clone(), rx, app::Links { media, volume, control, sky, wall, icons, wall_tid: Arc::new(AtomicU32::new(0)) }, HWND(0));
    let mut rehearsal = rehearse.then(crate::app::Rehearsal::default);
    let (mut screens, mut look) = (format!("{:?}", monitors()), shared::clock() + 2.0);
    loop {
        let going = autoreleasepool(|_| {
            sh.wake.answered();
            let Some(s) = a.tick() else { return false };
            if let Some(r) = &mut rehearsal {
                a.rehearse(r);
            }
            if shared::clock() > look {
                look = shared::clock() + 2.0;
                let now = format!("{:?}", monitors());
                if now != screens {
                    screens = now;
                    push(0, Ev::Display);
                }
            }
            // Wait for the first event, then take the rest without waiting.
            let mut until = NSDate::dateWithTimeIntervalSinceNow(s.max(0.001));
            // SAFETY: a constant string of the framework.
            while let Some(e) = ns.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), unsafe { NSDefaultRunLoopMode }, true) {
                ns.sendEvent(&e);
                until = NSDate::distantPast();
            }
            true
        });
        if !going {
            break;
        }
    }
    if let Some(r) = rehearsal {
        std::process::exit(r.report());
    }
}
