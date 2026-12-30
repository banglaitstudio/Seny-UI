//! Processor, memory, network, sound, brightness and Wi-Fi on a Mac.

use crate::shared::*;
use crate::tasks;
use objc2::rc::autoreleasepool;
use seny_core::bar::Status;
use seny_core::quick::Proc;
use std::ffi::{c_char, c_void};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn ask(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

const GB: f64 = 1_073_741_824.0;

/// Once a second: numbers for the system widgets.
pub fn stats(sh: Arc<Shared>) {
    use sysinfo::*;
    let mut y = System::new();
    let mut nets = Networks::new_with_refreshed_list();
    let mut disks = Disks::new_with_refreshed_list();
    let mut at = Instant::now();
    let mut s = Stats { battery: -1.0, ..Default::default() };
    let mut n = 0u32;
    while !sh.quit.load(Ordering::Relaxed) {
        y.refresh_cpu_usage();
        y.refresh_memory();
        if n > 0 {
            s.cpu = s.cpu * 0.4 + (y.global_cpu_usage() as f64 / 100.0).clamp(0.0, 1.0) * 0.6;
        }
        (s.ram_total, s.ram_used) = (y.total_memory() as f64 / GB, y.used_memory() as f64 / GB);
        s.ram = if s.ram_total > 0.0 { s.ram_used / s.ram_total } else { 0.0 };
        nets.refresh(true);
        let secs = at.elapsed().as_secs_f64().max(0.1);
        at = Instant::now();
        // Only real adapters; a VPN would count everything twice.
        let (i, o) = nets.iter().filter(|(k, _)| k.starts_with("en")).fold((0, 0), |a, (_, d)| (a.0 + d.received(), a.1 + d.transmitted()));
        if n > 0 {
            (s.down, s.up) = (s.down * 0.3 + i as f64 / secs * 0.7, s.up * 0.3 + o as f64 / secs * 0.7);
        }
        s.uptime = System::uptime() as f64;
        if n % 30 == 0 {
            disks.refresh(true);
            if let Some(d) = disks.iter().find(|d| d.mount_point() == std::path::Path::new("/")) {
                let (t, f) = (d.total_space() as f64, d.available_space() as f64);
                (s.disk, s.disk_free) = (if t > 0.0 { 1.0 - f / t } else { 0.0 }, f / GB);
            }
        }
        if n % 10 == 0 {
            (s.battery, s.charging) = battery(&ask("/usr/bin/pmset", &["-g", "batt"]));
        }
        n = n.wrapping_add(1);
        sh.edit(|l| {
            l.stats = s.clone();
            l.stats_gen += 1;
        });
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Reads "-InternalBattery-0 (id=1) 87%; charging; 1:02 remaining". A Mac
/// without a battery gives a level below zero.
pub fn battery(t: &str) -> (f64, bool) {
    let level = t.lines().find(|l| l.contains("InternalBattery")).and_then(|l| l.split('%').next()).and_then(|l| l.rsplit(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse::<f64>().ok());
    (level.map_or(-1.0, |v| (v / 100.0).clamp(0.0, 1.0)), t.contains("'AC Power'"))
}

// ---- sound ----

#[repr(C)]
pub struct Address {
    pub what: u32,
    pub scope: u32,
    pub element: u32,
}

pub const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    pub fn AudioObjectGetPropertyData(id: u32, a: *const Address, qs: u32, q: *const c_void, size: *mut u32, out: *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(id: u32, a: *const Address, qs: u32, q: *const c_void, size: u32, data: *const c_void) -> i32;
}

/// One plain number of an audio device.
pub fn read<T: Copy + Default>(id: u32, what: &[u8; 4], scope: &[u8; 4]) -> Option<T> {
    let mut v = T::default();
    let mut n = size_of::<T>() as u32;
    let a = Address { what: code(what), scope: code(scope), element: 0 };
    // SAFETY: room for exactly one T, and its size is passed along.
    (unsafe { AudioObjectGetPropertyData(id, &a, 0, std::ptr::null(), &mut n, &mut v as *mut T as _) } == 0).then_some(v)
}

fn write<T: Copy>(id: u32, what: &[u8; 4], v: T) -> bool {
    let a = Address { what: code(what), scope: code(b"outp"), element: 0 };
    // SAFETY: as above.
    unsafe { AudioObjectSetPropertyData(id, &a, 0, std::ptr::null(), size_of::<T>() as u32, &v as *const T as _) == 0 }
}

/// A text property. The caller owns what Core Audio hands out.
pub fn read_text(id: u32, what: &[u8; 4]) -> Option<String> {
    use objc2_core_foundation::{CFRetained, CFString};
    let p: *mut CFString = read::<usize>(id, what, b"glob")? as _;
    // SAFETY: a string with a reference that is ours to release.
    Some(unsafe { CFRetained::from_raw(std::ptr::NonNull::new(p)?) }.to_string())
}

pub fn speaker() -> Option<u32> {
    read::<u32>(1, b"dOut", b"glob").filter(|d| *d != 0)
}

/// Volume, fast enough to follow a slider.
pub fn volume(sh: Arc<Shared>, rx: Receiver<Vol>) {
    loop {
        let first = match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(_) => return,
        };
        let mut cmds: Vec<Vol> = first.into_iter().chain(rx.try_iter()).collect();
        // While dragging only the last position counts.
        if let Some(i) = cmds.iter().rposition(|c| matches!(c, Vol::Set(_))) {
            let keep = cmds[i].clone();
            cmds.retain(|c| !matches!(c, Vol::Set(_)));
            cmds.push(keep);
        }
        let Some(d) = speaker() else { continue };
        let level = || read::<f32>(d, b"vmvc", b"outp");
        for c in cmds {
            match c {
                Vol::Set(v) => {
                    if v > 0.0 {
                        write(d, b"mute", 0u32);
                    }
                    write(d, b"vmvc", v.clamp(0.0, 1.0));
                }
                Vol::Nudge(n) => {
                    if let Some(v) = level() {
                        write(d, b"vmvc", (v + n).clamp(0.0, 1.0));
                    }
                }
                Vol::Mute => {
                    write(d, b"mute", (read::<u32>(d, b"mute", b"outp").unwrap_or(0) == 0) as u32);
                }
                Vol::App(..) => {}
            }
        }
        // A television has no volume of its own.
        let v = level().map_or(1.0, |v| (v as f64 * 100.0).round() / 100.0);
        let m = read::<u32>(d, b"mute", b"outp").unwrap_or(0) != 0;
        let same = {
            let l = sh.live.lock().unwrap_or_else(|e| e.into_inner());
            l.volume == v && l.muted == m
        };
        if !same {
            sh.edit(|l| (l.volume, l.muted) = (v, m));
        }
    }
}

// ---- brightness ----

pub fn symbol(lib: &std::ffi::CStr, name: &std::ffi::CStr) -> Option<*mut c_void> {
    // SAFETY: a system library, which stays loaded.
    let p = unsafe {
        let h = libc::dlopen(lib.as_ptr(), libc::RTLD_LAZY);
        if h.is_null() {
            return None;
        }
        libc::dlsym(h, name.as_ptr() as *const c_char)
    };
    (!p.is_null()).then_some(p)
}

const DISPLAY: &std::ffi::CStr = c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices";

fn brightness() -> Option<f32> {
    let f = symbol(DISPLAY, c"DisplayServicesGetBrightness")?;
    let mut v = 0f32;
    // SAFETY: int DisplayServicesGetBrightness(CGDirectDisplayID, float *).
    let r = unsafe { std::mem::transmute::<*mut c_void, extern "C" fn(u32, *mut f32) -> i32>(f)(objc2_core_graphics::CGMainDisplayID(), &mut v) };
    (r == 0).then_some(v)
}

fn set_brightness(b: f32) {
    if let Some(f) = symbol(DISPLAY, c"DisplayServicesSetBrightness") {
        // SAFETY: int DisplayServicesSetBrightness(CGDirectDisplayID, float).
        unsafe { std::mem::transmute::<*mut c_void, extern "C" fn(u32, f32) -> i32>(f)(objc2_core_graphics::CGMainDisplayID(), b.clamp(0.02, 1.0)) };
    }
}

// ---- network ----

/// The adapter named Wi-Fi, for example en0.
pub fn wifi_port(t: &str) -> Option<String> {
    let i = t.find("Hardware Port: Wi-Fi")?;
    t[i..].lines().find_map(|l| l.strip_prefix("Device: ")).map(|d| d.trim().to_string())
}

/// The adapter that leads to the internet.
fn way_out() -> Option<String> {
    ask("/sbin/route", &["-n", "get", "default"]).lines().find_map(|l| l.trim().strip_prefix("interface: ").map(String::from))
}

/// Everything slower: Wi-Fi, brightness, background programs.
pub fn control(sh: Arc<Shared>, rx: Receiver<Ctl>, icons: Sender<String>) {
    let port = wifi_port(&ask("/usr/sbin/networksetup", &["-listallhardwareports"]));
    let mut wifi_on = false;
    let mut first = true;
    let mut last_full = Instant::now();
    let mut y = sysinfo::System::new();
    loop {
        let open = sh.quick_open.load(Ordering::Relaxed);
        let mut full = first;
        match rx.recv_timeout(Duration::from_millis(if first { 1 } else if open { 1500 } else { 5000 })) {
            Ok(c) => {
                let mut v: Vec<Ctl> = std::iter::once(c).chain(rx.try_iter()).collect();
                if let Some(i) = v.iter().rposition(|c| matches!(c, Ctl::Brightness(_))) {
                    let keep = v[i].clone();
                    v.retain(|c| !matches!(c, Ctl::Brightness(_)));
                    v.push(keep);
                }
                for c in v {
                    full |= !matches!(c, Ctl::Brightness(_));
                    match c {
                        Ctl::Brightness(b) => {
                            sh.edit(|l| l.quick.brightness = Some(b));
                            set_brightness(b);
                        }
                        Ctl::Wifi(on) => {
                            if let Some(p) = &port {
                                ask("/usr/sbin/networksetup", &["-setairportpower", p, if on { "on" } else { "off" }]);
                            }
                        }
                        Ctl::End(pid) => autoreleasepool(|_| tasks::quit(pid)),
                        Ctl::Bluetooth(_) | Ctl::Connect(_) | Ctl::Refresh => {}
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => full |= open && last_full.elapsed().as_secs() >= 3,
            Err(_) => return,
        }
        first = false;
        if sh.quit.load(Ordering::Relaxed) {
            return;
        }
        let out = way_out();
        let over_wifi = out.is_some() && out == port;
        if full {
            last_full = Instant::now();
            wifi_on = port.as_ref().is_some_and(|p| ask("/usr/sbin/networksetup", &["-getairportpower", p]).trim_end().ends_with("On"));
        }
        let mut q = sh.live.lock().unwrap_or_else(|e| e.into_inner()).quick.clone();
        q.st = Status { wifi_on: wifi_on || over_wifi, signal: 100, wired: out.is_some() && !over_wifi, online: out.is_some() };
        q.has_wifi = port.is_some();
        // The network's name needs the location permission, which a taskbar
        // should not ask for.
        q.ssid = if over_wifi { "Connected".into() } else { String::new() };
        if full && open {
            q.brightness = brightness();
            q.speaker = speaker().and_then(|d| read_text(d, b"lnam")).unwrap_or_default();
            let v = autoreleasepool(|_| tasks::background());
            let ids: Vec<sysinfo::Pid> = v.iter().map(|p| sysinfo::Pid::from_u32(p.0)).collect();
            y.refresh_processes_specifics(sysinfo::ProcessesToUpdate::Some(&ids), true, sysinfo::ProcessRefreshKind::nothing().with_memory());
            q.procs = v
                .into_iter()
                .map(|(pid, exe)| {
                    let _ = icons.send(exe.clone());
                    let mb = y.process(sysinfo::Pid::from_u32(pid)).map_or(0.0, |p| p.memory() as f32 / 1_048_576.0);
                    Proc { pid, name: autoreleasepool(|_| tasks::describe(&exe)), exe, icon: None, mb }
                })
                .collect();
            q.procs.sort_by(|a, b| b.mb.total_cmp(&a.mb));
            q.procs.truncate(24);
        }
        sh.edit(|l| l.quick = q);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_words() {
        assert_eq!(battery("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=4653155)\t87%; discharging; 5:02 remaining present: true"), (0.87, false));
        assert_eq!(battery("Now drawing from 'AC Power'\n -InternalBattery-0 (id=4653155)\t100%; charged; 0:00 remaining present: true"), (1.0, true));
        assert_eq!(battery("Now drawing from 'AC Power'\n"), (-1.0, true));
    }
    #[test]
    fn finds_wifi() {
        let t = "\nHardware Port: Ethernet\nDevice: en5\nEthernet Address: a\n\nHardware Port: Wi-Fi\nDevice: en0\nEthernet Address: b\n";
        assert_eq!(wifi_port(t).as_deref(), Some("en0"));
        assert_eq!(wifi_port("Hardware Port: Ethernet\nDevice: en5"), None);
    }
}
