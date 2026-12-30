//! Open windows, their apps and icons, and starting programs.

use crate::win::*;
use seny_core::tiny_skia::Pixmap;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, BOOL, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug)]
pub struct Win {
    pub h: isize,
    pub pid: u32,
    /// Lower case program path, or `app:` and the id of a Store app.
    pub key: String,
    pub title: String,
}

#[derive(Default)]
pub struct Tasks {
    pids: HashMap<u32, String>,
    pub wins: Vec<Win>,
}

fn is_app(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        let app = ex.contains(WS_EX_APPWINDOW);
        if !app && (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())) {
            return false;
        }
        let mut cl = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cl as *mut _ as _, 4);
        if cl != 0 {
            return false;
        }
        let mut c = [0u16; 64];
        GetClassNameW(h, &mut c);
        !matches!(from_wide(&c).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow" | "SenyWindow")
    }
}

/// Path of a running program.
pub fn exe_of(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = vec![0u16; 1024];
        let mut n = b.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_FORMAT(0), PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&b[..n as usize]))
    }
}

fn store_id(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = vec![0u16; 256];
        let mut n = b.len() as u32;
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        (r == ERROR_SUCCESS).then(|| from_wide(&b))
    }
}

fn window_id(h: HWND) -> Option<String> {
    const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = s.GetValue(&APP_ID).ok()?.to_string();
        (!v.is_empty()).then_some(v)
    }
}

impl Tasks {
    /// Refreshes the list, front window first.
    pub fn scan(&mut self) {
        unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
            unsafe {
                if is_app(h) {
                    (*(l.0 as *mut Vec<HWND>)).push(h);
                }
            }
            true.into()
        }
        let mut hs: Vec<HWND> = vec![];
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut hs as *mut _ as isize));
        }
        let mut seen = HashMap::new();
        self.wins.clear();
        for h in hs {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            if pid == std::process::id() {
                continue;
            }
            let base = self.pids.get(&pid).cloned().or_else(|| {
                let exe = exe_of(pid)?;
                Some(if exe.contains("\\WindowsApps\\") { store_id(pid).map(|i| format!("app:{i}")).unwrap_or_else(|| exe.to_lowercase()) } else { exe.to_lowercase() })
            });
            let Some(base) = base else { continue };
            seen.insert(pid, base.clone());
            // Store apps share one host process, so ask the window itself.
            let key = if base.ends_with("\\applicationframehost.exe") { window_id(h).map(|i| format!("app:{i}")).unwrap_or(base) } else { base };
            let mut t = [0u16; 256];
            unsafe { GetWindowTextW(h, &mut t) };
            self.wins.push(Win { h: h.0 as isize, pid, key, title: from_wide(&t) });
        }
        self.pids = seen;
    }

    /// Displays hidden behind a full-size window, and those with a full-screen one.
    pub fn cover(&self, mons: &[Mon], front: isize) -> (Vec<bool>, Vec<bool>) {
        let mut cov = vec![false; mons.len()];
        let mut full = vec![false; mons.len()];
        for w in &self.wins {
            unsafe {
                let h = hwnd(w.h);
                if IsIconic(h).as_bool() {
                    continue;
                }
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_err() {
                    continue;
                }
                let zoom = IsZoomed(h).as_bool();
                for (i, m) in mons.iter().enumerate() {
                    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                    let here = cx >= m.r.left && cx < m.r.right && cy >= m.r.top && cy < m.r.bottom;
                    let f = r.left <= m.r.left && r.top <= m.r.top && r.right >= m.r.right && r.bottom >= m.r.bottom;
                    cov[i] |= here && (zoom || f);
                    full[i] |= f && !zoom && w.h == front;
                }
            }
        }
        (cov, full)
    }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Start, Search, the notification centre and Task view: what Windows shows
/// together with its taskbar.
pub fn is_shell_ui(h: HWND) -> bool {
    let mut c = [0u16; 64];
    let mut pid = 0;
    unsafe {
        GetClassNameW(h, &mut c);
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    if matches!(from_wide(&c).as_str(), "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame" | "Windows.UI.Input.InputSite.WindowClass") {
        return true;
    }
    let exe = exe_of(pid).unwrap_or_default().to_lowercase();
    let name = exe.rsplit('\\').next().unwrap_or_default();
    matches!(name, "startmenuexperiencehost.exe" | "searchhost.exe" | "searchapp.exe" | "searchui.exe" | "shellexperiencehost.exe" | "shellhost.exe")
}

/// Asks Windows itself whether Start is open.
pub struct Launcher(Option<IAppVisibility>);

impl Launcher {
    pub fn new() -> Self {
        Self(unsafe { CoCreateInstance(&AppVisibility, None, CLSCTX_INPROC_SERVER).ok() })
    }
    pub fn open(&self) -> bool {
        self.0.as_ref().is_some_and(|a| unsafe { a.IsLauncherVisible().is_ok_and(|b| b.as_bool()) })
    }
}

pub fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

pub fn activate(h: isize) {
    unsafe {
        let h = hwnd(h);
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        if !SetForegroundWindow(h).as_bool() {
            SwitchToThisWindow(h, true);
        }
    }
}

pub fn minimise(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
    }
}

pub fn close(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

fn target(key: &str) -> String {
    key.strip_prefix("app:").map_or_else(|| key.to_string(), |i| format!("shell:AppsFolder\\{i}"))
}

pub fn launch(key: &str) {
    crate::shell::open(&target(key));
}

/// The name a program gives itself.
pub fn describe(exe: &str) -> Option<String> {
    let f = wide(exe);
    unsafe {
        let n = GetFileVersionInfoSizeW(pw(&f), None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(pw(&f), None, n, b.as_mut_ptr() as _).ok()?;
        let (mut p, mut l) = (std::ptr::null_mut(), 0u32);
        let mut lang = 0x040904b0u32;
        if VerQueryValueW(b.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut p, &mut l).as_bool() && l >= 4 {
            let q = p as *const u16;
            lang = (*q as u32) << 16 | *q.add(1) as u32;
        }
        for k in ["FileDescription", "ProductName"] {
            let q = wide(&format!("\\StringFileInfo\\{lang:08x}\\{k}"));
            if VerQueryValueW(b.as_ptr() as _, pw(&q), &mut p, &mut l).as_bool() && l > 1 {
                let s = from_wide(std::slice::from_raw_parts(p as *const u16, l as usize)).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }
}

fn stem(p: &str) -> String {
    let s = Path::new(&p.replace('\\', "/")).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Name and icon for an app key. Slow, so it runs on the icon thread.
pub fn look_up(key: &str) -> (String, Option<Pixmap>) {
    unsafe {
        let item: Option<IShellItem> = SHCreateItemFromParsingName(&HSTRING::from(target(key)), None).ok();
        let name = if key.starts_with("app:") {
            item.as_ref().and_then(|i| i.GetDisplayName(SIGDN_NORMALDISPLAY).ok()).and_then(|p| {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as _));
                s
            })
        } else {
            describe(key)
        };
        let icon = item
            .and_then(|i| i.cast::<IShellItemImageFactory>().ok())
            .and_then(|f| f.GetImage(SIZE { cx: 96, cy: 96 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok())
            .and_then(from_hbitmap);
        (name.unwrap_or_else(|| stem(key)), icon)
    }
}

/// First frame of a picture or video, as Explorer would show it.
pub fn thumbnail(p: &Path) -> Option<Pixmap> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None).ok()?;
        f.GetImage(SIZE { cx: 640, cy: 360 }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok().and_then(from_hbitmap)
    }
}

/// Apps pinned to the Windows taskbar.
pub fn windows_pins() -> Vec<String> {
    let dir = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar");
    let mut v = vec![];
    let Ok(rd) = std::fs::read_dir(dir) else { return v };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "lnk") {
            continue;
        }
        let go = || -> windows::core::Result<String> {
            unsafe {
                let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                l.cast::<IPersistFile>()?.Load(&HSTRING::from(p.as_os_str()), STGM_READ)?;
                let mut b = [0u16; 1024];
                l.GetPath(&mut b, std::ptr::null_mut(), 0)?;
                Ok(from_wide(&b).to_lowercase())
            }
        };
        if let Ok(s) = go() {
            if s.ends_with(".exe") && Path::new(&s).exists() && !v.contains(&s) {
                v.push(s);
            }
        }
    }
    v
}
