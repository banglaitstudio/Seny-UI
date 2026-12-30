//! Pictures and videos behind the desktop icons. macOS plays the videos
//! itself, on the media engine, so they cost very little.

use crate::win::*;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::*;
use objc2_av_foundation::*;
use objc2_core_graphics::*;
use objc2_foundation::*;
use objc2_quartz_core::*;
use seny_core::config::Fit;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::Sender;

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
    /// Only Windows needs more than one way to draw.
    #[allow(dead_code)]
    pub layer: u8,
}

pub enum Cmd {
    Set(Vec<Target>, Look),
    Look(Look),
    /// One flag per display.
    Pause(Vec<bool>),
    #[allow(dead_code)]
    Reattach,
    Stop,
}

/// What macOS plays without help.
pub const VIDEO: &[&str] = &["mp4", "m4v", "mov"];
pub const IMAGE: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];

pub fn kind(p: &Path) -> Option<bool> {
    let e = p.extension()?.to_string_lossy().to_lowercase();
    if VIDEO.contains(&e.as_str()) { Some(true) } else { IMAGE.contains(&e.as_str()).then_some(false) }
}

struct Film {
    player: Retained<AVQueuePlayer>,
    layer: Retained<AVPlayerLayer>,
    // Starts the video over without a gap for as long as it lives.
    _again: Retained<AVPlayerLooper>,
}

struct Screen {
    want: Target,
    win: Retained<SenyPanel>,
    root: Retained<CALayer>,
    still: Retained<CALayer>,
    shade: Retained<CALayer>,
    film: Option<Film>,
    paused: bool,
}

thread_local! {
    static SCREENS: RefCell<Vec<Screen>> = const { RefCell::new(Vec::new()) };
}

/// Windows live on the main thread, so commands are carried out right away.
pub fn send(_tx: &Sender<Cmd>, _tid: &AtomicU32, c: Cmd) {
    SCREENS.with(|s| {
        let mut s = s.borrow_mut();
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        match c {
            Cmd::Set(t, look) => {
                s.truncate(t.len());
                for (i, w) in t.into_iter().enumerate() {
                    if i == s.len() {
                        s.push(Screen::new(w.r));
                    }
                    s[i].show(w, look, i == 0);
                }
            }
            Cmd::Look(look) => s.iter_mut().enumerate().for_each(|(i, s)| s.look(look, i == 0)),
            Cmd::Pause(v) => s.iter_mut().zip(v).for_each(|(s, p)| s.pause(p)),
            Cmd::Reattach => {}
            Cmd::Stop => s.clear(),
        }
        CATransaction::commit();
    })
}

thread_local! {
    static SPEED: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

impl Screen {
    fn new(r: RECT) -> Self {
        // Over the picture of macOS, under the icons.
        let win = bare_window(false, CGWindowLevelForKey(CGWindowLevelKey::DesktopWindowLevelKey) as isize);
        win.setOpaque(true);
        win.setBackgroundColor(Some(&NSColor::blackColor()));
        win.setIgnoresMouseEvents(true);
        let view = NSView::new(mtm());
        let (root, still, shade) = (CALayer::new(), CALayer::new(), CALayer::new());
        root.setMasksToBounds(true);
        shade.setBackgroundColor(Some(&CGColor::new_generic_gray(0.0, 1.0)));
        shade.setOpacity(0.0);
        root.addSublayer(&still);
        root.addSublayer(&shade);
        view.setLayer(Some(&root));
        view.setWantsLayer(true);
        win.setContentView(Some(&view));
        Self { want: Target { r, path: None, poster: None }, win, root, still, shade, film: None, paused: false }
    }

    fn show(&mut self, t: Target, look: Look, sound: bool) {
        let r = t.r;
        self.win.setFrame_display(to_mac(r.left, r.top, r.right - r.left, r.bottom - r.top), false);
        let b = NSRect::new(NSPoint::new(0.0, 0.0), self.win.frame().size);
        self.root.setFrame(b);
        self.still.setFrame(b);
        self.shade.setFrame(b);
        if t.path != self.want.path {
            self.stop();
            self.picture(None);
            match (&t.path, t.path.as_deref().and_then(kind)) {
                (Some(p), Some(true)) => {
                    // The first frame shows until the video runs.
                    self.picture(t.poster.as_deref());
                    self.play(p);
                }
                (Some(p), _) => self.picture(Some(p)),
                _ => {}
            }
        }
        if let Some(f) = &self.film {
            f.layer.setFrame(b);
        }
        if t.path.is_some() {
            self.win.orderFrontRegardless();
        } else {
            self.win.orderOut(None);
        }
        self.want = t;
        self.look(look, sound);
    }

    fn picture(&self, p: Option<&Path>) {
        let img = p.and_then(|p| NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(&p.to_string_lossy())));
        // SAFETY: a layer on a Mac takes an NSImage as its contents.
        unsafe { self.still.setContents(img.as_deref().map(|i| &***i)) };
    }

    fn play(&mut self, p: &Path) {
        let m = mtm();
        let url = NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()));
        // SAFETY: ordinary calls on the main thread, with objects that we keep.
        let film = unsafe {
            let item = AVPlayerItem::playerItemWithURL(&url, m);
            let player = AVQueuePlayer::queuePlayerWithItems(&NSArray::new(), m);
            let again = AVPlayerLooper::playerLooperWithPlayer_templateItem(&player, &item);
            let layer = AVPlayerLayer::playerLayerWithPlayer(Some(&player));
            player.setPreventsDisplaySleepDuringVideoPlayback(false);
            player.setActionAtItemEnd(AVPlayerActionAtItemEnd::Advance);
            Film { player, layer, _again: again }
        };
        self.root.insertSublayer_below(&film.layer, Some(&self.shade));
        self.film = Some(film);
        self.pause(self.paused);
    }

    fn stop(&mut self) {
        if let Some(f) = self.film.take() {
            // SAFETY: as above.
            unsafe {
                f.player.pause();
                f._again.disableLooping();
                f.player.removeAllItems();
            }
            f.layer.removeFromSuperlayer();
        }
    }

    fn look(&mut self, l: Look, sound: bool) {
        self.shade.setOpacity(l.dim.clamp(0.0, 1.0));
        // SAFETY: constant strings of the frameworks.
        let (a, b) = unsafe {
            match l.fit {
                Fit::Fill => (kCAGravityResizeAspectFill, AVLayerVideoGravityResizeAspectFill),
                Fit::Stretch => (kCAGravityResize, AVLayerVideoGravityResize),
                Fit::Fit => (kCAGravityResizeAspect, AVLayerVideoGravityResizeAspect),
                Fit::Center => (kCAGravityCenter, AVLayerVideoGravityResizeAspect),
            }
        };
        self.still.setContentsGravity(a);
        self.still.setMasksToBounds(true);
        SPEED.set(l.speed.clamp(0.25, 2.0));
        if let Some(f) = &self.film {
            // SAFETY: as above.
            unsafe {
                if let Some(b) = b {
                    f.layer.setVideoGravity(b);
                }
                f.player.setMuted(l.volume <= 0.0 || !sound);
                f.player.setVolume(l.volume);
            }
            self.pause(self.paused);
        }
    }

    fn pause(&mut self, on: bool) {
        self.paused = on;
        if let Some(f) = &self.film {
            // SAFETY: as above. A rate above zero also starts the player.
            unsafe { f.player.setRate(if on { 0.0 } else { SPEED.get() }) };
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.stop();
        self.win.orderOut(None);
        self.win.close();
    }
}

/// For the rehearsal: how many displays show something, and how far the first
/// video has played.
pub fn state() -> (usize, f64) {
    SCREENS.with(|s| {
        let s = s.borrow();
        let n = s.iter().filter(|s| s.win.isVisible()).count();
        // SAFETY: as above.
        let t = s.first().and_then(|s| s.film.as_ref()).map_or(-1.0, |f| unsafe { objc2_core_media::CMTime::seconds(f.player.currentTime()) });
        (n, t)
    })
}
