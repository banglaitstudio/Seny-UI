//! Pictures and videos behind the desktop icons, on their own thread.

use crate::shared::{Msg, Shared};
use crate::win::*;
use image::AnimationDecoder;
use seny_core::config::Fit;
use seny_core::tiny_skia::Pixmap;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{implement, s, w, Error, Interface, Result, BOOL, BSTR, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, PartialEq, Debug)]
pub struct Target {
    pub r: RECT,
    pub path: Option<PathBuf>,
    /// Shown when a video cannot be played.
    pub poster: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub fit: Fit,
    pub dim: f32,
    pub volume: f32,
    pub speed: f32,
    /// 0 finds a way to draw by itself, 1 and up are the ways in order.
    pub layer: u8,
}

pub enum Cmd {
    Set(Vec<Target>, Look),
    Look(Look),
    /// One flag per display.
    Pause(Vec<bool>),
    /// Explorer restarted.
    Reattach,
    Stop,
}

pub const VIDEO: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "wmv", "avi"];
pub const IMAGE: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];

pub fn kind(p: &Path) -> Option<bool> {
    let e = p.extension()?.to_string_lossy().to_lowercase();
    if VIDEO.contains(&e.as_str()) { Some(true) } else { IMAGE.contains(&e.as_str()).then_some(false) }
}

/// Hands the wallpaper thread something to do and wakes it.
pub fn send(tx: &std::sync::mpsc::Sender<Cmd>, tid: &AtomicU32, c: Cmd) {
    let _ = tx.send(c);
    let t = tid.load(Ordering::Acquire);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}

thread_local! {
    /// Bitmaps the paint handler copies from.
    static PAINT: RefCell<HashMap<isize, Dib>> = RefCell::new(HashMap::new());
    /// How much black goes over stills, 0 to 255.
    static DIM: Cell<u8> = const { Cell::new(0) };
}

struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
    w: i32,
    h: i32,
    /// Kept for later only: the graphics card shows it, WM_PAINT must not.
    composed: bool,
}

impl Dib {
    fn new(w: i32, h: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            SelectObject(dc, bmp.into());
            Some(Self { dc, bmp, bits: bits as *mut u8, w, h, composed: false })
        }
    }
    /// A copy at an eighth of the size, for the glass.
    fn small(&mut self) -> Option<Pixmap> {
        let (w, h) = (self.w, self.h);
        let p = from_bgra(self.px(), w as u32, h as u32, true)?;
        seny_core::gfx::shrink(p.as_ref(), (w / 8).max(8) as u32, (h / 8).max(8) as u32)
    }
    fn px(&mut self) -> &mut [u8] {
        // SAFETY: the section is w * h * 4 bytes and lives as long as self.
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bmp.into());
        }
    }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                PAINT.with(|p| {
                    if let Some(d) = p.borrow().get(&(h.0 as isize)).filter(|d| !d.composed) {
                        let _ = BitBlt(dc, 0, 0, d.w, d.h, Some(d.dc), 0, 0, SRCCOPY);
                        if DIM.get() > 0 {
                            shade(dc, d.w, d.h, DIM.get());
                        }
                    }
                });
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

/// Lays see-through black over a finished picture.
unsafe fn shade(dc: HDC, w: i32, h: i32, a: u8) {
    if let Some(black) = Dib::new(1, 1) {
        let f = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: a, AlphaFormat: 0 };
        unsafe {
            let _ = AlphaBlend(dc, 0, 0, w, h, black.dc, 0, 0, 1, 1, f);
        }
    }
}

/// Ways to put a picture between the Windows wallpaper and the icons. Which one
/// Windows really draws depends on its version, so they are tried in turn.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    /// DirectComposition in a child window right below the icons.
    Compose,
    /// The same, inside the layer that carries the Windows wallpaper.
    Inside,
    /// Ordinary drawing in a see-through child window.
    Layered,
    /// Ordinary drawing in an ordinary child window.
    Plain,
    /// A window of its own in front of the desktop. Hides icons, so only without them.
    Front,
}

/// Where wallpaper windows belong.
struct Host {
    parent: HWND,
    /// Icons and wallpaper share one parent; ours has to sit right below this one.
    icons: Option<HWND>,
    /// The layer with the Windows wallpaper, next to the icons (Windows 11 24H2 and later).
    layer: Option<HWND>,
    raised: bool,
    ways: Vec<Way>,
    /// Made by us because there was no desktop.
    own: bool,
}

impl Drop for Host {
    fn drop(&mut self) {
        if self.own {
            unsafe {
                let _ = DestroyWindow(self.parent);
            }
        }
    }
}

/// The desktop, once Explorer has put its icons in.
fn desktop_ready() -> bool {
    unsafe { FindWindowW(w!("Progman"), None).is_ok_and(|h| !h.is_invalid()) && crate::shell::desktop_host().is_some_and(|h| child(h, w!("SHELLDLL_DefView")).is_some()) }
}

/// A back window of our own, for shells that have no desktop window.
fn own_host() -> Option<Host> {
    let v = |i| unsafe { GetSystemMetrics(i) };
    let (x, y, w, h) = (v(SM_XVIRTUALSCREEN), v(SM_YVIRTUALSCREEN), v(SM_CXVIRTUALSCREEN), v(SM_CYVIRTUALSCREEN));
    unsafe {
        let p = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, w!("SenyWallpaper"), PCWSTR::null(), WS_POPUP | WS_CLIPCHILDREN, x, y, w, h, None, None, Some(GetModuleHandleW(None).ok()?.into()), None).ok()?;
        let _ = SetWindowPos(p, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        Some(Host { parent: p, icons: None, layer: None, raised: false, ways: vec![Way::Plain], own: true })
    }
}

fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

fn child(p: HWND, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(Some(p), None, class, None).ok().filter(|h| !h.is_invalid()) }
}

/// Direct children, topmost first.
fn children(p: HWND) -> Vec<HWND> {
    let mut v = vec![];
    let mut c = unsafe { GetWindow(p, GW_CHILD).ok() };
    while let Some(h) = c.filter(|h| !h.is_invalid() && v.len() < 64) {
        v.push(h);
        c = unsafe { GetWindow(h, GW_HWNDNEXT).ok() };
    }
    v
}

fn raised(prog: HWND) -> bool {
    unsafe { GetWindowLongPtrW(prog, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0 }
}

/// Explorer also keeps tiny helper windows of the same class; the wallpaper is a big one.
fn is_layer(h: HWND) -> bool {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(h, &mut r) };
    r.right >= unsafe { GetSystemMetrics(SM_CXSCREEN) } / 2 && class_of(h) == "WorkerW"
}

/// Up to 23H2: the window behind the one that carries the icons. With `split`,
/// only once Explorer has moved the icons out of Progman.
fn classic_layer(split: bool) -> Option<HWND> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let (out, split) = unsafe { &mut *(l.0 as *mut (HWND, bool)) };
        if child(h, w!("SHELLDLL_DefView")).is_some() && (!*split || class_of(h) == "WorkerW") {
            if let Ok(n) = unsafe { FindWindowExW(None, Some(h), w!("WorkerW"), None) } {
                if !n.is_invalid() {
                    *out = n;
                }
            }
        }
        true.into()
    }
    let mut x = (HWND::default(), split);
    let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut x as *mut _ as isize)) };
    (!x.0.is_invalid()).then_some(x.0)
}

fn find_host() -> Option<Host> {
    unsafe {
        let Ok(prog) = FindWindowW(w!("Progman"), None) else { return own_host() };
        let layer = || children(prog).into_iter().find(|h| is_layer(*h));
        let done = || if raised(prog) { layer().is_some() } else { classic_layer(true).is_some() };
        // Asks Explorer for a layer between wallpaper and icons. Asking again when
        // there is one can take it away, and it may need a moment to appear.
        if !done() {
            SendMessageTimeoutW(prog, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
            let t = Instant::now();
            while !done() && t.elapsed().as_millis() < 1500 {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let icons = child(prog, w!("SHELLDLL_DefView"));
        let h = if raised(prog) && icons.is_some() {
            let layer = layer();
            let ways = if layer.is_some() { vec![Way::Compose, Way::Inside, Way::Layered, Way::Front] } else { vec![Way::Compose, Way::Layered, Way::Front] };
            Host { parent: prog, icons, layer, raised: true, ways, own: false }
        } else if let Some(w) = classic_layer(false) {
            Host { parent: w, icons: None, layer: None, raised: false, ways: vec![Way::Plain, Way::Compose, Way::Front], own: false }
        } else {
            Host { parent: prog, icons, layer: None, raised: false, ways: vec![Way::Layered, Way::Compose, Way::Front], own: false }
        };
        Some(h)
    }
}

/// Whether anybody would miss the icons.
fn icons_shown() -> bool {
    let Some(list) = crate::shell::desktop_host().and_then(|h| child(h, w!("SHELLDLL_DefView"))).and_then(|v| child(v, w!("SysListView32"))) else { return false };
    const LVM_GETITEMCOUNT: u32 = 0x1004;
    let mut n = 1usize;
    unsafe {
        SendMessageTimeoutW(list, LVM_GETITEMCOUNT, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut n));
        IsWindowVisible(list).as_bool() && n > 0
    }
}

/// The desktop's window tree, for the log.
fn tree(host: &Host) -> String {
    let mut v = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    let _ = unsafe { GetVersionExW(&mut v) };
    let one = |h: HWND| {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(h, &mut r);
            let (ex, on) = (GetWindowLongPtrW(h, GWL_EXSTYLE) as u32, IsWindowVisible(h).as_bool());
            format!("{} {:x} ex {ex:x} {},{} {}x{}{}", class_of(h), h.0 as usize, r.left, r.top, r.right - r.left, r.bottom - r.top, if on { "" } else { " hidden" })
        }
    };
    let kids: Vec<String> = children(host.parent).into_iter().map(one).collect();
    format!("Windows build {}, {} desktop, {} > [{}]", v.dwBuildNumber, if host.raised { "raised" } else { "classic" }, one(host.parent), kids.join(" | "))
}

/// `src` cropped or padded into `dst`, as shares of the picture and pixels of the window.
fn frame(fit: Fit, iw: f32, ih: f32, ww: f32, wh: f32) -> ([f32; 4], [f32; 4]) {
    let (iw, ih) = (iw.max(1.0), ih.max(1.0));
    match fit {
        Fit::Stretch => ([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, ww, wh]),
        Fit::Fill => {
            let k = (ww / iw).max(wh / ih);
            let (sw, sh) = (ww / k / iw, wh / k / ih);
            ([(1.0 - sw) / 2.0, (1.0 - sh) / 2.0, (1.0 + sw) / 2.0, (1.0 + sh) / 2.0], [0.0, 0.0, ww, wh])
        }
        Fit::Fit | Fit::Center => {
            let k = if fit == Fit::Fit { (ww / iw).min(wh / ih) } else { 1.0 };
            let (sw, sh) = ((ww / (iw * k)).min(1.0), (wh / (ih * k)).min(1.0));
            let (dw, dh) = ((iw * k).min(ww), (ih * k).min(wh));
            (
                [(1.0 - sw) / 2.0, (1.0 - sh) / 2.0, (1.0 + sw) / 2.0, (1.0 + sh) / 2.0],
                [(ww - dw) / 2.0, (wh - dh) / 2.0, (ww + dw) / 2.0, (wh + dh) / 2.0],
            )
        }
    }
}

struct Gpu {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    /// Missing on Windows N editions without the media pack.
    media: Option<Media>,
}

struct Media {
    mf: Mf,
    mgr: IMFDXGIDeviceManager,
    engines: IMFMediaEngineClassFactory,
}

impl Gpu {
    fn new() -> Result<Self> {
        unsafe {
            let mut last = E_FAIL.into();
            let video = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
            for (kind, flags) in [(D3D_DRIVER_TYPE_HARDWARE, video), (D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT), (D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT)] {
                let (mut dev, mut ctx) = (None, None);
                let r = D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx));
                if let Err(e) = r {
                    last = e;
                    continue;
                }
                let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
                // Media Foundation decodes on its own threads.
                let _ = dev.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
                let factory: IDXGIFactory2 = dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
                let media = Media::new(&dev).map_err(|e| log(&format!("no video support: {e}"))).ok();
                return Ok(Self { dev, ctx, factory, media });
            }
            Err(last)
        }
    }

    fn texture(&self, w: u32, h: u32, staging: bool) -> Result<ID3D11Texture2D> {
        let d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: if staging { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
            BindFlags: if staging { 0 } else { (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32 },
            CPUAccessFlags: if staging { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let mut t = None;
        unsafe { self.dev.CreateTexture2D(&d, None, Some(&mut t))? };
        t.ok_or_else(|| E_FAIL.into())
    }
}

impl Media {
    fn new(dev: &ID3D11Device) -> Result<Self> {
        unsafe {
            let mf = Mf::load()?;
            (mf.startup)(MF_VERSION, MFSTARTUP_FULL).ok()?;
            let (mut token, mut raw) = (0, std::ptr::null_mut());
            (mf.manager)(&mut token, &mut raw).ok()?;
            let mgr = IMFDXGIDeviceManager::from_raw(raw);
            mgr.ResetDevice(dev, token)?;
            let engines = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_ALL)?;
            Ok(Self { mf, mgr, engines })
        }
    }
}

/// What the graphics card puts into one of our windows.
struct Surface {
    chain: IDXGISwapChain,
    back: ID3D11Texture2D,
    comp: Option<Comp>,
}

/// The DirectComposition objects have to live as long as the picture shows.
struct Comp {
    dev: IDCompositionDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    fade: Option<IDCompositionEffectGroup>,
}

impl Surface {
    fn new(g: &Gpu, h: HWND, w: u32, hh: u32, compose: bool) -> Result<Self> {
        unsafe {
            if !compose {
                // The older copy model is the one see-through desktop children can receive.
                let sd = DXGI_SWAP_CHAIN_DESC {
                    BufferDesc: DXGI_MODE_DESC { Width: w, Height: hh, Format: DXGI_FORMAT_B8G8R8A8_UNORM, ..Default::default() },
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 1,
                    OutputWindow: h,
                    Windowed: true.into(),
                    SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
                    Flags: 0,
                };
                let mut chain = None;
                g.factory.CreateSwapChain(&g.dev, &sd, &mut chain).ok()?;
                let chain: IDXGISwapChain = chain.ok_or(E_FAIL)?;
                let _ = g.factory.MakeWindowAssociation(h, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES);
                let back = chain.GetBuffer(0)?;
                return Ok(Self { chain, back, comp: None });
            }
            let sd = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: hh,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let chain = g.factory.CreateSwapChainForComposition(&g.dev, &sd, None)?;
            let dev: IDCompositionDevice = DCompositionCreateDevice(&g.dev.cast::<IDXGIDevice>()?)?;
            let target = dev.CreateTargetForHwnd(h, true)?;
            let visual = dev.CreateVisual()?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            // Without this the picture simply appears instead of fading in.
            let fade = dev.CreateEffectGroup().ok().filter(|e| e.SetOpacity2(0.0).is_ok() && visual.SetEffect(e).is_ok());
            dev.Commit()?;
            let back = chain.GetBuffer(0)?;
            Ok(Self { chain: chain.cast()?, back, comp: Some(Comp { dev, _target: target, visual, fade }) })
        }
    }

    fn present(&self) {
        let r = unsafe { self.chain.Present(0, DXGI_PRESENT(0)) };
        if r.is_err() {
            log(&format!("present: {r:?}"));
        }
    }

    /// Shows a finished picture, darkened on the way.
    fn put(&self, g: &Gpu, px: &[u8], w: i32, dim: u8) {
        let k = 255 - dim as u32;
        let dark: Vec<u8>;
        let px = if dim == 0 {
            px
        } else {
            dark = px.chunks_exact(4).flat_map(|c| [(c[0] as u32 * k / 255) as u8, (c[1] as u32 * k / 255) as u8, (c[2] as u32 * k / 255) as u8, 255]).collect();
            &dark
        };
        unsafe { g.ctx.UpdateSubresource(&self.back, 0, None, px.as_ptr() as *const c_void, w as u32 * 4, 0) };
        self.present();
    }

    fn opacity(&self, k: f32) {
        let Some(c) = &self.comp else { return };
        unsafe {
            if let Some(f) = &c.fade {
                let _ = f.SetOpacity2(k);
                if k >= 1.0 {
                    // Windows can show a visual without effects at no cost.
                    let _ = c.visual.SetEffect(None::<&IDCompositionEffect>);
                }
            }
            let _ = c.dev.Commit();
        }
    }
}

/// Media Foundation, looked up at run time: Windows N editions come without it,
/// and Seny should still start there and show stills.
struct Mf {
    startup: unsafe extern "system" fn(u32, u32) -> HRESULT,
    manager: unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT,
    attributes: unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT,
}

impl Mf {
    fn load() -> Result<Self> {
        unsafe {
            let l = LoadLibraryW(w!("mfplat.dll"))?;
            let f = |n: PCSTR| GetProcAddress(l, n).ok_or(Error::from(E_NOTIMPL));
            Ok(Self {
                startup: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(u32, u32) -> HRESULT>(f(s!("MFStartup"))?),
                manager: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(*mut u32, *mut *mut c_void) -> HRESULT>(f(s!("MFCreateDXGIDeviceManager"))?),
                attributes: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT>(f(s!("MFCreateAttributes"))?),
            })
        }
    }
}

fn ink(back: &ID3D11Texture2D) -> Result<(ID2D1RenderTarget, ID2D1SolidColorBrush)> {
    unsafe {
        let f: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let p = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            ..Default::default()
        };
        let t = f.CreateDxgiSurfaceRenderTarget(&back.cast::<IDXGISurface>()?, &p)?;
        let b = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, None)?;
        Ok((t, b))
    }
}

/// Counts engine events for the wallpaper thread to pick up.
#[implement(IMFMediaEngineNotify)]
struct Notify {
    ready: Arc<AtomicU32>,
    error: Arc<AtomicU32>,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _p1: usize, p2: u32) -> Result<()> {
        match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => self.ready.store(1, Ordering::Release),
            MF_MEDIA_ENGINE_EVENT_ERROR => self.error.store(p2.max(1), Ordering::Release),
            _ => {}
        }
        Ok(())
    }
}

struct Video {
    eng: IMFMediaEngine,
    /// Draws the darkening onto each frame.
    ink: Option<(ID2D1RenderTarget, ID2D1SolidColorBrush)>,
    redraw: bool,
    small: ID3D11Texture2D,
    read: ID3D11Texture2D,
    sw: u32,
    sh: u32,
    ready: Arc<AtomicU32>,
    error: Arc<AtomicU32>,
    started: bool,
    drawn: bool,
    paused: bool,
    since: Instant,
    poster: Instant,
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe {
            let _ = self.eng.Shutdown();
        }
    }
}

struct Gif {
    path: PathBuf,
    frames: image::Frames<'static>,
    next: Instant,
    shown: bool,
}

enum Kind {
    Still,
    Video(Box<Video>),
    Gif(Gif),
}

/// One of our windows and what draws into it.
struct Pane {
    hwnd: HWND,
    surf: Option<Surface>,
}

impl Drop for Pane {
    fn drop(&mut self) {
        PAINT.with(|p| p.borrow_mut().remove(&(self.hwnd.0 as isize)));
        self.surf = None;
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Pane {
    /// Hands a finished picture to the window.
    fn fill(&self, g: Option<&Gpu>, mut d: Dib) {
        if let (Some(s), Some(g)) = (&self.surf, g) {
            let w = d.w;
            s.put(g, d.px(), w, DIM.get());
            d.composed = s.comp.is_some();
        }
        PAINT.with(|p| p.borrow_mut().insert(self.hwnd.0 as isize, d));
        self.repaint();
    }

    fn repaint(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// The same picture with another darkness.
    fn redo(&self, g: Option<&Gpu>) {
        if let (Some(s), Some(g)) = (&self.surf, g) {
            PAINT.with(|p| {
                if let Some(d) = p.borrow_mut().get_mut(&(self.hwnd.0 as isize)) {
                    let w = d.w;
                    s.put(g, d.px(), w, DIM.get());
                }
            });
        }
        self.repaint();
    }
}

struct Screen {
    // Declared before the pane: playback has to end before its window goes.
    kind: Kind,
    pane: Pane,
    t: Target,
    fade: Option<Instant>,
    paused: bool,
    /// An eighth of the size, to compare with what is really on the screen.
    small: Option<Pixmap>,
    /// The previous wallpaper stays until this one has faded in.
    old: Vec<Pane>,
}

/// Looks at the screen to find out whether the wallpaper is there.
#[derive(Default)]
struct Probe {
    due: Option<Instant>,
    miss: u8,
    /// Ways that were tried since the last success.
    tried: usize,
    noted: bool,
    /// Seen on the screen before. A miss after that is more likely an odd picture
    /// than a wrong way of drawing, so the way stays.
    proven: bool,
    /// Every way was tried without luck. Not again until something changes.
    gave_up: bool,
}

struct Walls {
    sh: Arc<Shared>,
    gpu: Option<Gpu>,
    host: Option<Host>,
    look: Look,
    v: Vec<Screen>,
    /// Position in the host's list of ways.
    way: usize,
    probe: Probe,
}

/// Remembers which way worked, so the next start does not have to search.
fn way_file() -> PathBuf {
    data_dir().join("wallpaper-method.txt")
}

impl Walls {
    fn way(&self) -> Way {
        self.host.as_ref().and_then(|h| h.ways.get(self.way)).copied().unwrap_or(Way::Plain)
    }

    fn attach(&mut self) {
        self.host = find_host();
        let Some(h) = &self.host else { return };
        let saved = std::fs::read_to_string(way_file()).unwrap_or_default();
        self.way = match self.look.layer {
            0 => h.ways.iter().position(|w| saved.trim() == format!("{} {w:?}", h.raised)).unwrap_or(0),
            n => (n as usize - 1).min(h.ways.len() - 1),
        };
        self.probe = Probe::default();
        log(&format!("desktop: {}; drawing with {:?}", tree(h), self.way()));
    }

    /// A window of ours in the desktop tree, below the icons, still hidden.
    fn window(&self, r: &RECT) -> Result<HWND> {
        let host = self.host.as_ref().ok_or(E_FAIL)?;
        let way = self.way();
        let (w, hh) = (r.right - r.left, r.bottom - r.top);
        let class = w!("SenyWallpaper");
        unsafe {
            let hi = Some(GetModuleHandleW(None)?.into());
            let ex = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            if way == Way::Front {
                let h = CreateWindowExW(ex | WS_EX_LAYERED | WS_EX_TRANSPARENT, class, PCWSTR::null(), WS_POPUP, r.left, r.top, w, hh, None, None, hi, None)?;
                SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?;
                return Ok(h);
            }
            let parent = if way == Way::Inside { host.layer.ok_or(E_FAIL)? } else { host.parent };
            let ex = ex | match way {
                Way::Compose | Way::Inside => WS_EX_NOREDIRECTIONBITMAP,
                Way::Layered => WS_EX_LAYERED,
                _ => WINDOW_EX_STYLE(0),
            };
            let mut p = [POINT { x: r.left, y: r.top }];
            MapWindowPoints(None, Some(parent), &mut p);
            // Nothing clips a composed picture, and the icons are drawn over it anyway.
            let style = if matches!(way, Way::Compose | Way::Inside) { WS_CHILD } else { WS_CHILD | WS_CLIPSIBLINGS };
            // Created in place where Windows lets us, otherwise moved in afterwards.
            let mut made = Err(E_FAIL.into());
            if way != Way::Layered {
                made = CreateWindowExW(ex, class, PCWSTR::null(), style, p[0].x, p[0].y, w, hh, Some(parent), None, hi, None);
            }
            let h = match made {
                Ok(h) => h,
                Err(_) => {
                    let h = CreateWindowExW(ex, class, PCWSTR::null(), WS_POPUP, r.left, r.top, w, hh, None, None, hi, None)?;
                    if way == Way::Layered {
                        // Before SetParent: a raised desktop only draws children that are already layered.
                        SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?;
                    }
                    SetWindowLongPtrW(h, GWL_STYLE, style.0 as isize);
                    if let Err(e) = SetParent(h, Some(parent)) {
                        let _ = DestroyWindow(h);
                        return Err(e);
                    }
                    h
                }
            };
            let after = if way == Way::Inside { HWND_TOP } else { host.icons.unwrap_or(HWND_TOP) };
            let _ = SetWindowPos(h, Some(after), p[0].x, p[0].y, w, hh, SWP_NOACTIVATE);
            Ok(h)
        }
    }

    /// Keeps the order icons, ours, Windows wallpaper. Explorer likes to put its
    /// layer back on top when it makes a new one.
    fn restack(&self) {
        let Some(host) = &self.host else { return };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let ours: Vec<HWND> = self.v.iter().flat_map(|s| s.old.iter().map(|p| p.hwnd).chain([s.pane.hwnd])).collect();
        unsafe {
            if self.way() == Way::Front {
                let Some(desk) = crate::shell::desktop_host() else { return };
                for h in ours {
                    // Walks up from the desktop to the first window that is not ours.
                    let mut p = GetWindow(desk, GW_HWNDPREV).ok().filter(|p| !p.is_invalid());
                    if p == Some(h) {
                        continue;
                    }
                    while p.is_some_and(|x| class_of(x) == "SenyWallpaper") {
                        p = GetWindow(p.unwrap_or_default(), GW_HWNDPREV).ok().filter(|p| !p.is_invalid());
                    }
                    if std::env::var_os("SENY_DEBUG").is_some() {
                        log(&format!("front window goes below {:?}", p.map(class_of)));
                    }
                    if let Some(p) = p {
                        let _ = SetWindowPos(h, Some(p), 0, 0, 0, 0, flags | SWP_NOOWNERZORDER);
                    }
                }
                return;
            }
            let Some(icons) = host.icons.filter(|_| self.way() != Way::Inside) else { return };
            let kids = children(host.parent);
            let at = |h: HWND| kids.iter().position(|k| *k == h);
            let top = at(icons);
            let layers: Vec<HWND> = kids.iter().copied().filter(|h| is_layer(*h)).collect();
            let wrong = ours.iter().any(|h| at(*h) < top || layers.iter().any(|l| at(*l) < at(*h)));
            if wrong {
                for h in &ours {
                    let _ = SetWindowPos(*h, Some(icons), 0, 0, 0, 0, flags);
                }
                for l in layers {
                    let _ = SetWindowPos(l, Some(HWND_BOTTOM), 0, 0, 0, 0, flags);
                }
                log(&format!("put the wallpaper back in order: {}", tree(host)));
            }
        }
    }

    fn still(&self, pane: &Pane, idx: usize, path: &Path, w: i32, hh: i32) -> std::result::Result<Option<Pixmap>, String> {
        let im = image::ImageReader::open(path).map_err(|e| e.to_string())?.with_guessed_format().map_err(|e| e.to_string())?.decode().map_err(|e| e.to_string())?;
        let mut d = Dib::new(w, hh).ok_or("out of memory")?;
        paint_image(&im, &mut d, self.look.fit, true);
        let small = self.poster_from(idx, &mut d);
        pane.fill(self.gpu.as_ref(), d);
        Ok(small)
    }

    /// A still for a video Windows cannot play, and a word about why.
    fn stand_in(&self, pane: &Pane, idx: usize, t: &Target) -> Option<Pixmap> {
        let (w, hh) = (t.r.right - t.r.left, t.r.bottom - t.r.top);
        let path = t.path.as_ref()?;
        let mut small = t.poster.as_ref().and_then(|p| self.still(pane, idx, p, w, hh).ok()).flatten();
        if small.is_none() {
            if let (Some(p), Some(mut d)) = (crate::tasks::thumbnail(path), Dib::new(w, hh)) {
                if let Some(im) = image::RgbaImage::from_raw(p.width(), p.height(), p.data().to_vec()) {
                    paint_image(&image::DynamicImage::ImageRgba8(im), &mut d, self.look.fit, true);
                    small = self.poster_from(idx, &mut d);
                    pane.fill(self.gpu.as_ref(), d);
                }
            }
        }
        let n = path.file_name().unwrap_or_default().to_string_lossy();
        self.sh.send(Msg::WallNote(format!("Windows could not play {n}, so it shows as a still. H.264 MP4 works best")));
        small
    }

    fn poster_from(&self, idx: usize, d: &mut Dib) -> Option<Pixmap> {
        let p = d.small()?;
        self.sh.send(Msg::Poster(idx, p.clone()));
        Some(p)
    }

    fn video(&self, s: &Surface, path: &Path, w: u32, hh: u32) -> Result<Video> {
        let g = self.gpu.as_ref().ok_or(E_FAIL)?;
        let m = g.media.as_ref().ok_or(E_NOTIMPL)?;
        unsafe {
            let (sw, sh) = ((w / 8).max(8), (hh / 8).max(8));
            let (ready, error) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
            let cb: IMFMediaEngineNotify = Notify { ready: ready.clone(), error: error.clone() }.into();
            let mut raw = std::ptr::null_mut();
            (m.mf.attributes)(&mut raw, 4).ok()?;
            let a = IMFAttributes::from_raw(raw);
            a.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &cb)?;
            a.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &m.mgr)?;
            a.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let eng = m.engines.CreateInstance(0, &a)?;
            let now = Instant::now();
            let ink = ink(&s.back).map_err(|e| log(&format!("darken: {e}"))).ok();
            let v = Video {
                ink, redraw: false, small: g.texture(sw, sh, false)?, read: g.texture(sw, sh, true)?, sw, sh, ready, error,
                started: false, drawn: false, paused: false, since: now, poster: now - Duration::from_secs(9), eng,
            };
            let _ = v.eng.SetLoop(true);
            let _ = v.eng.SetMuted(self.look.volume <= 0.0);
            let _ = v.eng.SetVolume(self.look.volume as f64);
            v.eng.SetSource(&BSTR::from(path.to_string_lossy().as_ref()))?;
            // Setting the source already starts loading; some versions object to a second request.
            let _ = v.eng.Load();
            Ok(v)
        }
    }

    /// The window and the drawing surface for one display.
    fn pane(&mut self, r: &RECT, video: bool) -> Result<Pane> {
        let compose = matches!(self.way(), Way::Compose | Way::Inside);
        if (compose || video) && self.gpu.is_none() {
            match Gpu::new() {
                Ok(g) => self.gpu = Some(g),
                Err(e) if compose => return Err(e),
                Err(e) => log(&format!("graphics: {e}")),
            }
        }
        let mut p = Pane { hwnd: self.window(r)?, surf: None };
        if let (true, Some(g)) = (compose || video, &self.gpu) {
            match Surface::new(g, p.hwnd, (r.right - r.left) as u32, (r.bottom - r.top) as u32, compose) {
                Ok(s) => p.surf = Some(s),
                Err(e) if compose => return Err(e),
                Err(e) => log(&format!("video surface: {e}")),
            }
        }
        Ok(p)
    }

    /// False when this way of drawing does not work at all.
    fn show(&mut self, idx: usize, t: Target) -> bool {
        let (w, h) = (t.r.right - t.r.left, t.r.bottom - t.r.top);
        let Some(path) = t.path.clone() else { return true };
        let video = kind(&path) == Some(true);
        let pane = match self.pane(&t.r, video) {
            Ok(p) => p,
            Err(e) => {
                log(&format!("wallpaper with {:?}: {e}", self.way()));
                return false;
            }
        };
        let mut k = Kind::Still;
        let mut small = None;
        if video {
            match pane.surf.as_ref().ok_or(Error::from(E_FAIL)).and_then(|s| self.video(s, &path, w as u32, h as u32)) {
                Ok(v) => k = Kind::Video(Box::new(v)),
                Err(e) => {
                    log(&format!("video {}: {e}", path.display()));
                    small = self.stand_in(&pane, idx, &t);
                }
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) {
            match open_gif(&path) {
                Ok(f) => k = Kind::Gif(Gif { path: path.clone(), frames: f, next: Instant::now(), shown: false }),
                Err(e) => log(&format!("gif {}: {e}", path.display())),
            }
        } else {
            match self.still(&pane, idx, &path, w, h) {
                Ok(s) => small = s,
                Err(e) => log(&format!("picture {}: {e}", path.display())),
            }
        }
        let fade = matches!(k, Kind::Still).then(Instant::now);
        let mut old = vec![];
        if let Some(s) = (idx < self.v.len()).then(|| self.v.remove(idx)) {
            old = s.old;
            old.push(s.pane);
        }
        self.v.insert(idx.min(self.v.len()), Screen { kind: k, pane, t, fade, paused: false, small, old });
        self.probe.due = Some(Instant::now() + Duration::from_millis(1200));
        self.probe.miss = 0;
        true
    }

    /// Goes on to the next way. False when all have been tried.
    fn advance(&mut self) -> bool {
        let Some(h) = &self.host else { return false };
        if self.look.layer != 0 {
            return false;
        }
        let n = h.ways.len();
        loop {
            self.probe.tried += 1;
            if self.probe.tried >= n {
                return false;
            }
            self.way = (self.way + 1) % n;
            if self.way() != Way::Front || !icons_shown() {
                return true;
            }
        }
    }

    /// Shows everything again, with another way if this one fails.
    fn rebuild(&mut self, ts: Vec<Target>) {
        loop {
            self.clear();
            if ts.iter().enumerate().all(|(i, t)| self.show(i, t.clone())) {
                break;
            }
            if !self.advance() {
                break;
            }
        }
        self.apply();
    }

    fn dim(&mut self) {
        let a = (self.look.dim * 255.0) as u8;
        if DIM.replace(a) != a {
            for s in &mut self.v {
                if let Kind::Video(v) = &mut s.kind {
                    v.redraw = true;
                } else {
                    s.pane.redo(self.gpu.as_ref());
                }
            }
        }
    }

    fn clear(&mut self) {
        self.v.clear();
        // Lets the normal Windows wallpaper show again at once.
        if let Some(h) = &self.host {
            unsafe {
                let _ = InvalidateRect(Some(h.parent), None, true);
            }
        }
    }

    fn set(&mut self, ts: Vec<Target>, look: Look) {
        let relook = look.fit != self.look.fit;
        let method = look.layer != self.look.layer;
        self.look = look;
        DIM.set((look.dim * 255.0) as u8);
        if method || self.stale() {
            self.v.clear();
            self.attach();
        }
        let same_screens = self.v.len() == ts.len() && self.v.iter().zip(&ts).all(|(a, b)| a.t.r == b.r) && ts.iter().all(|t| t.path.is_some());
        if !same_screens {
            self.clear();
        }
        for (i, t) in ts.iter().enumerate() {
            if t.path.is_none() || (!relook && self.v.get(i).is_some_and(|s| s.t == *t)) {
                continue;
            }
            if !self.show(i, t.clone()) {
                if self.advance() {
                    self.rebuild(ts.clone());
                }
                break;
            }
        }
        self.apply();
    }

    fn apply(&mut self) {
        for s in &self.v {
            if let Kind::Video(v) = &s.kind {
                unsafe {
                    let _ = v.eng.SetMuted(self.look.volume <= 0.0);
                    let _ = v.eng.SetVolume(self.look.volume as f64);
                    let _ = v.eng.SetDefaultPlaybackRate(self.look.speed as f64);
                    let _ = v.eng.SetPlaybackRate(self.look.speed as f64);
                }
            }
        }
    }

    /// Advances everything and says how long to sleep.
    fn tick(&mut self) -> u32 {
        let mut wait = if self.v.is_empty() { 1500u32 } else { 1000 };
        let look = self.look;
        let mut failed = vec![];
        for (idx, s) in self.v.iter_mut().enumerate() {
            let (w, h) = ((s.t.r.right - s.t.r.left) as f32, (s.t.r.bottom - s.t.r.top) as f32);
            match &mut s.kind {
                Kind::Still => {}
                Kind::Gif(g) => {
                    if s.paused && g.shown {
                        continue;
                    }
                    let now = Instant::now();
                    if now >= g.next {
                        let f = g.frames.next().or_else(|| {
                            g.frames = open_gif(&g.path).ok()?;
                            g.frames.next()
                        });
                        if let Some(Ok(f)) = f {
                            let (n, d) = f.delay().numer_denom_ms();
                            g.next = now + Duration::from_millis((n / d.max(1)).clamp(20, 2000) as u64);
                            let im = image::DynamicImage::ImageRgba8(f.into_buffer());
                            if let Some(mut d) = Dib::new(w as i32, h as i32) {
                                paint_image(&im, &mut d, look.fit, false);
                                if !g.shown {
                                    if let Some(p) = d.small() {
                                        s.small = Some(p.clone());
                                        self.sh.send(Msg::Poster(idx, p));
                                    }
                                    g.shown = true;
                                    s.fade = Some(now);
                                }
                                s.pane.fill(self.gpu.as_ref(), d);
                            }
                        } else {
                            g.next = now + Duration::from_secs(5);
                        }
                    }
                    wait = wait.min(g.next.saturating_duration_since(Instant::now()).as_millis() as u32);
                }
                Kind::Video(v) => {
                    let e = v.error.load(Ordering::Acquire);
                    if e != 0 || (!v.drawn && v.since.elapsed().as_secs() > 12) {
                        failed.push((idx, e));
                        continue;
                    }
                    let Some(surf) = &s.pane.surf else { continue };
                    unsafe {
                        if !v.started && v.ready.load(Ordering::Acquire) == 1 {
                            v.started = true;
                            let _ = v.eng.SetPlaybackRate(look.speed as f64);
                            let _ = v.eng.Play();
                        }
                        // Keep playing until there is a first frame to show.
                        let want = s.paused && v.drawn;
                        if v.started && want != v.paused {
                            v.paused = want;
                            let _ = if want { v.eng.Pause() } else { v.eng.Play() };
                        }
                        if v.paused && !v.redraw && s.fade.is_none() {
                            continue;
                        }
                        // Looping is built in, but not every codec honours it.
                        if v.started && v.eng.IsEnded().as_bool() {
                            let _ = v.eng.SetCurrentTime(0.0);
                            let _ = v.eng.Play();
                        }
                        wait = wait.min(if v.started { 6 } else { 40 });
                        let mut pts = 0i64;
                        let fresh = v.started && (Interface::vtable(&v.eng).OnVideoStreamTick)(v.eng.as_raw(), &mut pts) == S_OK;
                        if fresh || (v.redraw && v.drawn) {
                            v.redraw = false;
                            let (src, dst) = crop(&v.eng, look.fit, w, h);
                            match v.eng.TransferVideoFrame(&surf.back, Some(&src), &dst, Some(&BLACK)) {
                                Ok(()) => {
                                    if let (Some((t, b)), true) = (&v.ink, look.dim > 0.0) {
                                        b.SetOpacity(look.dim);
                                        t.BeginDraw();
                                        t.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }, b);
                                        let _ = t.EndDraw(None, None);
                                    }
                                    surf.present();
                                    if !v.drawn {
                                        v.drawn = true;
                                        s.fade = Some(Instant::now());
                                        self.probe.due = Some(Instant::now() + Duration::from_millis(1200));
                                    }
                                }
                                Err(e) if !v.drawn => {
                                    log(&format!("video frame: {e}"));
                                    failed.push((idx, e.code().0 as u32));
                                    continue;
                                }
                                Err(_) => {}
                            }
                            if v.poster.elapsed().as_millis() > 1500 {
                                v.poster = Instant::now();
                                if let Some(p) = self.gpu.as_ref().and_then(|g| glance(g, v, look.fit, w, h)) {
                                    s.small = Some(p.clone());
                                    self.sh.send(Msg::Poster(idx, p));
                                }
                            }
                        }
                    }
                }
            }
            if let Some(f) = s.fade {
                let comp = s.pane.surf.as_ref().is_some_and(|x| x.comp.is_some());
                let k = if comp { (f.elapsed().as_secs_f32() / 0.5).min(1.0) } else { 1.0 };
                unsafe {
                    if !IsWindowVisible(s.pane.hwnd).as_bool() {
                        let _ = ShowWindow(s.pane.hwnd, SW_SHOWNA);
                        s.pane.repaint();
                        if let (Kind::Video(_), Some(x)) = (&s.kind, &s.pane.surf) {
                            if !comp {
                                x.present();
                            }
                        }
                    }
                }
                if let Some(x) = &s.pane.surf {
                    x.opacity(1.0 - (1.0 - k).powi(2));
                }
                if k >= 1.0 {
                    s.fade = None;
                    s.old.clear();
                } else {
                    wait = wait.min(12);
                }
            }
        }
        for (i, e) in failed {
            let t = self.v[i].t.clone();
            log(&format!("video {} stopped with code {e:#010x}, showing a still instead", t.path.as_deref().unwrap_or(Path::new("")).display()));
            self.v[i].kind = Kind::Still;
            let small = self.stand_in(&self.v[i].pane, i, &t);
            self.v[i].small = small;
            self.v[i].fade = Some(Instant::now());
        }
        if let Some(d) = self.probe.due {
            if d <= Instant::now() {
                self.check();
            }
            if let Some(d) = self.probe.due {
                wait = wait.min(d.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
            }
        }
        wait
    }

    /// Looks at the screen itself: is our picture there?
    fn check(&mut self) {
        if self.v.is_empty() || self.v.iter().any(|s| s.fade.is_some() || matches!(&s.kind, Kind::Video(v) if !v.drawn)) {
            self.probe.due = (!self.v.is_empty()).then(|| Instant::now() + Duration::from_millis(400));
            return;
        }
        let Some(score) = self.score() else {
            // Windows cover the desktop. Look again later.
            self.probe.due = Some(Instant::now() + Duration::from_secs(3));
            return;
        };
        let way = self.way();
        if score >= 0.5 {
            log(&format!("the wallpaper is on the screen with {way:?}, {:.0}% match", score * 100.0));
            if let (0, Some(h)) = (self.look.layer, &self.host) {
                let _ = std::fs::write(way_file(), format!("{} {way:?}", h.raised));
            }
            if self.probe.noted {
                self.sh.send(Msg::WallNote(String::new()));
            }
            self.probe = Probe { proven: true, ..Probe::default() };
            return;
        }
        self.probe.miss += 1;
        if self.probe.miss < 3 {
            self.restack();
            self.probe.due = Some(Instant::now() + Duration::from_millis(500));
            return;
        }
        log(&format!("the wallpaper is not on the screen with {way:?}, {:.0}% match. {}", score * 100.0, self.host.as_ref().map(tree).unwrap_or_default()));
        if self.probe.proven || self.probe.gave_up {
            self.probe.due = None;
            return;
        }
        let ts: Vec<Target> = self.v.iter().map(|s| s.t.clone()).collect();
        if self.advance() {
            self.rebuild(ts);
            return;
        }
        // Nothing showed up, so stay with the one that should work.
        let noted = self.probe.noted;
        if self.look.layer == 0 && self.way != 0 {
            self.way = 0;
            self.rebuild(ts);
        }
        self.probe = Probe { noted: true, gave_up: true, ..Probe::default() };
        if !noted {
            self.sh.send(Msg::WallNote("Windows hides the wallpaper. Try another Method below, or restart the PC once".into()));
        }
    }

    /// Share of the free desktop that looks like our picture, or nothing if too little is free.
    fn score(&mut self) -> Option<f32> {
        let (look, g) = (self.look, self.gpu.as_ref());
        let (mut hit, mut all) = (0, 0);
        for s in &mut self.v {
            let r = s.t.r;
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let mut spots = vec![];
            for y in 0..14 {
                for x in 0..24 {
                    let p = POINT { x: r.left + w * (2 * x + 1) / 48, y: r.top + h * (2 * y + 1) / 28 };
                    let top = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
                    if matches!(class_of(top).as_str(), "Progman" | "WorkerW" | "SenyWallpaper") {
                        spots.push(p);
                    }
                }
            }
            if spots.len() < 12 {
                continue;
            }
            if let (Kind::Video(v), Some(g)) = (&s.kind, g) {
                if let Some(p) = glance(g, v, look.fit, w as f32, h as f32) {
                    s.small = Some(p);
                }
            }
            let Some(want) = &s.small else { continue };
            let Some(seen) = grab(r, 8) else { continue };
            let at = |m: &Pixmap, p: &POINT| {
                let (x, y) = ((p.x - r.left) as f32 / w as f32 * m.width() as f32, (p.y - r.top) as f32 / h as f32 * m.height() as f32);
                m.pixel((x as u32).min(m.width() - 1), (y as u32).min(m.height() - 1)).map(|c| [c.red() as f32, c.green() as f32, c.blue() as f32]).unwrap_or_default()
            };
            let pairs: Vec<_> = spots.iter().map(|p| (at(want, p).map(|c| c * (1.0 - look.dim)), at(&seen, p))).collect();
            let (h, n) = compare(&pairs);
            hit += h;
            all += n;
        }
        (all > 0).then(|| hit as f32 / all as f32)
    }

    /// Whether Explorer has changed the desktop under us.
    fn stale(&self) -> bool {
        let Some(h) = &self.host else { return true };
        unsafe {
            !IsWindow(Some(h.parent)).as_bool()
                || (h.own && desktop_ready())
                || h.icons.is_some_and(|i| !IsWindow(Some(i)).as_bool() || GetParent(i).ok() != Some(h.parent))
                || h.layer.is_some_and(|l| self.way() == Way::Inside && !IsWindow(Some(l)).as_bool())
                || self.v.iter().any(|s| !IsWindow(Some(s.pane.hwnd)).as_bool())
                || self.gpu.as_ref().is_some_and(|g| g.dev.GetDeviceRemovedReason().is_err())
        }
    }
}

const BLACK: MFARGB = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };

fn crop(eng: &IMFMediaEngine, fit: Fit, w: f32, h: f32) -> (MFVideoNormalizedRect, RECT) {
    let (mut iw, mut ih) = (0, 0);
    let _ = unsafe { eng.GetNativeVideoSize(Some(&mut iw), Some(&mut ih)) };
    let (a, b) = frame(fit, iw as f32, ih as f32, w, h);
    (MFVideoNormalizedRect { left: a[0], top: a[1], right: a[2], bottom: a[3] }, RECT { left: b[0] as i32, top: b[1] as i32, right: b[2] as i32, bottom: b[3] as i32 })
}

/// The current video frame at an eighth of the size.
fn glance(g: &Gpu, v: &Video, fit: Fit, w: f32, h: f32) -> Option<Pixmap> {
    let (src, d) = crop(&v.eng, fit, w, h);
    let (kx, ky) = (v.sw as f32 / w, v.sh as f32 / h);
    let dst = RECT { left: (d.left as f32 * kx) as i32, top: (d.top as f32 * ky) as i32, right: (d.right as f32 * kx) as i32, bottom: (d.bottom as f32 * ky) as i32 };
    unsafe { v.eng.TransferVideoFrame(&v.small, Some(&src), &dst, Some(&BLACK)).ok()? };
    read_back(&g.ctx, &v.small, &v.read, v.sw, v.sh)
}

/// How many spots agree. Colours may be shifted by HDR or a colour profile, so
/// the same pattern of light and dark counts as well.
fn compare(pairs: &[([f32; 3], [f32; 3])]) -> (usize, usize) {
    let n = pairs.len();
    let hit = pairs.iter().filter(|(a, b)| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() < 84.0).count();
    let luma = |c: &[f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let (ma, mb) = (pairs.iter().map(|p| luma(&p.0)).sum::<f32>() / n.max(1) as f32, pairs.iter().map(|p| luma(&p.1)).sum::<f32>() / n.max(1) as f32);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (a, b) in pairs {
        let (x, y) = (luma(a) - ma, luma(b) - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    let same = aa > n as f32 * 100.0 && bb > n as f32 * 25.0 && ab / (aa * bb).sqrt() > 0.85;
    (if same { n } else { hit }, n)
}

fn read_back(ctx: &ID3D11DeviceContext, t: &ID3D11Texture2D, s: &ID3D11Texture2D, w: u32, h: u32) -> Option<Pixmap> {
    unsafe {
        ctx.CopyResource(s, t);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(s, 0, D3D11_MAP_READ, 0, Some(&mut m)).ok()?;
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            v.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4));
        }
        ctx.Unmap(s, 0);
        from_bgra(&v, w, h, true)
    }
}

fn open_gif(p: &Path) -> std::result::Result<image::Frames<'static>, String> {
    let f = std::io::BufReader::new(std::fs::File::open(p).map_err(|e| e.to_string())?);
    Ok(image::codecs::gif::GifDecoder::new(f).map_err(|e| e.to_string())?.into_frames())
}

fn paint_image(im: &image::DynamicImage, d: &mut Dib, fit: Fit, fine: bool) {
    let (iw, ih) = (im.width() as f32, im.height() as f32);
    let (a, b) = frame(fit, iw, ih, d.w as f32, d.h as f32);
    let (dw, dh) = (((b[2] - b[0]).round() as u32).max(1), ((b[3] - b[1]).round() as u32).max(1));
    let (cx, cy) = ((a[0] * iw).max(0.0) as u32, (a[1] * ih).max(0.0) as u32);
    let (cw, ch) = ((((a[2] - a[0]) * iw).round() as u32).clamp(1, im.width() - cx), (((a[3] - a[1]) * ih).round() as u32).clamp(1, im.height() - cy));
    let c = im.crop_imm(cx, cy, cw, ch);
    let q = if fine { image::imageops::FilterType::CatmullRom } else { image::imageops::FilterType::Triangle };
    let c = if (cw, ch) == (dw, dh) { c.into_rgba8() } else { c.resize_exact(dw, dh, q).into_rgba8() };
    let (ox, oy, w, h) = (b[0].round() as i32, b[1].round() as i32, d.w, d.h);
    let px = d.px();
    px.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 0, 255]));
    for (y, row) in c.rows().enumerate() {
        let yy = oy + y as i32;
        if yy < 0 || yy >= h {
            continue;
        }
        for (x, p) in row.enumerate() {
            let xx = ox + x as i32;
            if xx >= 0 && xx < w {
                let i = ((yy * w + xx) * 4) as usize;
                let k = p[3] as u32;
                px[i] = (p[2] as u32 * k / 255) as u8;
                px[i + 1] = (p[1] as u32 * k / 255) as u8;
                px[i + 2] = (p[0] as u32 * k / 255) as u8;
            }
        }
    }
}

pub fn run(sh: Arc<Shared>, rx: Receiver<Cmd>, tid: Arc<AtomicU32>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let hi = GetModuleHandleW(None).unwrap_or_default();
        let c = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi.into(), lpszClassName: w!("SenyWallpaper"), ..Default::default() };
        RegisterClassW(&c);
        let mut m = MSG::default();
        // Creates this thread's message queue before anyone posts to it.
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        tid.store(GetCurrentThreadId(), Ordering::Release);
    }
    let look = Look { fit: Fit::Fill, dim: 0.0, volume: 0.0, speed: 1.0, layer: 0 };
    let mut ws = Walls { sh, gpu: None, host: None, look, v: vec![], way: 0, probe: Probe::default() };
    let mut last: Option<Vec<Target>> = None;
    let mut check = Instant::now();
    loop {
        while let Ok(c) = rx.try_recv() {
            match c {
                Cmd::Set(t, l) => {
                    last = Some(t.clone());
                    ws.set(t, l);
                }
                Cmd::Look(l) => {
                    if l.fit != ws.look.fit || l.layer != ws.look.layer {
                        if let Some(t) = last.clone() {
                            ws.set(t, l);
                        }
                    } else {
                        ws.look = l;
                        ws.apply();
                        ws.dim();
                    }
                }
                Cmd::Pause(p) => ws.v.iter_mut().enumerate().for_each(|(i, s)| s.paused = p.get(i).copied().unwrap_or(false)),
                Cmd::Reattach => {
                    ws.clear();
                    ws.host = None;
                    if let Some(t) = last.clone() {
                        let l = ws.look;
                        ws.set(t, l);
                    }
                }
                Cmd::Stop => {
                    ws.clear();
                    return;
                }
            }
        }
        if check.elapsed().as_millis() >= 1000 {
            check = Instant::now();
            if !ws.v.is_empty() {
                if ws.stale() {
                    // Explorer restarted, or the graphics driver did.
                    log("the desktop changed, attaching again");
                    ws.v.clear();
                    ws.gpu = None;
                    ws.host = None;
                    // Explorer needs a moment to come back.
                    for _ in 0..40 {
                        std::thread::sleep(Duration::from_millis(150));
                        if desktop_ready() {
                            break;
                        }
                    }
                    if let Some(t) = last.clone() {
                        let l = ws.look;
                        ws.set(t, l);
                    }
                } else {
                    ws.restack();
                }
            }
        }
        let wait = ws.tick();
        unsafe {
            MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_picture_on_screen() {
        let ours: Vec<[f32; 3]> = (0..200).map(|i| [(i * 37 % 255) as f32, (i * 61 % 255) as f32, (i * 11 % 255) as f32]).collect();
        let pair = |f: &dyn Fn(usize, [f32; 3]) -> [f32; 3]| compare(&ours.iter().enumerate().map(|(i, c)| (*c, f(i, *c))).collect::<Vec<_>>());
        assert_eq!(pair(&|_, c| c), (200, 200));
        // Brighter and flatter, as HDR screens report it.
        assert_eq!(pair(&|_, c| c.map(|v| 60.0 + v * 0.6)).0, 200);
        // Another picture, and one flat colour.
        assert!(pair(&|i, _| ours[(i * 7 + 90) % 200]).0 < 60);
        assert!(pair(&|_, _| [10.0, 20.0, 60.0]).0 < 60);
    }
    #[test]
    fn framing() {
        let (s, d) = frame(Fit::Fill, 100.0, 100.0, 200.0, 100.0);
        assert_eq!((s, d), ([0.0, 0.25, 1.0, 0.75], [0.0, 0.0, 200.0, 100.0]));
        let (s, d) = frame(Fit::Fit, 100.0, 100.0, 200.0, 100.0);
        assert_eq!((s, d), ([0.0, 0.0, 1.0, 1.0], [50.0, 0.0, 150.0, 100.0]));
        let (s, d) = frame(Fit::Center, 400.0, 50.0, 200.0, 100.0);
        assert_eq!((s, d), ([0.25, 0.0, 0.75, 1.0], [0.0, 25.0, 200.0, 75.0]));
    }
}
