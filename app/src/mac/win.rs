//! Windows, displays and input on a Mac.
//!
//! The rest of the program counts in pixels from the top left corner. A Mac
//! counts in points from the bottom left, so everything is converted here.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_core_foundation::{CFData, CFRetained, CGFloat};
use objc2_core_graphics::*;
use objc2_foundation::*;
use objc2_quartz_core::{kCAGravityResize, CALayer, CATransaction};
use seny_core::tiny_skia::Pixmap;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

// ---- the few Windows names the shared code uses ----

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HWND(pub isize);
pub const HWND_BOTTOM: HWND = HWND(1);
pub const HWND_TOPMOST: HWND = HWND(-1);
pub const HWND_NOTOPMOST: HWND = HWND(-2);

#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VIRTUAL_KEY(pub u16);
macro_rules! keys { ($($n:ident = $v:expr),+) => { $(pub const $n: VIRTUAL_KEY = VIRTUAL_KEY($v);)+ } }
keys!(VK_BACK = 8, VK_RETURN = 13, VK_ESCAPE = 27, VK_END = 35, VK_HOME = 36, VK_LEFT = 37, VK_RIGHT = 39, VK_DELETE = 46);
keys!(VK_A = 65, VK_C = 67, VK_V = 86, VK_X = 88);
pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_RBUTTONUP: u32 = 0x205;

#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)]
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
    Display,
    Tray(u32),
    AppBar(u32, isize),
    Shell(u32, isize),
    TaskbarCreated,
    Hotkey,
    EndSession,
    Quit,
}

thread_local! {
    static EVENTS: RefCell<Vec<(isize, Ev)>> = const { RefCell::new(Vec::new()) };
    static LAST: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}

pub fn drain() -> Vec<(isize, Ev)> {
    EVENTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
}

pub fn push(h: isize, e: Ev) {
    EVENTS.with(|v| {
        let mut v = v.borrow_mut();
        // Only the newest pointer position matters.
        if let (Ev::Move(..), Some((lh, Ev::Move(..)))) = (&e, v.last()) {
            if *lh == h {
                v.pop();
            }
        }
        v.push((h, e));
    })
}

pub fn mtm() -> MainThreadMarker {
    MainThreadMarker::new().expect("windows live on the main thread")
}

// ---- displays ----

#[derive(Clone, Debug)]
pub struct Mon {
    /// The part we may use: everything below the menu bar.
    pub r: RECT,
    /// The whole display, for the wallpaper.
    pub full: RECT,
    /// Pixels per logical unit.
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

/// Pixels per point. The sharpest display decides for all of them, so that
/// one grid covers the whole desk.
pub fn unit() -> f64 {
    NSScreen::screens(mtm()).iter().map(|s| s.backingScaleFactor()).fold(1.0, f64::max)
}

/// Height of the main display in points; the origin of every position.
pub fn base() -> f64 {
    NSScreen::screens(mtm()).iter().next().map_or(900.0, |s| s.frame().size.height)
}

/// A rectangle from the top left, in pixels, as macOS wants it.
pub fn to_mac(x: i32, y: i32, w: i32, h: i32) -> NSRect {
    let k = unit();
    NSRect::new(NSPoint::new(x as f64 / k, base() - (y + h) as f64 / k), NSSize::new(w as f64 / k, h as f64 / k))
}

/// Every display, the main one first.
pub fn monitors() -> Vec<Mon> {
    let (k, top) = (unit(), base());
    let px = |v: f64| (v * k).round() as i32;
    let mut v: Vec<Mon> = NSScreen::screens(mtm())
        .iter()
        .map(|s| {
            let (f, u) = (s.frame(), s.visibleFrame());
            let full = RECT { left: px(f.origin.x), top: px(top - f.origin.y - f.size.height), right: px(f.origin.x + f.size.width), bottom: px(top - f.origin.y) };
            let menu = (f.origin.y + f.size.height) - (u.origin.y + u.size.height);
            Mon { r: RECT { top: full.top + px(menu.clamp(0.0, 80.0)), ..full }, full, s: k as f32 }
        })
        .collect();
    if v.is_empty() {
        let r = RECT { left: 0, top: 0, right: 1440, bottom: 900 };
        v.push(Mon { r, full: r, s: 1.0 });
    }
    v
}

// ---- windows ----

pub struct ViewState {
    id: Cell<isize>,
}

define_class!(
    // SAFETY: NSView has no special rules for subclasses; everything runs on the main thread.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "SenyView"]
    #[ivars = ViewState]
    pub struct SenyView;

    impl SenyView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _e: Option<&NSEvent>) -> bool {
            true
        }
        #[unsafe(method(acceptsFirstResponder))]
        fn first_responder(&self) -> bool {
            true
        }
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, e: &NSEvent) {
            self.at(e);
        }
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, e: &NSEvent) {
            self.at(e);
        }
        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, e: &NSEvent) {
            self.at(e);
        }
        #[unsafe(method(mouseExited:))]
        fn exited(&self, _e: &NSEvent) {
            push(self.ivars().id.get(), Ev::Leave);
        }
        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) {
            self.at(e);
            // Control and a click is a right click.
            if !e.modifierFlags().contains(NSEventModifierFlags::Control) {
                push(self.ivars().id.get(), Ev::Down);
            }
        }
        #[unsafe(method(mouseUp:))]
        fn up(&self, e: &NSEvent) {
            self.at(e);
            push(self.ivars().id.get(), if e.modifierFlags().contains(NSEventModifierFlags::Control) { Ev::Right } else { Ev::Up });
        }
        #[unsafe(method(rightMouseDown:))]
        fn right_down(&self, e: &NSEvent) {
            self.at(e);
        }
        #[unsafe(method(rightMouseUp:))]
        fn right_up(&self, e: &NSEvent) {
            self.at(e);
            push(self.ivars().id.get(), Ev::Right);
        }
        #[unsafe(method(otherMouseUp:))]
        fn other_up(&self, e: &NSEvent) {
            self.at(e);
            push(self.ivars().id.get(), Ev::Middle);
        }
        #[unsafe(method(scrollWheel:))]
        fn wheel(&self, e: &NSEvent) {
            // A trackpad reports points, a wheel reports lines.
            let d = e.scrollingDeltaY() as f32 / if e.hasPreciseScrollingDeltas() { 40.0 } else { 3.0 };
            if d != 0.0 {
                push(self.ivars().id.get(), Ev::Wheel(d));
            }
        }
        #[unsafe(method(keyDown:))]
        fn key_down(&self, e: &NSEvent) {
            self.key(e);
        }
        #[unsafe(method(performKeyEquivalent:))]
        fn shortcut(&self, e: &NSEvent) -> bool {
            let on = e.modifierFlags().contains(NSEventModifierFlags::Command);
            if on {
                self.key(e);
            }
            on
        }
    }
);

impl SenyView {
    fn new() -> Retained<Self> {
        let v = Self::alloc(mtm()).set_ivars(ViewState { id: Cell::new(0) });
        // SAFETY: the designated initialiser of NSView.
        unsafe { msg_send![super(v), initWithFrame: NSRect::ZERO] }
    }

    fn at(&self, e: &NSEvent) {
        let k = unit();
        let p = self.convertPoint_fromView(e.locationInWindow(), None);
        let (x, y) = ((p.x * k) as i32, (p.y * k) as i32);
        let o = self.window().map(|w| w.frame()).unwrap_or(NSRect::ZERO);
        let (sx, sy) = ((o.origin.x * k).round() as i32 + x, ((base() - o.origin.y - o.size.height) * k).round() as i32 + y);
        LAST.set((sx, sy));
        push(self.ivars().id.get(), Ev::Move(x, y, sx, sy));
    }

    fn key(&self, e: &NSEvent) {
        let id = self.ivars().id.get();
        let command = e.modifierFlags().contains(NSEventModifierFlags::Command);
        let vk = match e.keyCode() {
            51 => Some(VK_BACK),
            117 => Some(VK_DELETE),
            123 => Some(if command { VK_HOME } else { VK_LEFT }),
            124 => Some(if command { VK_END } else { VK_RIGHT }),
            115 => Some(VK_HOME),
            119 => Some(VK_END),
            36 | 76 => Some(VK_RETURN),
            53 => Some(VK_ESCAPE),
            _ => None,
        };
        if let Some(k) = vk {
            return push(id, Ev::Key(k.0));
        }
        if command {
            let c = e.charactersIgnoringModifiers().map(|s| s.to_string().to_lowercase()).unwrap_or_default();
            let k = match c.as_str() {
                "a" => VK_A,
                "c" => VK_C,
                "v" => VK_V,
                "x" => VK_X,
                _ => return,
            };
            return push(id, Ev::Key(k.0));
        }
        for c in e.characters().map(|s| s.to_string()).unwrap_or_default().chars() {
            // Arrow and function keys arrive as private characters.
            if !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c) {
                push(id, Ev::Char(c));
            }
        }
    }
}

define_class!(
    // SAFETY: NSPanel may be subclassed; the overridden methods keep their contracts.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SenyPanel"]
    #[ivars = Cell<bool>]
    pub struct SenyPanel;

    impl SenyPanel {
        /// Only the settings, the quick panel and menus take the keyboard.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_key(&self) -> bool {
            self.ivars().get()
        }
        #[unsafe(method(canBecomeMainWindow))]
        fn can_main(&self) -> bool {
            false
        }
        #[unsafe(method(becomeKeyWindow))]
        fn became(&self) {
            // SAFETY: the method takes nothing and returns nothing.
            let _: () = unsafe { msg_send![super(self), becomeKeyWindow] };
            push(self as *const _ as isize, Ev::Active(true));
        }
        #[unsafe(method(resignKeyWindow))]
        fn resigned(&self) {
            // SAFETY: as above.
            let _: () = unsafe { msg_send![super(self), resignKeyWindow] };
            push(self as *const _ as isize, Ev::Active(false));
        }
        /// Positions are ours to decide, also under the menu bar.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, r: NSRect, _s: Option<&NSScreen>) -> NSRect {
            r
        }
    }
);

/// Counts drawn frames, so caches only age while something is drawn.
pub static PRESENTED: AtomicU64 = AtomicU64::new(0);

/// Above the Dock, below the menu bar.
const BAR: isize = 21;
const POPUP: isize = 101;
/// Just above the desktop icons, below every window.
fn desktop_level() -> isize {
    CGWindowLevelForKey(CGWindowLevelKey::DesktopIconWindowLevelKey) as isize + 1
}

/// A borderless window without a shadow, on every Space.
pub fn bare_window(focus: bool, level: isize) -> Retained<SenyPanel> {
    let p = SenyPanel::alloc(mtm()).set_ivars(Cell::new(focus));
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    // SAFETY: the designated initialiser of NSPanel, with valid arguments.
    let p: Retained<SenyPanel> = unsafe {
        msg_send![super(p), initWithContentRect: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)), styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
    };
    // SAFETY: Rust owns the window, so closing must not release it a second time.
    unsafe { p.setReleasedWhenClosed(false) };
    p.setOpaque(false);
    p.setBackgroundColor(Some(&NSColor::clearColor()));
    p.setHasShadow(false);
    p.setHidesOnDeactivate(false);
    p.setMovable(false);
    p.setAnimationBehavior(NSWindowAnimationBehavior::None);
    p.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::Stationary | NSWindowCollectionBehavior::IgnoresCycle);
    p.setLevel(level);
    p
}

/// A window with per-pixel transparency, fed from a pixmap.
pub struct LWin {
    pub hwnd: HWND,
    panel: Retained<SenyPanel>,
    layer: Retained<CALayer>,
    w: i32,
    h: i32,
    pub x: i32,
    pub y: i32,
    pub alpha: f32,
    pub shown: bool,
}

impl LWin {
    pub fn new(focus: bool, top: bool, through: bool, _owner: Option<HWND>) -> Option<Self> {
        let level = if focus {
            POPUP
        } else if top {
            BAR + through as isize
        } else {
            desktop_level()
        };
        let panel = bare_window(focus, level);
        let view = SenyView::new();
        let id = &*panel as *const SenyPanel as isize;
        view.ivars().id.set(id);
        let layer = CALayer::new();
        // SAFETY: a constant string of the framework.
        layer.setContentsGravity(unsafe { kCAGravityResize });
        // The layer first, then the switch: the view hosts our layer.
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        let opts = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect | NSTrackingAreaOptions::EnabledDuringMouseDrag;
        // SAFETY: the view outlives its own tracking area.
        let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, opts, Some(&view), None) };
        view.addTrackingArea(&area);
        panel.setContentView(Some(&view));
        panel.makeFirstResponder(Some(&view));
        if through {
            // Left alone otherwise: clear pixels then let clicks pass by themselves.
            panel.setIgnoresMouseEvents(true);
        }
        Some(Self { hwnd: HWND(id), panel, layer, w: 0, h: 0, x: 0, y: 0, alpha: 1.0, shown: false })
    }

    pub fn id(&self) -> isize {
        self.hwnd.0
    }

    pub fn alive(&self) -> bool {
        true
    }

    /// Shows `pm` at a screen position.
    pub fn present(&mut self, pm: &Pixmap, x: i32, y: i32, alpha: f32) {
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let Some(img) = to_image(pm) else { return };
        let grown = (w, h) != (self.w, self.h);
        (self.w, self.h) = (w, h);
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.move_to(x, y, alpha, grown || !self.shown);
        // SAFETY: a CGImage is what a layer expects as its contents.
        unsafe { self.layer.setContents(Some(as_object(&img))) };
        CATransaction::commit();
        PRESENTED.fetch_add(1, Ordering::Relaxed);
        if !self.shown {
            self.shown = true;
            self.panel.orderFrontRegardless();
        }
    }

    /// Moves or fades without redrawing.
    pub fn place(&mut self, x: i32, y: i32, alpha: f32) {
        if self.w > 0 {
            self.move_to(x, y, alpha, false);
        }
    }

    fn move_to(&mut self, x: i32, y: i32, alpha: f32, force: bool) {
        if force || (x, y) != (self.x, self.y) {
            let f = to_mac(x, y, self.w, self.h);
            self.panel.setFrame_display(f, false);
            self.layer.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), f.size));
        }
        if alpha != self.alpha || force {
            self.panel.setAlphaValue(alpha.clamp(0.0, 1.0) as CGFloat);
        }
        (self.x, self.y, self.alpha) = (x, y, alpha);
    }

    /// In front of other windows, or behind all of them.
    pub fn z(&self, after: HWND) {
        match after {
            HWND_BOTTOM => {
                self.panel.setLevel(desktop_level());
                if self.shown {
                    self.panel.orderBack(None);
                }
            }
            HWND_TOPMOST => {
                self.panel.setLevel(BAR);
                if self.shown {
                    self.panel.orderFrontRegardless();
                }
            }
            _ => {}
        }
    }

    pub fn focus(&self) {
        self.panel.makeKeyAndOrderFront(None);
    }

    pub fn click_through(&self, on: bool) {
        self.panel.setIgnoresMouseEvents(on);
    }

    #[allow(dead_code)]
    pub fn on_screen(&self) -> bool {
        self.panel.isVisible() && self.panel.frame().size.width > 1.0
    }
}

impl Drop for LWin {
    fn drop(&mut self) {
        self.panel.orderOut(None);
        self.panel.close();
    }
}

pub fn as_object(i: &CGImage) -> &AnyObject {
    // SAFETY: Core Foundation objects are Objective-C objects.
    unsafe { &*(i as *const CGImage as *const AnyObject) }
}

pub fn to_image(pm: &Pixmap) -> Option<CFRetained<CGImage>> {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let data = CFData::from_bytes(pm.data());
    let from = CGDataProvider::with_cf_data(Some(&data))?;
    // SAFETY: a constant string of the framework.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info = CGBitmapInfo(CGImageAlphaInfo::PremultipliedLast.0);
    // SAFETY: the provider holds h rows of w * 4 bytes; there is no decode array.
    unsafe { CGImage::new(w, h, 8, 32, w * 4, Some(&space), info, Some(&from), std::ptr::null(), false, CGColorRenderingIntent::RenderingIntentDefault) }
}

/// Draws a picture into a pixmap of the given size.
pub fn from_image(i: &CGImage, w: u32, h: u32) -> Option<Pixmap> {
    let mut p = Pixmap::new(w, h)?;
    // SAFETY: a constant string of the framework.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    // SAFETY: the buffer holds h rows of w * 4 bytes and outlives the context.
    let c = unsafe { CGBitmapContextCreate(p.data_mut().as_mut_ptr() as _, w as usize, h as usize, 8, w as usize * 4, Some(&space), CGImageAlphaInfo::PremultipliedLast.0) }?;
    CGContext::draw_image(Some(&c), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64)), Some(i));
    drop(c);
    // Rounding may leave a colour one step above its alpha, which the painter forbids.
    for q in p.data_mut().chunks_exact_mut(4) {
        let a = q[3];
        q[..3].iter_mut().for_each(|v| *v = (*v).min(a));
    }
    Some(p)
}

/// Seeing other windows needs a permission we do not ask for. The wallpaper
/// is blurred instead.
pub fn grab(_r: RECT, _k: i32) -> Option<Pixmap> {
    None
}

pub fn cursor() -> (i32, i32) {
    let (k, p) = (unit(), NSEvent::mouseLocation());
    ((p.x * k) as i32, ((base() - p.y) * k) as i32)
}

pub fn cursor_visible() -> bool {
    true
}

/// The loop keeps time by itself.
pub fn next_refresh() -> bool {
    false
}

pub fn user() -> String {
    let n = NSFullUserName().to_string();
    let first = n.split_whitespace().next().unwrap_or_default();
    if first.is_empty() { std::env::var("USER").unwrap_or_default() } else { first.to_string() }
}

/// The keyboard went to a window that is not ours.
pub fn another_app_in_front() -> bool {
    NSApplication::sharedApplication(mtm()).keyWindow().is_none()
}

/// Shortcuts use Command on a Mac.
pub fn ctrl() -> bool {
    NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Command)
}

pub fn left_down() -> bool {
    NSEvent::pressedMouseButtons() & 1 != 0
}

pub fn clipboard_text() -> Option<String> {
    // SAFETY: a constant string of the framework.
    NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString }).map(|s| s.to_string())
}

pub fn set_clipboard(s: &str) {
    let b = NSPasteboard::generalPasteboard();
    b.clearContents();
    // SAFETY: as above.
    b.setString_forType(&NSString::from_str(s), unsafe { NSPasteboardTypeString });
}

/// Seny UI.app, when we run from inside one.
pub fn bundle() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.canonicalize().ok()?;
    p.ancestors().find(|a| a.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf)
}

/// Where the skins, fonts and wallpapers that came with the program are.
pub fn exe_dir() -> PathBuf {
    bundle()
        .map(|b| b.join("Contents").join("Resources"))
        .or_else(|| std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)))
        .unwrap_or_default()
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// Settings, added skins, fonts and wallpapers.
pub fn data_dir() -> PathBuf {
    std::env::var_os("SENY_DATA").map(PathBuf::from).unwrap_or_else(|| home().join("Library/Application Support/Seny UI"))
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
pub struct Wake(AtomicBool);

impl Wake {
    pub fn new() -> Self {
        Self(AtomicBool::new(false))
    }
    pub fn set(&self) {
        // One knock is enough until the loop has answered it.
        if !self.0.swap(true, Ordering::AcqRel) {
            crate::start::knock();
        }
    }
    pub fn answered(&self) {
        self.0.store(false, Ordering::Release);
    }
}
