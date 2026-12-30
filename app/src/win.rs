//! Thin helpers over Win32: layered windows, displays, screen capture, input events.

use seny_core::tiny_skia::Pixmap;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn pw(v: &[u16]) -> PCWSTR {
    PCWSTR(v.as_ptr())
}
pub fn from_wide(v: &[u16]) -> String {
    String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap_or(v.len())])
}

#[derive(Clone, Debug)]
pub struct Mon {
    /// The part we may use. All of it on Windows.
    pub r: RECT,
    /// The whole display, for the wallpaper.
    pub full: RECT,
    /// Physical pixels per logical unit.
    pub s: f32,
}

impl Mon {
    pub fn w(&self) -> i32 {
        self.r.right - self.r.left
    }
    pub fn h(&self) -> i32 {
        self.r.bottom - self.r.top
    }
    /// Corner and size of the whole display.
    pub fn screen(&self) -> (f32, f32, f32, f32) {
        let f = &self.full;
        (f.left as f32, f.top as f32, (f.right - f.left) as f32, (f.bottom - f.top) as f32)
    }
    pub fn lw(&self) -> f32 {
        self.w() as f32 / self.s
    }
    pub fn lh(&self) -> f32 {
        self.h() as f32 / self.s
    }
}

/// Every display, the main one first.
pub fn monitors() -> Vec<Mon> {
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let v = &mut *(l.0 as *mut Vec<(bool, Mon)>);
            let mut i = MONITORINFOEXW::default();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(h, &mut i as *mut _ as *mut MONITORINFO).as_bool() {
                let (mut x, mut y) = (96, 96);
                let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                let main = i.monitorInfo.dwFlags & 1 != 0;
                v.push((main, Mon { r: i.monitorInfo.rcMonitor, full: i.monitorInfo.rcMonitor, s: x.max(72) as f32 / 96.0 }));
            }
            true.into()
        }
    }
    let mut v: Vec<(bool, Mon)> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    if v.is_empty() {
        // Between two displays, or on a locked remote session.
        let r = unsafe { RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN).max(640), bottom: GetSystemMetrics(SM_CYSCREEN).max(480) } };
        v.push((true, Mon { r, full: r, s: 1.0 }));
    }
    v.sort_by_key(|m| (!m.0, m.1.r.left, m.1.r.top));
    v.into_iter().map(|m| m.1).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    /// Position in the window, then on the screen, both as of the event.
    Move(i32, i32, i32, i32),
    Down,
    Up,
    Right,
    Middle,
    Wheel(f32),
    Leave,
    Char(char),
    Key(u16),
    Active(bool),
    Destroyed,
    Display,
    Tray(u32),
    AppBar(u32, isize),
    Shell(u32, isize),
    TaskbarCreated,
    Hotkey,
    EndSession,
    Quit,
}

pub const WM_TRAY: u32 = WM_APP + 1;
pub const WM_APPBAR: u32 = WM_APP + 2;
/// Sent by a second copy of Seny: open the panel, or quit.
pub const WM_SENY_OPEN: u32 = WM_APP + 3;
pub const WM_SENY_QUIT: u32 = WM_APP + 4;

thread_local! {
    static EVENTS: RefCell<Vec<(isize, Ev)>> = const { RefCell::new(Vec::new()) };
    static MSGS: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
}

pub fn drain() -> Vec<(isize, Ev)> {
    EVENTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
}

fn push(h: HWND, e: Ev) {
    EVENTS.with(|v| {
        let mut v = v.borrow_mut();
        // Only the newest pointer position matters.
        if let (Ev::Move(..), Some((lh, Ev::Move(..)))) = (&e, v.last()) {
            if *lh == h.0 as isize {
                v.pop();
            }
        }
        v.push((h.0 as isize, e));
    })
}

pub fn init_class() {
    unsafe {
        let hi = GetModuleHandleW(None).unwrap_or_default();
        let c = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS & WNDCLASS_STYLES(0),
            lpfnWndProc: Some(proc_),
            hInstance: hi.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(Some(hi.into()), PCWSTR(1 as *const u16)).unwrap_or_default(),
            lpszClassName: w!("SenyWindow"),
            ..Default::default()
        };
        RegisterClassExW(&c);
        MSGS.set((RegisterWindowMessageW(w!("TaskbarCreated")), RegisterWindowMessageW(w!("SHELLHOOK"))));
    }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let mv = || {
            let p = GetMessagePos();
            Ev::Move((lp.0 & 0xffff) as i16 as i32, (lp.0 >> 16 & 0xffff) as i16 as i32, p as u16 as i16 as i32, (p >> 16) as u16 as i16 as i32)
        };
        match m {
            WM_MOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                push(h, mv());
            }
            WM_MOUSELEAVE => push(h, Ev::Leave),
            WM_LBUTTONDOWN => {
                SetCapture(h);
                push(h, mv());
                push(h, Ev::Down);
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                push(h, mv());
                push(h, Ev::Up);
            }
            WM_RBUTTONUP => push(h, Ev::Right),
            WM_MBUTTONUP => push(h, Ev::Middle),
            WM_MOUSEWHEEL => push(h, Ev::Wheel((wp.0 >> 16) as u16 as i16 as f32 / 120.0)),
            WM_CHAR => {
                let u = wp.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let v = if (0xDC00..0xE000).contains(&u) { vec![HIGH.get(), u] } else { vec![u] };
                    for c in char::decode_utf16(v).flatten() {
                        push(h, Ev::Char(c));
                    }
                }
            }
            WM_KEYDOWN => push(h, Ev::Key(wp.0 as u16)),
            WM_ACTIVATE => push(h, Ev::Active(wp.0 & 0xffff != 0)),
            // Widgets and the bar never take focus from the app in use.
            WM_MOUSEACTIVATE if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0 => return LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => return LRESULT(1),
            WM_DESTROY => push(h, Ev::Destroyed),
            WM_DISPLAYCHANGE | WM_DPICHANGED => push(h, Ev::Display),
            WM_TRAY => push(h, Ev::Tray(lp.0 as u32 & 0xffff)),
            WM_APPBAR => push(h, Ev::AppBar(wp.0 as u32, lp.0)),
            WM_HOTKEY | WM_SENY_OPEN => push(h, Ev::Hotkey),
            WM_SENY_QUIT => push(h, Ev::Quit),
            WM_ENDSESSION if wp.0 != 0 => {
                // No time for the event loop now, Windows is shutting down.
                crate::shell::restore_taskbar();
                push(h, Ev::EndSession);
            }
            WM_CLOSE => return LRESULT(0),
            m => {
                let (tc, sh) = MSGS.get();
                if m == tc && tc != 0 {
                    push(h, Ev::TaskbarCreated);
                } else if m == sh && sh != 0 {
                    push(h, Ev::Shell(wp.0 as u32, lp.0));
                }
                return DefWindowProcW(h, m, wp, lp);
            }
        }
        LRESULT(0)
    }
}

/// Hidden top level window that receives broadcasts.
pub fn message_window() -> HWND {
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW, w!("SenyWindow"), w!("Seny UI"), WS_POPUP, 0, 0, 0, 0, None, None,
            Some(GetModuleHandleW(None).unwrap_or_default().into()), None,
        )
        .unwrap_or_default()
    }
}

/// Counts drawn frames, so caches only age while something is drawn.
pub static PRESENTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A per-pixel-alpha window fed from a pixmap.
pub struct LWin {
    pub hwnd: HWND,
    dc: HDC,
    bmp: HBITMAP,
    bits: *mut u32,
    w: i32,
    h: i32,
    pub x: i32,
    pub y: i32,
    pub alpha: f32,
    pub shown: bool,
}

impl LWin {
    pub fn new(focus: bool, top: bool, through: bool, owner: Option<HWND>) -> Option<Self> {
        unsafe {
            let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW;
            if !focus {
                ex |= WS_EX_NOACTIVATE;
            }
            if top {
                ex |= WS_EX_TOPMOST;
            }
            if through {
                ex |= WS_EX_TRANSPARENT;
            }
            let hwnd = CreateWindowExW(
                ex, w!("SenyWindow"), w!("Seny UI"), WS_POPUP, 0, 0, 1, 1, owner, None,
                Some(GetModuleHandleW(None).ok()?.into()), None,
            )
            .ok()?;
            Some(Self { hwnd, dc: CreateCompatibleDC(None), bmp: HBITMAP::default(), bits: std::ptr::null_mut(), w: 0, h: 0, x: 0, y: 0, alpha: 1.0, shown: false })
        }
    }

    pub fn id(&self) -> isize {
        self.hwnd.0 as isize
    }

    pub fn alive(&self) -> bool {
        unsafe { IsWindow(Some(self.hwnd)).as_bool() }
    }

    fn ensure(&mut self, w: i32, h: i32) -> bool {
        if self.w == w && self.h == h && !self.bits.is_null() {
            return true;
        }
        unsafe {
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(b) = CreateDIBSection(Some(self.dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else { return false };
            SelectObject(self.dc, b.into());
            if !self.bmp.is_invalid() {
                let _ = DeleteObject(self.bmp.into());
            }
            (self.bmp, self.bits, self.w, self.h) = (b, bits as *mut u32, w, h);
        }
        true
    }

    /// Shows `pm` at a screen position.
    pub fn present(&mut self, pm: &Pixmap, x: i32, y: i32, alpha: f32) {
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        if !self.ensure(w, h) {
            return;
        }
        let src = pm.data();
        // SAFETY: the DIB holds exactly w * h pixels, matching the pixmap.
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, (w * h) as usize) };
        for (d, s) in dst.iter_mut().zip(src.chunks_exact(4)) {
            *d = u32::from_le_bytes([s[2], s[1], s[0], s[3]]);
        }
        self.place(x, y, alpha);
        PRESENTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if !self.shown {
            self.shown = true;
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    /// Moves or fades without redrawing.
    pub fn place(&mut self, x: i32, y: i32, alpha: f32) {
        if self.bits.is_null() {
            return;
        }
        (self.x, self.y, self.alpha) = (x, y, alpha);
        unsafe {
            let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: 1 };
            let _ = UpdateLayeredWindow(
                self.hwnd, None, Some(&POINT { x, y }), Some(&SIZE { cx: self.w, cy: self.h }), Some(self.dc),
                Some(&POINT { x: 0, y: 0 }), COLORREF(0), Some(&bf), ULW_ALPHA,
            );
        }
    }

    /// In front of other windows, or behind all of them.
    pub fn z(&self, after: HWND) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    pub fn focus(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn click_through(&self, on: bool) {
        unsafe {
            let e = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let t = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { e | t } else { e & !t });
        }
    }
}

impl Drop for LWin {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteDC(self.dc);
            if !self.bmp.is_invalid() {
                let _ = DeleteObject(self.bmp.into());
            }
        }
    }
}

/// Copies a screen area shrunk by `k`.
pub fn grab(r: RECT, k: i32) -> Option<Pixmap> {
    let (w, h) = (((r.right - r.left) / k).max(1), ((r.bottom - r.top) / k).max(1));
    unsafe {
        let sdc = GetDC(None);
        let dc = CreateCompatibleDC(Some(sdc));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let mut out = None;
        if let Ok(b) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, b.into());
            SetStretchBltMode(dc, HALFTONE);
            if StretchBlt(dc, 0, 0, w, h, Some(sdc), r.left, r.top, r.right - r.left, r.bottom - r.top, SRCCOPY).as_bool() {
                let _ = GdiFlush();
                out = from_bgra(std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize), w as u32, h as u32, true);
            }
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, sdc);
        out
    }
}

pub fn from_bgra(d: &[u8], w: u32, h: u32, opaque: bool) -> Option<Pixmap> {
    let mut p = Pixmap::new(w, h)?;
    for (o, s) in p.data_mut().chunks_exact_mut(4).zip(d.chunks_exact(4)) {
        let a = if opaque { 255 } else { s[3] };
        o.copy_from_slice(&[s[2].min(a), s[1].min(a), s[0].min(a), a]);
    }
    Some(p)
}

/// Reads a 32 bit bitmap handle and frees it.
pub fn from_hbitmap(b: HBITMAP) -> Option<Pixmap> {
    unsafe {
        let mut bm = BITMAP::default();
        GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        let mut out = None;
        if w > 0 && h > 0 && w <= 2048 && h <= 2048 {
            let mut v = vec![0u8; (w * h * 4) as usize];
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let dc = GetDC(None);
            if GetDIBits(dc, b, 0, h as u32, Some(v.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS) > 0 {
                let no_alpha = v.chunks_exact(4).all(|p| p[3] == 0);
                out = from_bgra(&v, w as u32, h as u32, no_alpha);
            }
            ReleaseDC(None, dc);
        }
        let _ = DeleteObject(b.into());
        out
    }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Games hide the pointer. Films and browsers in full screen do not.
pub fn cursor_visible() -> bool {
    let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    unsafe { GetCursorInfo(&mut c).is_err() || c.flags == CURSOR_SHOWING }
}

/// Waits for the screen's next refresh, so motion advances once per picture
/// on any monitor. False when there is nothing to wait for.
pub fn next_refresh() -> bool {
    unsafe { windows::Win32::Graphics::Dwm::DwmFlush().is_ok() }
}

pub fn user() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

/// Somebody else's window took over, so our popups should go.
pub fn another_app_in_front() -> bool {
    unsafe {
        let f = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(f, Some(&mut pid));
        !f.is_invalid() && f != GetDesktopWindow() && pid != std::process::id()
    }
}

pub fn ctrl() -> bool {
    unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 }
}

pub fn left_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
}

/// Presses keys together, then lets go.
pub fn chord(keys: &[VIRTUAL_KEY]) {
    let mk = |k: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    let mut v: Vec<INPUT> = keys.iter().map(|k| mk(*k, false)).collect();
    v.extend(keys.iter().rev().map(|k| mk(*k, true)));
    unsafe {
        SendInput(&v, size_of::<INPUT>() as i32);
    }
}

pub fn clipboard_text() -> Option<String> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        OpenClipboard(None).ok()?;
        let r = GetClipboardData(13).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let n = (0..GlobalSize(g) / 2).take_while(|i| *p.add(*i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        });
        let _ = CloseClipboard();
        r
    }
}

pub fn set_clipboard(s: &str) {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    let v = wide(s);
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, v.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                p.copy_from_nonoverlapping(v.as_ptr(), v.len());
                let _ = GlobalUnlock(g);
                let _ = SetClipboardData(13, Some(HANDLE(g.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

/// Folder of the running program.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// Settings, added skins, fonts and wallpapers.
pub fn data_dir() -> PathBuf {
    std::env::var_os("SENY_DATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Seny UI"))
}

pub fn log(s: &str) {
    use std::io::Write;
    let p = data_dir().join("log.txt");
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 400_000) {
        let _ = std::fs::remove_file(&p);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} {s}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

/// Wakes the main loop from any thread.
#[derive(Clone, Copy)]
pub struct Wake(pub HANDLE);
// SAFETY: event handles may be used from any thread.
unsafe impl Send for Wake {}
unsafe impl Sync for Wake {}
impl Wake {
    pub fn new() -> Self {
        Self(unsafe { windows::Win32::System::Threading::CreateEventW(None, false, false, None) }.unwrap_or_default())
    }
    pub fn set(&self) {
        unsafe {
            let _ = windows::Win32::System::Threading::SetEvent(self.0);
        }
    }
}
