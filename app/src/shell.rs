//! The Windows taskbar, reserved screen space, tray icon, installing and uninstalling.

use crate::win::*;
use seny_core::config::{Backing, BarMode, Config, Edge, Reveal, Shape};
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const UNINSTALL: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\SenyUI");

fn trays() -> Vec<HWND> {
    let mut v = vec![];
    unsafe {
        for c in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut h = None;
            while let Ok(n) = FindWindowExW(None, h, c, None) {
                if n.is_invalid() || v.len() > 32 {
                    break;
                }
                v.push(n);
                h = Some(n);
            }
        }
    }
    v
}

fn marker() -> PathBuf {
    data_dir().join("taskbar-hidden")
}

fn bar_state(set: Option<u32>) -> u32 {
    unsafe {
        let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default(), ..Default::default() };
        if let Some(s) = set {
            d.lParam = LPARAM(s as isize);
            SHAppBarMessage(ABM_SETSTATE, &mut d);
        }
        SHAppBarMessage(ABM_GETSTATE, &mut d) as u32
    }
}

/// Hides the Windows taskbar, remembering how it was set up.
pub fn hide_taskbar() {
    if !marker().exists() {
        let _ = std::fs::write(marker(), bar_state(None).to_string());
    }
    // Auto-hide first, so Windows gives its strip of screen back.
    if bar_state(None) & ABS_AUTOHIDE == 0 {
        bar_state(Some(ABS_AUTOHIDE));
    }
    keep_hidden();
}

/// Windows brings its bar back now and then, for example when Start opens or
/// the pointer touches the edge. It is made see-through as well, so that it does
/// not even flash up until it is hidden again.
pub fn keep_hidden() {
    unsafe {
        for h in trays() {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            if ex & WS_EX_LAYERED.0 as isize == 0 {
                SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
                if SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA).is_ok() {
                    // A note on the window itself, for whoever has to undo this.
                    let _ = SetPropW(h, CLEAR, Some(HANDLE(1 as _)));
                } else {
                    SetWindowLongPtrW(h, GWL_EXSTYLE, ex);
                }
            }
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

const CLEAR: PCWSTR = w!("SenyMadeThisClear");

fn opaque(h: HWND) {
    unsafe {
        if !GetPropW(h, CLEAR).is_invalid() {
            let _ = RemovePropW(h, CLEAR);
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as isize));
        }
    }
}

pub fn restore_taskbar() {
    let m = marker();
    let Ok(s) = std::fs::read_to_string(&m) else { return };
    unsafe {
        for h in trays() {
            opaque(h);
            let _ = ShowWindow(h, SW_SHOWNA);
        }
    }
    bar_state(Some(s.trim().parse().unwrap_or(0)));
    let _ = std::fs::remove_file(m);
}

/// Waits for the main program and tidies up if it ever dies without saying goodbye.
pub fn guard(pid: u32) {
    use windows::Win32::System::Threading::*;
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, INFINITE);
        }
    }
    restore_taskbar();
}

/// Reserves a strip along a screen edge so maximised windows stop at the bar.
pub fn reserve(h: HWND, m: &Mon, edge: Edge, px: i32, first: bool) {
    unsafe {
        let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: WM_APPBAR, ..Default::default() };
        if first {
            SHAppBarMessage(ABM_NEW, &mut d);
        }
        d.uEdge = match edge {
            Edge::Left => ABE_LEFT,
            Edge::Top => ABE_TOP,
            Edge::Right => ABE_RIGHT,
            Edge::Bottom => ABE_BOTTOM,
        };
        d.rc = m.r;
        match edge {
            Edge::Left => d.rc.right = d.rc.left + px,
            Edge::Top => d.rc.bottom = d.rc.top + px,
            Edge::Right => d.rc.left = d.rc.right - px,
            Edge::Bottom => d.rc.top = d.rc.bottom - px,
        }
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}

pub fn unreserve(h: HWND) {
    unsafe {
        let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() };
        SHAppBarMessage(ABM_REMOVE, &mut d);
    }
}

pub fn tray_icon(h: HWND, on: bool) {
    unsafe {
        let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, ..Default::default() };
        if on {
            d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            d.uCallbackMessage = WM_TRAY;
            let hi = GetModuleHandleW(None).unwrap_or_default();
            d.hIcon = LoadIconW(Some(hi.into()), PCWSTR(1 as *const u16)).unwrap_or_default();
            for (a, b) in d.szTip.iter_mut().zip("Seny UI".encode_utf16()) {
                *a = b;
            }
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        } else {
            let _ = Shell_NotifyIconW(NIM_DELETE, &d);
        }
    }
}

pub fn open(what: &str) {
    let (f, v) = (wide(what), w!("open"));
    unsafe {
        ShellExecuteW(None, v, pw(&f), None, None, SW_SHOWNORMAL);
    }
}

fn set_text(key: PCWSTR, name: &str, v: &str) {
    let (n, d) = (wide(name), wide(v));
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, pw(&n), REG_SZ.0, Some(d.as_ptr() as _), d.len() as u32 * 2);
    }
}

fn set_num(key: PCWSTR, name: &str, v: u32) {
    let n = wide(name);
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, pw(&n), REG_DWORD.0, Some(&v as *const u32 as _), 4);
    }
}

pub fn startup(on: bool) {
    let exe = std::env::current_exe().unwrap_or_default();
    if on {
        set_text(RUN, "Seny UI", &format!("\"{}\" --startup", exe.display()));
    } else {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Seny UI"));
        }
    }
}

fn links() -> Vec<PathBuf> {
    [FOLDERID_Programs, FOLDERID_Desktop].iter().filter_map(known).map(|p| p.join("Seny UI.lnk")).collect()
}

fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok()?;
        CoTaskMemFree(Some(p.0 as _));
        Some(s.into())
    }
}

fn shortcut(at: &Path, exe: &Path) -> windows::core::Result<()> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe.as_os_str()))?;
        l.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe).as_os_str()))?;
        l.SetDescription(w!("Wallpaper, widgets and taskbar"))?;
        l.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

/// Shortcuts, start with Windows, and the entry under Installed apps. The answers
/// from install.bat arrive as environment variables, so nothing needs quoting.
pub fn install() {
    com();
    let ask = |k: &str| std::env::var(k).ok();
    let f = data_dir().join("config.toml");
    let old = std::fs::read_to_string(&f).ok().and_then(|t| Config::load(&t).ok());
    let update = old.is_some();
    let mut c = old.unwrap_or_default();
    if let Some(a) = ask("SENY_STARTUP") {
        c.general.startup = a != "0";
    }
    if let Some(a) = ask("SENY_BAR") {
        let b = &mut c.bar;
        b.mode = if a == "windows" { BarMode::Windows } else { BarMode::Seny };
        if a != "windows" {
            b.set_shape(if a == "mini" { Shape::Mini } else { Shape::Floating });
            let float = a == "bubbles" || a == "hover";
            b.back = if float { Backing::Bubbles } else if a == "invisible" { Backing::None } else { Backing::Bar };
            b.autohide = a == "hover";
            if float {
                (b.radius, b.reveal) = (28.0, Reveal::Bubble);
            }
        }
    }
    if let Some(h) = ask("SENY_H24") {
        c.general.h24 = h == "1";
    }
    if let Some(n) = ask("SENY_CITY").map(|n| n.trim().chars().take(80).collect::<String>()).filter(|n| !n.is_empty()) {
        // Coordinates are looked up on first start.
        (c.general.city, c.general.lat, c.general.lon) = (n, 0.0, 0.0);
    }
    if let Err(e) = std::fs::write(&f, c.text()) {
        log(&format!("config: {e}"));
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe_dir();
    for (i, l) in links().into_iter().enumerate() {
        // The second one is the desktop. An update leaves it as it was.
        let want = ask("SENY_DESKTOP").map_or(!update || l.exists(), |a| a != "0");
        if i == 1 && !want {
            continue;
        }
        if let Err(e) = shortcut(&l, &exe) {
            log(&format!("shortcut {}: {e}", l.display()));
        }
    }
    startup(c.general.startup);
    set_text(UNINSTALL, "DisplayName", "Seny UI");
    set_text(UNINSTALL, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    set_text(UNINSTALL, "Publisher", "BanglaIT Studio");
    set_text(UNINSTALL, "DisplayIcon", &exe.display().to_string());
    set_text(UNINSTALL, "InstallLocation", &dir.display().to_string());
    set_text(UNINSTALL, "UninstallString", &format!("\"{}\"", dir.join("uninstall.bat").display()));
    set_text(UNINSTALL, "QuietUninstallString", &format!("\"{}\" /quiet", dir.join("uninstall.bat").display()));
    set_num(UNINSTALL, "NoModify", 1);
    set_num(UNINSTALL, "NoRepair", 1);
}

pub fn uninstall() {
    com();
    restore_taskbar();
    for l in links() {
        let _ = std::fs::remove_file(l);
    }
    startup(false);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL);
    }
}

pub fn com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

/// The top level window that carries the desktop icons.
pub fn desktop_host() -> Option<HWND> {
    unsafe {
        let p = FindWindowW(w!("Progman"), None).ok()?;
        if FindWindowExW(Some(p), None, w!("SHELLDLL_DefView"), None).is_ok_and(|h| !h.is_invalid()) {
            return Some(p);
        }
        let mut h = None;
        for _ in 0..200 {
            let Ok(n) = FindWindowExW(None, h, w!("WorkerW"), None) else { break };
            if n.is_invalid() {
                break;
            }
            if FindWindowExW(Some(n), None, w!("SHELLDLL_DefView"), None).is_ok_and(|h| !h.is_invalid()) {
                return Some(n);
            }
            h = Some(n);
        }
        Some(p)
    }
}

/// File or folder picker. Blocks, so call it from its own thread.
pub fn pick(title: &str, label: &str, pattern: &str) -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    com();
    let (a, b, t) = (wide(label), wide(pattern), wide(title));
    let go = || -> windows::core::Result<Vec<PathBuf>> {
        unsafe {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetTitle(pw(&t))?;
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: pw(&a), pszSpec: pw(&b) }])?;
            d.SetOptions(d.GetOptions()? | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
            d.Show(None)?;
            let r = d.GetResults()?;
            let mut v = vec![];
            for i in 0..r.GetCount()? {
                let p = r.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                v.push(PathBuf::from(p.to_string().unwrap_or_default()));
                CoTaskMemFree(Some(p.0 as _));
            }
            Ok(v)
        }
    };
    go().unwrap_or_default()
}

/// What the main window listens to.
pub fn register(root: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::RegisterShellHookWindow;
    unsafe {
        let _ = RegisterShellHookWindow(root);
        // A way in even when the bar is off or hidden.
        let _ = RegisterHotKey(Some(root), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'S' as u32);
    }
}

pub fn start() {
    chord(&[VK_LWIN]);
}

pub fn search() {
    chord(&[VK_LWIN, VK_S]);
}

pub fn overview() {
    chord(&[VK_LWIN, VK_TAB]);
}

pub fn clock() {
    chord(&[VK_LWIN, if windows_11() { VK_N } else { VK_A }]);
}

pub fn show_desktop() {
    chord(&[VK_LWIN, VK_D]);
}

fn windows_11() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::*;
    let mut b = [0u16; 32];
    let mut n = 64u32;
    unsafe {
        let _ = RegGetValueW(
            HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None,
            Some(b.as_mut_ptr() as _), Some(&mut n),
        );
    }
    from_wide(&b).parse::<u32>().unwrap_or(0) >= 22000
}

/// The picture Windows itself shows.
pub fn desktop_picture() -> Option<PathBuf> {
    let mut b = [0u16; 260];
    unsafe {
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, 260, Some(b.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
    }
    let p = PathBuf::from(from_wide(&b));
    p.is_file().then_some(p)
}
