//! Processor, memory, network, sound, brightness, Wi-Fi, Bluetooth, weather.

use crate::media::get;
use crate::shared::*;
use crate::tasks;
use crate::win::*;
use seny_core::data::{Weather, BANDS};
use seny_core::quick::{AppVol, Net, Proc};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, BSTR, GUID};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::{VariantToInt32, VARIANT};
use windows::Win32::System::Wmi::*;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

fn mta() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

/// Once a second: numbers for the system widgets.
pub fn stats(sh: Arc<Shared>) {
    let ft = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    let (mut idle0, mut busy0) = (0u64, 0u64);
    let (mut in0, mut out0) = (0u64, 0u64);
    let mut at = Instant::now();
    let mut s = Stats::default();
    let drive = wide(&format!("{}\\", std::env::var("SystemDrive").unwrap_or("C:".into())));
    while !sh.quit.load(Ordering::Relaxed) {
        unsafe {
            let (mut i, mut k, mut u) = Default::default();
            if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_ok() {
                let (i, t) = (ft(i), ft(k) + ft(u));
                let (di, dt) = (i.saturating_sub(idle0), t.saturating_sub(busy0));
                if busy0 > 0 && dt > 0 {
                    s.cpu = s.cpu * 0.4 + (1.0 - di as f64 / dt as f64).clamp(0.0, 1.0) * 0.6;
                }
                (idle0, busy0) = (i, t);
            }
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut m).is_ok() {
                let g = |v: u64| v as f64 / 1_073_741_824.0;
                (s.ram, s.ram_total, s.ram_used) = (m.dwMemoryLoad as f64 / 100.0, g(m.ullTotalPhys), g(m.ullTotalPhys - m.ullAvailPhys));
            }
            let (mut free, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(pw(&drive), Some(&mut free), Some(&mut total), None).is_ok() && total > 0 {
                (s.disk, s.disk_free) = (1.0 - free as f64 / total as f64, free as f64 / 1_073_741_824.0);
            }
            let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut t) == ERROR_SUCCESS && !t.is_null() {
                let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
                // Bit 0 marks real adapters, so virtual ones are not counted twice.
                let (i, o) = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0).fold((0u64, 0u64), |a, r| (a.0 + r.InOctets, a.1 + r.OutOctets));
                FreeMibTable(t as _);
                let dt = at.elapsed().as_secs_f64().max(0.2);
                if in0 > 0 {
                    s.down = i.saturating_sub(in0) as f64 / dt;
                    s.up = o.saturating_sub(out0) as f64 / dt;
                }
                (in0, out0, at) = (i, o, Instant::now());
            }
            s.uptime = GetTickCount64() as f64 / 1000.0;
            let mut p = SYSTEM_POWER_STATUS::default();
            let ok = GetSystemPowerStatus(&mut p).is_ok();
            s.battery = if ok && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100 { p.BatteryLifePercent as f64 / 100.0 } else { -1.0 };
            s.charging = ok && p.ACLineStatus == 1 && s.battery >= 0.0;
        }
        sh.edit(|l| {
            l.stats = s.clone();
            l.stats_gen += 1;
        });
        std::thread::sleep(Duration::from_millis(1000));
    }
}

fn speaker() -> Result<IMMDevice> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        e.GetDefaultAudioEndpoint(eRender, eConsole)
    }
}

/// Plays back what the speakers get, split into bands for the visualisers.
pub fn spectrum(sh: Arc<Shared>) {
    mta();
    while !sh.quit.load(Ordering::Relaxed) {
        if !sh.audio.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        if let Err(e) = listen(&sh) {
            log(&format!("audio capture: {e}"));
            std::thread::sleep(Duration::from_secs(5));
        }
        sh.edit(|l| (l.bands, l.level) = ([0.0; BANDS], 0.0));
    }
}

fn listen(sh: &Shared) -> Result<()> {
    const N: usize = 2048;
    unsafe {
        let dev = speaker()?;
        let id = dev.GetId()?.to_string().unwrap_or_default();
        let c: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let f = c.GetMixFormat()?;
        let (ch, hz, bits) = ((*f).nChannels.max(1) as usize, (*f).nSamplesPerSec as f32, (*f).wBitsPerSample);
        let r = c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, f, None);
        CoTaskMemFree(Some(f as _));
        r?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let mut ring = vec![0f32; N];
        let mut out = [0f32; BANDS];
        let win: Vec<f32> = (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect();
        let edge = |k: usize| 45.0 * (15_000.0f32 / 45.0).powf(k as f32 / BANDS as f32);
        let mut check = Instant::now();
        let mut quiet = 0;
        while sh.audio.load(Ordering::Relaxed) && !sh.quit.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(16));
            if check.elapsed().as_secs() >= 2 {
                check = Instant::now();
                // Headphones plugged in: start over on the new device.
                if speaker()?.GetId()?.to_string().unwrap_or_default() != id {
                    break;
                }
            }
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let n = n as usize;
                let silent = fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let take = n.min(N);
                ring.drain(..take);
                for i in n - take..n {
                    let mut v = 0.0;
                    if !silent {
                        for q in 0..ch {
                            v += match bits {
                                32 => *(p as *const f32).add(i * ch + q),
                                16 => *(p as *const i16).add(i * ch + q) as f32 / 32768.0,
                                _ => 0.0,
                            };
                        }
                    }
                    ring.push(v / ch as f32);
                }
                cap.ReleaseBuffer(n as u32)?;
                quiet = 0;
            }
            quiet += 1;
            if quiet > 4 {
                // Nothing is playing, so no packets come at all.
                ring.iter_mut().for_each(|v| *v = 0.0);
            }
            if quiet > 90 {
                std::thread::sleep(Duration::from_millis(80));
                continue;
            }
            let mut re: Vec<f32> = ring.iter().zip(&win).map(|(a, b)| a * b).collect();
            let mut im = vec![0f32; N];
            fft(&mut re, &mut im);
            for (k, o) in out.iter_mut().enumerate() {
                let (a, b) = ((edge(k) / hz * N as f32) as usize, (edge(k + 1) / hz * N as f32).ceil() as usize);
                let (a, b) = (a.clamp(1, N / 2 - 1), b.clamp(2, N / 2));
                let m = (a..b.max(a + 1)).map(|i| (re[i] * re[i] + im[i] * im[i]).sqrt()).fold(0f32, f32::max) / (N as f32 / 4.0);
                // Treble carries less energy; lift it so the right side moves too.
                let db = 20.0 * (m * (1.0 + k as f32 / BANDS as f32 * 3.0) + 1e-7).log10();
                let v = ((db + 58.0) / 52.0).clamp(0.0, 1.0);
                *o += (v - *o) * if v > *o { 0.6 } else { 0.16 };
                if *o < 0.002 {
                    *o = 0.0;
                }
            }
            let lv = (ring.iter().map(|v| v * v).sum::<f32>() / N as f32).sqrt();
            let mut l = sh.live.lock().unwrap_or_else(|e| e.into_inner());
            l.bands = out;
            l.level = (l.level * 0.7 + lv * 0.9).min(1.0);
        }
        let _ = c.Stop();
    }
    Ok(())
}

/// In-place radix 2 transform.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut b = n >> 1;
        while j & b != 0 {
            j ^= b;
            b >>= 1;
        }
        j |= b;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (a.cos(), a.sin());
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1f32, 0f32);
            for k in 0..len / 2 {
                let (i, j) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[j] * cr - im[j] * ci, re[j] * ci + im[j] * cr);
                (re[j], im[j]) = (re[i] - tr, im[i] - ti);
                re[i] += tr;
                im[i] += ti;
                (cr, ci) = (cr * wr - ci * wi, cr * wi + ci * wr);
            }
        }
        len <<= 1;
    }
}

#[derive(Debug, Clone)]
pub enum Vol {
    Set(f32),
    Nudge(f32),
    Mute,
    App(String, f32),
}

/// Volume, fast enough to follow a slider.
pub fn volume(sh: Arc<Shared>, rx: Receiver<Vol>) {
    mta();
    let mut ep: Option<IAudioEndpointVolume> = None;
    let mut n = 0u32;
    loop {
        let first = match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(_) => return,
        };
        unsafe {
            if ep.is_none() || n % 12 == 0 {
                ep = speaker().and_then(|d| d.Activate(CLSCTX_ALL, None)).ok();
            }
            n += 1;
            let mut cmds: Vec<Vol> = first.into_iter().chain(rx.try_iter()).collect();
            // While dragging only the last position counts.
            if let Some(i) = cmds.iter().rposition(|c| matches!(c, Vol::Set(_))) {
                let keep = cmds[i].clone();
                cmds.retain(|c| !matches!(c, Vol::Set(_)));
                cmds.push(keep);
            }
            let Some(e) = &ep else { continue };
            for c in cmds {
                let _ = match c {
                    Vol::Set(v) => {
                        if v > 0.0 {
                            let _ = e.SetMute(false, std::ptr::null());
                        }
                        e.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null())
                    }
                    Vol::Nudge(d) => e.GetMasterVolumeLevelScalar().and_then(|v| e.SetMasterVolumeLevelScalar((v + d).clamp(0.0, 1.0), std::ptr::null())),
                    Vol::Mute => e.GetMute().and_then(|m| e.SetMute(!m.as_bool(), std::ptr::null())),
                    Vol::App(id, v) => app_volumes(Some((&id, v))).map(|_| ()),
                };
            }
            let (Ok(v), Ok(m)) = (e.GetMasterVolumeLevelScalar(), e.GetMute()) else {
                ep = None;
                continue;
            };
            let (v, m) = ((v as f64 * 100.0).round() / 100.0, m.as_bool());
            let same = {
                let l = sh.live.lock().unwrap_or_else(|e| e.into_inner());
                l.volume == v && l.muted == m
            };
            if !same {
                sh.edit(|l| (l.volume, l.muted) = (v, m));
            }
        }
    }
}

fn app_volumes(set: Option<(&str, f32)>) -> Result<Vec<(String, f32)>> {
    let mut out: Vec<(String, f32)> = vec![];
    unsafe {
        let m: IAudioSessionManager2 = speaker()?.Activate(CLSCTX_ALL, None)?;
        let e = m.GetSessionEnumerator()?;
        for i in 0..e.GetCount()? {
            let s: IAudioSessionControl2 = e.GetSession(i)?.cast()?;
            if s.GetState()? == AudioSessionStateExpired || s.IsSystemSoundsSession() == S_OK {
                continue;
            }
            let Some(exe) = tasks::exe_of(s.GetProcessId()?) else { continue };
            let exe = exe.to_lowercase();
            let v: ISimpleAudioVolume = s.cast()?;
            if let Some((id, x)) = set {
                if id == exe {
                    v.SetMasterVolume(x.clamp(0.0, 1.0), std::ptr::null())?;
                }
            }
            if !out.iter().any(|o| o.0 == exe) {
                out.push((exe, v.GetMasterVolume()?));
            }
        }
    }
    Ok(out)
}

fn speaker_name() -> Result<String> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    unsafe {
        let s: IPropertyStore = speaker()?.OpenPropertyStore(STGM_READ)?;
        Ok(s.GetValue(&PKEY_Device_FriendlyName)?.to_string())
    }
}

#[derive(Debug, Clone)]
pub enum Ctl {
    Brightness(f32),
    Wifi(bool),
    Bluetooth(bool),
    Connect(String),
    Refresh,
    End(u32),
}

/// Everything slower: radios, brightness, networks, background programs.
pub fn control(sh: Arc<Shared>, rx: Receiver<Ctl>, icons: Sender<String>) {
    mta();
    let mut names: HashMap<String, String> = HashMap::new();
    let mut first = true;
    let mut last_full = Instant::now();
    loop {
        let open = sh.quick_open.load(Ordering::Relaxed);
        let mut full = first;
        match rx.recv_timeout(Duration::from_millis(if open { 1500 } else { 4000 })) {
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
                        Ctl::Wifi(on) => radio(RadioKind::WiFi, on),
                        Ctl::Bluetooth(on) => radio(RadioKind::Bluetooth, on),
                        Ctl::Connect(s) => {
                            if let Err(e) = connect(&s) {
                                log(&format!("wifi connect: {e}"));
                            }
                        }
                        Ctl::End(pid) => end(pid),
                        Ctl::Refresh => {}
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => full |= open && last_full.elapsed().as_secs() >= 3,
            Err(_) => return,
        }
        first = false;
        let net = network();
        let mut q = sh.live.lock().unwrap_or_else(|e| e.into_inner()).quick.clone();
        q.st = net.0;
        q.ssid = net.1;
        if full {
            last_full = Instant::now();
            let r = radios();
            q.has_wifi = r.0.is_some();
            q.st.wifi_on = r.0.unwrap_or(q.st.wifi_on);
            q.bluetooth = r.1;
        } else {
            q.st.wifi_on = q.st.wifi_on || (q.has_wifi && !q.st.wired && q.st.online);
        }
        if full && open {
            q.brightness = brightness();
            q.nets = nets(&q.ssid);
            q.speaker = speaker_name().unwrap_or_default();
            let known = |k: &String, names: &mut HashMap<String, String>| names.entry(k.clone()).or_insert_with(|| tasks::describe(k).unwrap_or_default()).clone();
            q.apps = app_volumes(None)
                .unwrap_or_default()
                .into_iter()
                .map(|(exe, v)| {
                    let _ = icons.send(exe.clone());
                    AppVol { name: label(&known(&exe, &mut names), &exe), id: exe, icon: None, volume: v }
                })
                .collect();
            q.procs = background()
                .into_iter()
                .map(|(pid, exe, mb)| {
                    let _ = icons.send(exe.clone());
                    Proc { pid, name: label(&known(&exe, &mut names), &exe), exe, icon: None, mb }
                })
                .collect();
        }
        sh.edit(|l| l.quick = q);
        if sh.quit.load(Ordering::Relaxed) {
            return;
        }
    }
}

fn label(d: &str, exe: &str) -> String {
    if d.is_empty() { exe.rsplit('\\').next().unwrap_or(exe).trim_end_matches(".exe").to_string() } else { d.to_string() }
}

fn network() -> (seny_core::bar::Status, String) {
    let mut s = seny_core::bar::Status::default();
    let mut name = String::new();
    if let Ok(p) = NetworkInformation::GetInternetConnectionProfile() {
        s.online = p.GetNetworkConnectivityLevel().is_ok_and(|l| l != NetworkConnectivityLevel::None);
        if p.IsWlanConnectionProfile().unwrap_or(false) {
            s.wifi_on = true;
            s.signal = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4) as u32 * 20;
            name = p.ProfileName().map(|n| n.to_string()).unwrap_or_default();
        } else {
            s.wired = s.online;
        }
    }
    (s, name)
}

fn radios() -> (Option<bool>, Option<bool>) {
    let mut r = (None, None);
    if let Ok(v) = Radio::GetRadiosAsync().and_then(|o| o.join()) {
        for x in v {
            let on = x.State().is_ok_and(|s| s == RadioState::On);
            match x.Kind() {
                Ok(RadioKind::WiFi) => r.0 = Some(on),
                Ok(RadioKind::Bluetooth) => r.1 = Some(on),
                _ => {}
            }
        }
    }
    r
}

fn radio(k: RadioKind, on: bool) {
    let go = || -> Result<()> {
        Radio::RequestAccessAsync()?.join()?;
        for x in Radio::GetRadiosAsync()?.join()? {
            if x.Kind()? == k {
                x.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.join()?;
            }
        }
        Ok(())
    };
    if let Err(e) = go() {
        log(&format!("radio: {e}"));
    }
}

struct Wlan(HANDLE, GUID);
impl Wlan {
    fn open() -> Option<Self> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            let mut id = None;
            if WlanEnumInterfaces(h, None, &mut l) == 0 && !l.is_null() {
                if (*l).dwNumberOfItems > 0 {
                    id = Some((*l).InterfaceInfo[0].InterfaceGuid);
                }
                WlanFreeMemory(l as _);
            }
            match id {
                Some(g) => Some(Self(h, g)),
                None => {
                    WlanCloseHandle(h, None);
                    None
                }
            }
        }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.0, None);
        }
    }
}

fn nets(current: &str) -> Vec<Net> {
    let mut v: Vec<Net> = vec![];
    let Some(w) = Wlan::open() else { return v };
    unsafe {
        WlanScan(w.0, &w.1, None, None, None);
        let mut l: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        if WlanGetAvailableNetworkList(w.0, &w.1, 0, None, &mut l) != 0 || l.is_null() {
            return v;
        }
        let rows = std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize);
        for n in rows {
            let ssid = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)]).into_owned();
            if ssid.trim().is_empty() {
                continue;
            }
            let x = Net {
                connected: n.dwFlags & 1 != 0 || ssid == current,
                known: n.dwFlags & 2 != 0,
                signal: n.wlanSignalQuality,
                secure: n.bSecurityEnabled.as_bool(),
                ssid,
            };
            match v.iter_mut().find(|o| o.ssid == x.ssid) {
                Some(o) => {
                    o.connected |= x.connected;
                    o.known |= x.known;
                    o.signal = o.signal.max(x.signal);
                }
                None => v.push(x),
            }
        }
        WlanFreeMemory(l as _);
    }
    v.sort_by_key(|n| (!n.connected, !n.known, 100 - n.signal.min(100)));
    v
}

/// Joins a network Windows already has the password for.
fn connect(ssid: &str) -> std::result::Result<(), String> {
    let w = Wlan::open().ok_or("no adapter")?;
    let n = wide(ssid);
    let p = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: pw(&n),
        dot11BssType: dot11_BSS_type_any,
        ..Default::default()
    };
    match unsafe { WlanConnect(w.0, &w.1, &p, None) } {
        0 => Ok(()),
        e => Err(format!("error {e}")),
    }
}

fn wmi() -> Result<IWbemServices> {
    unsafe {
        let l: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let e = BSTR::new();
        let s = l.ConnectServer(&BSTR::from("ROOT\\WMI"), &e, &e, &e, 0, &e, None)?;
        CoSetProxyBlanket(&s, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
        Ok(s)
    }
}

fn first_of(s: &IWbemServices, class: &str) -> Result<IWbemClassObject> {
    unsafe {
        let e = s.ExecQuery(&BSTR::from("WQL"), &BSTR::from(format!("SELECT * FROM {class}")), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
        let mut v = [None];
        let mut n = 0;
        e.Next(3000, &mut v, &mut n).ok()?;
        v[0].take().ok_or_else(|| E_FAIL.into())
    }
}

/// Built-in screens answer over WMI, desktop monitors over the display cable.
fn brightness() -> Option<f32> {
    let laptop = || -> Result<f32> {
        let o = first_of(&wmi()?, "WmiMonitorBrightness")?;
        let mut v = VARIANT::default();
        unsafe { o.Get(w!("CurrentBrightness"), 0, &mut v, None, None)? };
        Ok(unsafe { VariantToInt32(&v)? } as f32 / 100.0)
    };
    laptop().ok().or_else(|| {
        monitor(|h| unsafe {
            let (mut a, mut c, mut b) = (0, 0, 0);
            (GetMonitorBrightness(h, &mut a, &mut c, &mut b) != 0 && b > a).then(|| (c - a) as f32 / (b - a) as f32)
        })
    })
}

fn set_brightness(b: f32) {
    let v = (b.clamp(0.0, 1.0) * 100.0).round();
    let laptop = || -> Result<()> {
        unsafe {
            let s = wmi()?;
            let o = first_of(&s, "WmiMonitorBrightnessMethods")?;
            let mut path = VARIANT::default();
            o.Get(w!("__PATH"), 0, &mut path, None, None)?;
            let mut class = None;
            s.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None)?;
            let class: IWbemClassObject = class.ok_or(E_FAIL)?;
            let mut sig = None;
            class.GetMethod(w!("WmiSetBrightness"), 0, &mut sig, std::ptr::null_mut())?;
            let sig: IWbemClassObject = sig.ok_or(E_FAIL)?;
            let i = sig.SpawnInstance(0)?;
            i.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
            i.Put(w!("Brightness"), 0, &VARIANT::from(v as u8), 0)?;
            s.ExecMethod(&BSTR::try_from(&path)?, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &i, None, None)
        }
    };
    if laptop().is_err() {
        monitor(|h| unsafe {
            let (mut a, mut c, mut z) = (0, 0, 0);
            (GetMonitorBrightness(h, &mut a, &mut c, &mut z) != 0).then(|| SetMonitorBrightness(h, a + ((z - a) as f32 * v / 100.0) as u32))
        });
    }
}

fn monitor<T>(f: impl Fn(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut n = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(m, &mut v).ok()?;
        let r = v.iter().find_map(|p| f(p.hPhysicalMonitor));
        let _ = DestroyPhysicalMonitors(&v);
        r
    }
}

fn end(pid: u32) {
    // Chat and launcher apps run as several processes of one program.
    let Some(exe) = tasks::exe_of(pid) else { return };
    unsafe {
        for (p, _) in processes() {
            if tasks::exe_of(p).is_some_and(|e| e.eq_ignore_ascii_case(&exe)) {
                if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, p) {
                    let _ = TerminateProcess(h, 0);
                    let _ = CloseHandle(h);
                }
            }
        }
    }
}

fn processes() -> Vec<(u32, String)> {
    let mut v = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(s, &mut e).is_ok();
        while ok {
            v.push((e.th32ProcessID, from_wide(&e.szExeFile).to_lowercase()));
            ok = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    v
}

/// Programs without a window: chat apps, launchers, sync tools.
fn background() -> Vec<(u32, String, f32)> {
    let mut t = tasks::Tasks::default();
    t.scan();
    let dir = |p: &str| p.rsplit_once('\\').map(|x| x.0.to_string()).unwrap_or_default();
    let mut open: HashSet<String> = HashSet::new();
    for w in &t.wins {
        if let Some(e) = tasks::exe_of(w.pid) {
            open.insert(dir(&e.to_lowercase()));
        }
    }
    let windir = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let me = std::process::id();
    let mut mine = 0;
    unsafe {
        let _ = ProcessIdToSessionId(me, &mut mine);
    }
    let mut m: HashMap<String, (u32, String, f32)> = HashMap::new();
    for (pid, _) in processes() {
        let mut s = 0;
        if pid == me || unsafe { ProcessIdToSessionId(pid, &mut s) }.is_err() || s != mine {
            continue;
        }
        let Some(exe) = tasks::exe_of(pid).map(|e| e.to_lowercase()) else { continue };
        let skip = ["crash", "helper", "update", "broker", "webview", "runtime", "service", "host.exe", "\\seny.exe", "elevat", "notif"];
        if exe.starts_with(&windir) || open.contains(&dir(&exe)) || skip.iter().any(|k| exe.rsplit('\\').next().is_some_and(|n| n.contains(k)) || exe.ends_with(k)) {
            continue;
        }
        let mb = unsafe {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok().map_or(0.0, |h| {
                let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
                let _ = K32GetProcessMemoryInfo(h, &mut c, c.cb);
                let _ = CloseHandle(h);
                c.WorkingSetSize as f32 / 1_048_576.0
            })
        };
        // One row per install folder, named after its largest process.
        let e = m.entry(dir(&exe)).or_insert((pid, exe.clone(), 0.0));
        e.2 += mb;
    }
    let mut v: Vec<_> = m.into_values().filter(|p| p.2 > 4.0).collect();
    v.sort_by(|a, b| b.2.total_cmp(&a.2));
    v.truncate(24);
    v
}

pub enum Sky {
    Place(f64, f64, String),
    Find(String),
}

pub fn weather(sh: Arc<Shared>, rx: Receiver<Sky>) {
    let mut at: Option<(f64, f64, String)> = None;
    let mut wait = Duration::from_secs(1500);
    // A city we could not look up yet, for example without a connection.
    let mut later: Option<String> = None;
    loop {
        let got = match rx.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) if later.is_some() => Ok(Sky::Find(later.take().unwrap_or_default())),
            r => {
                later = None;
                r
            }
        };
        match got {
            Ok(Sky::Place(a, b, n)) => at = Some((a, b, n)),
            Ok(Sky::Find(q)) => {
                match get("https://geocoding-api.open-meteo.com/v1/search", &[("name", &q), ("count", "1"), ("language", "en")]) {
                    Ok(v) => match v.get("results").and_then(|r| r.get(0)) {
                        Some(r) => {
                            let f = |k: &str| r.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                            let n = r.get("name").and_then(|v| v.as_str()).unwrap_or(&q).to_string();
                            sh.send(Msg::City(n.clone(), f("latitude"), f("longitude")));
                            at = Some((f("latitude"), f("longitude"), n));
                        }
                        None => {
                            sh.send(Msg::NoCity(format!("No place called {q}")));
                            continue;
                        }
                    },
                    Err(e) => {
                        log(&format!("city: {e}"));
                        sh.send(Msg::NoCity("Could not reach Open-Meteo. Trying again in a minute".into()));
                        later = Some(q);
                        wait = Duration::from_secs(60);
                        continue;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(_) => return,
        }
        let Some((a, b, n)) = &at else { continue };
        if n.is_empty() {
            sh.edit(|l| l.weather = Weather::default());
            continue;
        }
        let q = [
            ("latitude", format!("{a:.4}")),
            ("longitude", format!("{b:.4}")),
            ("current", "temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m".into()),
            ("daily", "temperature_2m_max,temperature_2m_min,sunrise,sunset".into()),
            ("timezone", "auto".into()),
            ("forecast_days", "1".into()),
        ];
        let q: Vec<(&str, &str)> = q.iter().map(|x| (x.0, x.1.as_str())).collect();
        match get("https://api.open-meteo.com/v1/forecast", &q) {
            Ok(v) => {
                let c = |k: &str| v.pointer(&format!("/current/{k}")).and_then(|x| x.as_f64()).unwrap_or(0.0);
                let d = |k: &str| v.pointer(&format!("/daily/{k}/0"));
                let mins = |k: &str| {
                    d(k).and_then(|x| x.as_str()).and_then(|s| s.split('T').nth(1)).and_then(|t| t.split_once(':')).map_or(0.0, |(h, m)| {
                        h.parse::<f64>().unwrap_or(0.0) * 60.0 + m.parse::<f64>().unwrap_or(0.0)
                    })
                };
                let w = Weather {
                    ok: true,
                    city: n.clone(),
                    temp: c("temperature_2m"),
                    feels: c("apparent_temperature"),
                    humidity: c("relative_humidity_2m"),
                    wind: c("wind_speed_10m"),
                    code: c("weather_code") as i32,
                    day: c("is_day") > 0.5,
                    hi: d("temperature_2m_max").and_then(|x| x.as_f64()).unwrap_or(0.0),
                    lo: d("temperature_2m_min").and_then(|x| x.as_f64()).unwrap_or(0.0),
                    sunrise: mins("sunrise"),
                    sunset: mins("sunset"),
                };
                sh.edit(|l| l.weather = w);
                wait = Duration::from_secs(1500);
            }
            Err(e) => {
                log(&format!("weather: {e}"));
                wait = Duration::from_secs(120);
            }
        }
    }
}


#[cfg(test)]
mod tests {
    #[test]
    fn finds_a_tone() {
        let n = 1024;
        let mut re: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 50.0 * i as f32 / n as f32).sin()).collect();
        let mut im = vec![0.0; n];
        super::fft(&mut re, &mut im);
        let mag = |i: usize| (re[i] * re[i] + im[i] * im[i]).sqrt();
        assert_eq!((1..n / 2).max_by(|a, b| mag(*a).total_cmp(&mag(*b))), Some(50));
    }
}
