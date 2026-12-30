//! The Dock, the menu bar icon, opening things, starting at login.

use crate::win::*;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, AnyThread, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::*;
use seny_core::config::Edge;
use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

// ---- the Dock ----

/// What the Dock was set to before we hid it, so it can be put back exactly.
fn marker() -> PathBuf {
    data_dir().join("dock-hidden")
}

const DOCK: [(&str, &str); 2] = [("autohide", "-bool"), ("autohide-delay", "-float")];

/// Tucks the Dock away for as long as our bar is there. The Dock cannot be
/// switched off, so it hides and waits very long before it comes up.
pub fn hide_taskbar() {
    if marker().exists() {
        return;
    }
    let was: Vec<String> = DOCK.iter().map(|(k, _)| format!("{k}={}", run("/usr/bin/defaults", &["read", "com.apple.dock", k]).unwrap_or_default())).collect();
    if let Err(e) = std::fs::write(marker(), was.join("\n")) {
        // Without the note we could not undo it, so leave the Dock alone.
        return log(&format!("dock: {e}"));
    }
    run("/usr/bin/defaults", &["write", "com.apple.dock", "autohide", "-bool", "true"]);
    run("/usr/bin/defaults", &["write", "com.apple.dock", "autohide-delay", "-float", "1000"]);
    run("/usr/bin/killall", &["Dock"]);
}

pub fn keep_hidden() {}

pub fn restore_taskbar() {
    // Moving the note away first makes sure only one of us does this.
    let took = data_dir().join(format!("dock-restoring-{}", std::process::id()));
    if std::fs::rename(marker(), &took).is_err() {
        return;
    }
    let was = std::fs::read_to_string(&took).unwrap_or_default();
    for (k, kind) in DOCK {
        let v = was.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or_default();
        if v.is_empty() {
            run("/usr/bin/defaults", &["delete", "com.apple.dock", k]);
        } else {
            let v = if kind == "-bool" { if v == "1" { "true" } else { "false" } } else { v };
            run("/usr/bin/defaults", &["write", "com.apple.dock", k, kind, v]);
        }
    }
    run("/usr/bin/killall", &["Dock"]);
    let _ = std::fs::remove_file(&took);
}

/// Waits for the program to end, however that happens, and brings the Dock back.
pub fn guard(pid: u32) {
    // SAFETY: asks for the parent only. It changes once the parent is gone.
    while unsafe { libc::getppid() } as u32 == pid {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    restore_taskbar();
}

pub fn reserve(_h: HWND, _m: &Mon, _e: Edge, _px: i32, _first: bool) {}
pub fn unreserve(_h: HWND) {}
pub fn desktop_host() -> Option<HWND> {
    None
}

// ---- menu bar icon ----

define_class!(
    // SAFETY: a plain object that receives clicks on the menu bar icon.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SenyStar"]
    struct Star;

    impl Star {
        #[unsafe(method(clicked:))]
        fn clicked(&self, _s: Option<&AnyObject>) {
            let right = NSApplication::sharedApplication(mtm()).currentEvent().is_some_and(|e| {
                e.r#type() == NSEventType::RightMouseUp || e.modifierFlags().contains(NSEventModifierFlags::Control)
            });
            push(0, Ev::Tray(if right { WM_RBUTTONUP } else { WM_LBUTTONUP }));
        }
    }
);

thread_local! {
    static ITEM: RefCell<Option<(Retained<NSStatusItem>, Retained<Star>)>> = const { RefCell::new(None) };
}

/// The star stays in the menu bar all the time; people look for it there.
pub fn tray_icon(_h: HWND, _on: bool) {
    ITEM.with(|i| {
        let mut i = i.borrow_mut();
        if i.is_some() {
            return;
        }
        let m = mtm();
        let it = NSStatusBar::systemStatusBar().statusItemWithLength(-2.0);
        let star = Star::alloc(m).set_ivars(());
        // SAFETY: the initialiser of NSObject.
        let star: Retained<Star> = unsafe { msg_send![super(star), init] };
        if let Some(b) = it.button(m) {
            let img = NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(&exe_dir().join("star.pdf").to_string_lossy()));
            match img {
                Some(p) => {
                    p.setSize(NSSize::new(20.0, 15.6));
                    // Black in a light menu bar, white in a dark one.
                    p.setTemplate(true);
                    b.setImage(Some(&p));
                }
                None => b.setTitle(ns_string!("Seny")),
            }
            b.setToolTip(Some(ns_string!("Seny UI")));
            // SAFETY: the target lives as long as the item; the method exists.
            unsafe {
                b.setTarget(Some(&star));
                b.setAction(Some(sel!(clicked:)));
            }
            b.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        }
        *i = Some((it, star));
    });
}

// ---- Control Option S ----

mod carbon {
    use std::ffi::c_void;
    #[repr(C)]
    pub struct Spec {
        pub class: u32,
        pub kind: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Id {
        pub sign: u32,
        pub id: u32,
    }
    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        pub fn GetApplicationEventTarget() -> *mut c_void;
        pub fn InstallEventHandler(t: *mut c_void, h: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32, n: usize, s: *const Spec, d: *mut c_void, o: *mut *mut c_void) -> i32;
        pub fn RegisterEventHotKey(key: u32, mods: u32, id: Id, t: *mut c_void, opt: u32, o: *mut *mut c_void) -> i32;
    }
    pub extern "C" fn pressed(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
        crate::win::push(0, crate::win::Ev::Hotkey);
        0
    }
}

/// A way in even when the bar is off or hidden.
pub fn register(_root: HWND) {
    let spec = carbon::Spec { class: u32::from_be_bytes(*b"keyb"), kind: 5 };
    let (mut a, mut b) = (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: plain values, and a handler that lives as long as the program.
    let r = unsafe {
        let t = carbon::GetApplicationEventTarget();
        carbon::InstallEventHandler(t, carbon::pressed, 1, &spec, std::ptr::null_mut(), &mut a);
        // The S key with Control and Option.
        carbon::RegisterEventHotKey(1, 0x1000 | 0x0800, carbon::Id { sign: u32::from_be_bytes(*b"Seny"), id: 1 }, t, 0, &mut b)
    };
    if r != 0 {
        log(&format!("shortcut: {r}"));
    }
}

// ---- opening things ----

/// Opens a file, folder, link or one of the names the shared code uses.
pub fn open(what: &str) {
    let pane = |p: &str| vec![format!("x-apple.systempreferences:{p}")];
    let args: Vec<String> = match what {
        "ms-settings:" => vec!["-b".into(), "com.apple.systempreferences".into()],
        "ms-settings:network-wifi" | "ms-availablenetworks:" => pane("com.apple.wifi-settings-extension"),
        "ms-settings:network" => pane("com.apple.Network-Settings.extension"),
        "ms-settings:sound" => pane("com.apple.Sound-Settings.extension"),
        "taskmgr" => vec!["-b".into(), "com.apple.ActivityMonitor".into()],
        "spotify:" => vec!["-b".into(), if installed("com.spotify.client") { "com.spotify.client" } else { "com.apple.Music" }.into()],
        w if w.starts_with("ms-settings:") => pane(""),
        w if w.ends_with(".toml") => vec!["-t".into(), w.into()],
        w => vec![w.into()],
    };
    spawn("/usr/bin/open", &args);
}

fn spawn(cmd: &str, args: &[String]) {
    match Command::new(cmd).args(args).spawn() {
        // Collected later, so no finished process stays in the list.
        Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
        Err(e) => log(&format!("{cmd} {args:?}: {e}")),
    }
}

pub fn installed(id: &str) -> bool {
    NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id)).is_some()
}

pub fn start() {
    // Launchpad became Apps in macOS 26.
    let v = ["/System/Applications/Apps.app", "/System/Applications/Launchpad.app"];
    let p = v.iter().find(|p| std::path::Path::new(p).exists()).unwrap_or(&"/Applications");
    spawn("/usr/bin/open", &[p.to_string()]);
}

pub fn overview() {
    spawn("/usr/bin/open", &["-b".into(), "com.apple.exposelauncher".into()]);
}

pub fn show_desktop() {
    spawn("/System/Applications/Mission Control.app/Contents/MacOS/Mission Control", &["1".into()]);
}

pub fn clock() {
    spawn("/usr/bin/open", &["-b".into(), "com.apple.iCal".into()]);
}

/// Spotlight answers to Command and Space only, and macOS wants to be asked
/// before a program may press keys.
pub fn search() {
    use objc2_core_graphics::*;
    if !CGPreflightPostEventAccess() {
        CGRequestPostEventAccess();
        return;
    }
    let src = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
    for down in [true, false] {
        if let Some(e) = CGEvent::new_keyboard_event(src.as_deref(), 49, down) {
            CGEvent::set_flags(Some(&e), CGEventFlags::MaskCommand);
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
        }
    }
}

// ---- starting at login ----

fn agent() -> PathBuf {
    home().join("Library/LaunchAgents/com.banglaitstudio.seny.plist")
}

pub fn startup(on: bool) {
    if !on {
        let _ = std::fs::remove_file(agent());
        return;
    }
    let Some(b) = bundle() else { return };
    // Still on the disk image, or run from a copy macOS made to be careful.
    if b.starts_with("/Volumes") || b.to_string_lossy().contains("/AppTranslocation/") {
        return log("login item: move Seny UI into Applications first");
    }
    let p = b.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
    let t = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\n<key>Label</key><string>com.banglaitstudio.seny</string>\n<key>ProgramArguments</key><array><string>/usr/bin/open</string><string>{p}</string></array>\n<key>RunAtLoad</key><true/>\n</dict></plist>\n"
    );
    let _ = std::fs::create_dir_all(agent().parent().unwrap_or(&home()));
    if let Err(e) = std::fs::write(agent(), t) {
        log(&format!("login item: {e}"));
    }
}

/// Undoes what we changed outside our own folder.
pub fn uninstall() {
    restore_taskbar();
    startup(false);
}

// ---- pictures and files ----

/// The picture macOS itself shows.
pub fn desktop_picture() -> Option<PathBuf> {
    let s = NSScreen::screens(mtm()).iter().next()?;
    let p = PathBuf::from(NSWorkspace::sharedWorkspace().desktopImageURLForScreen(&s)?.path()?.to_string());
    p.is_file().then_some(p)
}

/// Asks for files. Runs on the main thread and waits for the answer.
pub fn pick(title: &str, _label: &str, pattern: &str) -> Vec<PathBuf> {
    let m = mtm();
    let p = NSOpenPanel::openPanel(m);
    p.setMessage(Some(&NSString::from_str(title)));
    p.setAllowsMultipleSelection(true);
    p.setCanChooseDirectories(false);
    let ext: Vec<Retained<NSString>> = pattern.split(';').filter_map(|e| e.strip_prefix("*.")).map(NSString::from_str).collect();
    #[allow(deprecated)]
    p.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&ext)));
    // Over our own panel, which stays open behind it.
    p.setLevel(102);
    #[allow(deprecated)]
    NSApplication::sharedApplication(m).activateIgnoringOtherApps(true);
    if p.runModal() != NSModalResponseOK {
        return vec![];
    }
    p.URLs().iter().filter_map(|u| u.path()).map(|p| PathBuf::from(p.to_string())).collect()
}
