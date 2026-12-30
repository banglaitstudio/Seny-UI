//! Seny UI: wallpaper, widgets and a taskbar for Windows.
#![windows_subsystem = "windows"]

mod app;
mod media;
mod shared;
mod shell;
mod sys;
mod tasks;
mod wall;
mod win;

use shared::{Msg, Shared};
use std::collections::HashSet;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::channel;
use std::sync::Arc;
use win::*;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for d in ["skins", "wallpapers", "fonts"] {
        let _ = std::fs::create_dir_all(data_dir().join(d));
    }
    match args.first().map(String::as_str) {
        Some("--install") => return shell::install(),
        Some("--uninstall") => return shell::uninstall(),
        Some("--restore") => return shell::restore_taskbar(),
        Some("--quit") => return tell(WM_SENY_QUIT),
        Some("--guard") => return shell::guard(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0)),
        _ => {}
    }
    let one = unsafe { CreateMutexW(None, true, w!("Local\\SenyUI")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // Already running: the shortcut opens the settings.
        return tell(WM_SENY_OPEN);
    }
    std::panic::set_hook(Box::new(|i| {
        log(&format!("crash: {i}"));
        // A background thread may fail alone; only the main one takes the bar with it.
        if std::thread::current().name() == Some("main") {
            shell::restore_taskbar();
        }
    }));
    // A crash last time may have left the Windows taskbar hidden.
    shell::restore_taskbar();
    guide();
    run();
    drop(one);
}

/// Finds the running copy and sends it a message; waits for it when quitting.
fn tell(m: u32) {
    unsafe {
        let mut h = None;
        while let Ok(n) = FindWindowExW(None, h, w!("SenyWindow"), w!("Seny UI")) {
            if n.is_invalid() {
                break;
            }
            let _ = PostMessageW(Some(n), m, WPARAM(0), LPARAM(0));
            if m == WM_SENY_OPEN {
                break;
            }
            h = Some(n);
        }
    }
    if m == WM_SENY_QUIT {
        for _ in 0..60 {
            let gone = unsafe {
                match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("Local\\SenyUI")) {
                    Ok(h) => {
                        let _ = CloseHandle(h);
                        false
                    }
                    Err(_) => true,
                }
            };
            if gone {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        shell::restore_taskbar();
    }
}

/// Puts the skin guide where people look for skins.
fn guide() {
    let to = data_dir().join("skins").join("Making skins.txt");
    if !to.exists() {
        let _ = std::fs::copy(exe_dir().join("docs").join("Making skins.txt"), to);
    }
}

fn run() {
    shared::clock();
    shell::com();
    init_class();
    if let Ok(exe) = std::env::current_exe() {
        // Restores the Windows taskbar even if this process is killed.
        let _ = std::process::Command::new(exe).arg("--guard").arg(std::process::id().to_string()).spawn();
    }
    let (tx, rx) = channel::<Msg>();
    let sh = Arc::new(Shared::new(tx));
    let (media, r1) = channel();
    let (volume, r2) = channel();
    let (control, r3) = channel();
    let (sky, r4) = channel();
    let (wall, r5) = channel();
    let (icons, r6) = channel::<String>();
    let tid = Arc::new(AtomicU32::new(0));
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
    go("weather", Box::new(move || sys::weather(s, r4)));
    let (s, t) = (sh.clone(), tid.clone());
    go("wallpaper", Box::new(move || wall::run(s, r5, t)));
    let s = sh.clone();
    go("stats", Box::new(move || sys::stats(s)));
    let s = sh.clone();
    go("spectrum", Box::new(move || sys::spectrum(s)));
    let s = sh.clone();
    go(
        "icons",
        Box::new(move || {
            shell::com();
            let mut seen = HashSet::new();
            while let Ok(k) = r6.recv() {
                if seen.insert(k.clone()) {
                    let (n, p) = tasks::look_up(&k);
                    s.send(Msg::App(k, n, p));
                }
            }
        }),
    );
    let root = message_window();
    let mut a = app::App::new(sh.clone(), rx, app::Links { media, volume, control, sky, wall, icons, wall_tid: tid }, root);
    unsafe {
        // Fine-grained timer where Windows has one, for even frame spacing.
        let timer = CreateWaitableTimerExW(None, None, 2, TIMER_ALL_ACCESS.0).or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0)).unwrap_or_default();
        let hs = [sh.wake.0, timer];
        let mut m = MSG::default();
        loop {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let Some(s) = a.tick() else { break };
            if s > 0.0005 {
                let due = -((s * 1e7) as i64);
                let _ = SetWaitableTimer(timer, &due, 0, None, None, false);
                MsgWaitForMultipleObjectsEx(Some(&hs), 1000, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
    // Lets the wallpaper thread take its windows down.
    std::thread::sleep(std::time::Duration::from_millis(250));
}
