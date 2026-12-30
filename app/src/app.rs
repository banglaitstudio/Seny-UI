//! The main loop: owns every window, keeps them in step with the settings.

use crate::shared::*;
use crate::tasks::{self, Tasks};
use crate::weather::Sky;
use crate::win::*;
use crate::{media, shell, wall};
use seny_core::bar::{self, Event, Item};
use seny_core::config::*;
use seny_core::data::Data;
use seny_core::gfx::{decode, Backdrop, Col, Gfx, Painter};
use seny_core::menu::{self, item, Entry};
use seny_core::panel::{self, Act, Model, Page, Panel, WallItem};
use seny_core::quick::{self, View};
use seny_core::skin::{self, Hit, Skin};
use seny_core::theme as th;
use seny_core::tiny_skia::{self, Pixmap};
use seny_core::ui::{Key, Ui};
use seny_core::MAC;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
#[cfg(windows)]
use windows::Win32::{Foundation::*, UI::Input::KeyboardAndMouse::*, UI::WindowsAndMessaging::*};

struct WidgetWin {
    cfg: Widget,
    win: LWin,
    pm: Option<Pixmap>,
    hits: Vec<Hit>,
    hover: f32,
    inside: bool,
    mouse: (f32, f32),
    screen: (i32, i32),
    scale: f32,
    size: (i32, i32),
    due: f64,
    dirty: bool,
    /// Pointer offset inside the window while held, and whether it moved.
    drag: Option<((i32, i32), bool)>,
}

struct BarWin {
    mon: usize,
    win: LWin,
    ui: Ui,
    pm: Option<Pixmap>,
    rect: RECT,
    dirty: bool,
    sig: u64,
    reserved: Option<(Edge, i32)>,
    /// 0 gone, 1 all there; and where it pops up from.
    pop: bar::Pop,
    /// Nothing is on screen, so there is nothing to draw either.
    blank: bool,
    keep: f64,
    /// The last picture was the empty one.
    fresh: bool,
    /// Since when the pointer has been resting at the edge.
    edge: Option<f64>,
    /// In front of other windows; behind them while a game has the screen.
    front: Option<bool>,
    tip: Option<(String, f32, f64)>,
}

/// Panel, quick panel or menu.
struct Popup {
    win: LWin,
    ui: Ui,
    pm: Option<Pixmap>,
    back: Option<Pixmap>,
    glass: Option<Backdrop>,
    scale: f32,
    size: (f32, f32),
    at: (i32, i32),
    /// When the first frame went up; the opening motion counts from there.
    born: f64,
    settled: bool,
    mon: usize,
    /// Use the wallpaper as backdrop, because what we photographed is gone.
    live: bool,
    closing: Option<f64>,
    dirty: bool,
    /// Slides in from this direction.
    from: (f32, f32),
    next: f64,
}

struct AppInfo {
    name: String,
    icon: Option<Arc<Pixmap>>,
}

pub struct App {
    cfg: Config,
    saved: Config,
    save_at: Option<f64>,
    g: Gfx,
    data: Data,
    demo: Data,
    sh: Arc<Shared>,
    rx: Receiver<Msg>,
    to_media: Sender<media::Cmd>,
    to_volume: Sender<Vol>,
    to_control: Sender<Ctl>,
    to_sky: Sender<Sky>,
    to_wall: Sender<wall::Cmd>,
    to_icons: Sender<String>,
    wall_tid: Arc<AtomicU32>,
    root: HWND,
    mons: Vec<Mon>,
    names: Vec<String>,
    skins: Vec<Skin>,
    skin_stamp: u64,
    walls: Vec<WallItem>,
    widgets: Vec<WidgetWin>,
    bars: Vec<BarWin>,
    glass: Vec<Option<Backdrop>>,
    /// The same for the taskbar, which has its own blur.
    bar_glass: Vec<Option<Backdrop>>,
    /// The small pictures the glass is made from, before darkening.
    raw: Vec<Option<Pixmap>>,
    panel: Panel,
    panel_win: Option<Popup>,
    quick_win: Option<Popup>,
    view: View,
    menu_win: Option<(Popup, Vec<Entry>, MenuFor)>,
    tip_win: Option<(LWin, String)>,
    tasks: Tasks,
    items: Vec<Item>,
    apps: HashMap<String, AppInfo>,
    asked: HashSet<String>,
    front: isize,
    last_front: isize,
    launcher: tasks::Launcher,
    /// The window in front when Start was last looked for, and the answer.
    shell_ui: (isize, bool),
    launcher_at: f64,
    drawn: u64,
    hide_at: f64,
    /// Display on which Start, Search or something like it is open.
    start_on: Option<usize>,
    alerts: HashSet<isize>,
    status: bar::Status,
    quick: quick::Quick,
    live_gen: u64,
    stats_gen: u64,
    scan_at: f64,
    slow_at: f64,
    peek_until: f64,
    fullscreen: Vec<bool>,
    covered: Vec<bool>,
    shuffle_at: f64,
    city_note: String,
    wall_note: String,
    grab: Option<(i32, i32)>,
    quitting: bool,
    last: f64,
}

#[derive(Clone, Debug)]
enum MenuFor {
    App(String),
    /// Display, and where along the bar it was opened.
    Bar(usize, f32),
    Widget(u32),
}

fn dirs(kind: &str) -> [PathBuf; 2] {
    [exe_dir().join(kind), data_dir().join(kind)]
}

fn files(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    v.sort();
    v
}

pub fn fonts() -> Vec<Vec<u8>> {
    dirs("fonts")
        .iter()
        .flat_map(|d| files(d))
        .filter(|p| p.extension().is_some_and(|e| ["ttf", "otf", "ttc"].contains(&e.to_string_lossy().to_lowercase().as_str())))
        .filter_map(|p| std::fs::read(p).ok())
        .collect()
}

fn poster_of(p: &Path) -> PathBuf {
    let n = p.file_name().unwrap_or_default().to_string_lossy();
    p.parent().unwrap_or(p).join(".thumbs").join(format!("{n}.jpg"))
}

pub struct Links {
    pub media: Sender<media::Cmd>,
    pub volume: Sender<Vol>,
    pub control: Sender<Ctl>,
    pub sky: Sender<Sky>,
    pub wall: Sender<wall::Cmd>,
    pub icons: Sender<String>,
    pub wall_tid: Arc<AtomicU32>,
}

impl App {
    pub fn new(sh: Arc<Shared>, rx: Receiver<Msg>, l: Links, root: HWND) -> Self {
        let f = data_dir().join("config.toml");
        let cfg = match std::fs::read_to_string(&f) {
            Ok(t) => Config::load(&t).unwrap_or_else(|e| {
                // Never throw away settings somebody edited by hand.
                log(&format!("config.toml: {e}. The file was kept as config.broken.toml"));
                let _ = std::fs::copy(&f, data_dir().join("config.broken.toml"));
                Config::default()
            }),
            Err(_) => Config::default(),
        };
        let cover = std::fs::read(exe_dir().join("assets").join("demo-cover.png")).ok().and_then(|b| decode(&b, 400)).map(Arc::new);
        let mut a = Self {
            saved: cfg.clone(),
            cfg,
            save_at: None,
            g: Gfx::new(fonts(), true),
            data: Data { user: user(), ..Data::default() },
            demo: Data::demo(cover),
            sh,
            rx,
            to_media: l.media,
            to_volume: l.volume,
            to_control: l.control,
            to_sky: l.sky,
            to_wall: l.wall,
            to_icons: l.icons,
            wall_tid: l.wall_tid,
            root,
            mons: vec![],
            names: vec![],
            skins: vec![],
            skin_stamp: 0,
            walls: vec![],
            widgets: vec![],
            bars: vec![],
            glass: vec![],
            bar_glass: vec![],
            raw: vec![],
            panel: Panel::default(),
            panel_win: None,
            quick_win: None,
            view: View::Main,
            menu_win: None,
            tip_win: None,
            tasks: Tasks::default(),
            items: vec![],
            apps: HashMap::new(),
            asked: HashSet::new(),
            front: 0,
            last_front: 0,
            launcher: tasks::Launcher::new(),
            shell_ui: (0, false),
            launcher_at: 0.0,
            drawn: 0,
            hide_at: 0.0,
            start_on: None,
            alerts: HashSet::new(),
            status: bar::Status::default(),
            quick: quick::Quick::default(),
            live_gen: 0,
            stats_gen: 0,
            scan_at: 0.0,
            slow_at: 0.0,
            peek_until: 0.0,
            fullscreen: vec![],
            covered: vec![],
            shuffle_at: clock(),
            city_note: String::new(),
            wall_note: String::new(),
            grab: None,
            quitting: false,
            last: clock(),
        };
        if !a.cfg.bar.pins_read {
            a.cfg.bar.pins = tasks::windows_pins();
            a.cfg.bar.pins_read = true;
        }
        a.load_skins();
        a.load_walls();
        a.setup_displays();
        a.push_music();
        let g = &a.cfg.general;
        if !g.city.is_empty() {
            let known = g.lat != 0.0 || g.lon != 0.0;
            let _ = a.to_sky.send(if known { Sky::Place(g.lat, g.lon, g.city.clone()) } else { Sky::Find(g.city.clone()) });
        }
        shell::register(root);
        a
    }

    // ---- loading ----

    fn load_skins(&mut self) {
        self.skins = skin::load_all(&dirs("skins"));
        self.skin_stamp = self.stamp();
        self.panel.refresh();
        self.dirty_all();
    }

    fn stamp(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for d in dirs("skins") {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let f = e.path().join("skin.toml");
                if let Ok(m) = std::fs::metadata(&f) {
                    (f, m.len(), m.modified().ok()).hash(&mut h);
                }
            }
        }
        h.finish()
    }

    fn load_walls(&mut self) {
        let old: HashMap<String, Option<Arc<Pixmap>>> = self.walls.drain(..).map(|w| (w.key, w.thumb)).collect();
        for (i, d) in dirs("wallpapers").iter().enumerate() {
            for p in files(d) {
                let Some(video) = wall::kind(&p) else { continue };
                let key = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if self.walls.iter().any(|w| w.key == key) {
                    continue;
                }
                let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let thumb = old.get(&key).cloned().flatten();
                if thumb.is_none() {
                    let (sh, k) = (self.sh.clone(), key.clone());
                    std::thread::spawn(move || {
                        #[cfg(windows)]
                        shell::com();
                        let read = |p: &Path| std::fs::read(p).ok().and_then(|b| decode(&b, 640));
                        let t = if video { read(&poster_of(&p)).or_else(|| tasks::thumbnail(&p)) } else { read(&p) };
                        if let Some(t) = t {
                            sh.send(Msg::Thumb(k, t));
                        }
                    });
                }
                self.walls.push(WallItem { key, name, video, thumb, own: i == 1 });
            }
        }
    }

    fn wall_path(key: &str) -> Option<PathBuf> {
        if key.is_empty() {
            return None;
        }
        let p = PathBuf::from(key);
        if p.is_absolute() {
            return p.exists().then_some(p);
        }
        // Later folder first, so a person's own file wins.
        dirs("wallpapers").into_iter().rev().map(|d| d.join(key)).find(|p| p.exists())
    }

    fn setup_displays(&mut self) {
        self.mons = monitors();
        self.names = (1..=self.mons.len()).map(|i| format!("Display {i}")).collect();
        self.glass = self.mons.iter().map(|_| None).collect();
        self.bar_glass = self.mons.iter().map(|_| None).collect();
        self.raw = self.mons.iter().map(|_| None).collect();
        self.fullscreen = vec![false; self.mons.len()];
        self.covered = vec![false; self.mons.len()];
        for b in self.bars.drain(..) {
            shell::unreserve(b.win.hwnd);
        }
        self.widgets.clear();
        self.close_popups();
        self.apply_wall();
        self.apply_bar();
        self.apply_widgets();
    }

    fn wall_cmd(&self, c: wall::Cmd) {
        wall::send(&self.to_wall, &self.wall_tid, c);
    }

    fn look(&self) -> wall::Look {
        let w = &self.cfg.wallpaper;
        wall::Look { fit: w.fit, dim: w.dim, volume: w.volume, speed: w.speed, layer: w.layer }
    }

    fn apply_wall(&mut self) {
        let w = &self.cfg.wallpaper;
        let t: Vec<wall::Target> = self
            .mons
            .iter()
            .zip(&self.names)
            .map(|(m, n)| {
                let key = w.per_display.get(n).unwrap_or(&w.current);
                let path = w.enabled.then(|| Self::wall_path(key).or_else(|| Self::wall_path(DEFAULT_WALLPAPER))).flatten();
                let poster = path.as_deref().map(poster_of).filter(|p| p.exists());
                wall::Target { r: m.full, path, poster }
            })
            .collect();
        for (i, x) in t.iter().enumerate() {
            // Until the wallpaper thread reports a frame, blur the closest still.
            let src = match &x.path {
                Some(p) if wall::kind(p) == Some(false) => Some(p.clone()),
                Some(_) => x.poster.clone(),
                None => shell::desktop_picture(),
            };
            if let Some(pm) = src.and_then(|p| std::fs::read(p).ok()).and_then(|b| decode(&b, 800)) {
                self.set_glass(i, &pm);
            } else if self.glass[i].is_none() {
                if let Some(pm) = grab(self.mons[i].full, 8) {
                    self.set_glass(i, &pm);
                }
            }
        }
        self.wall_cmd(wall::Cmd::Set(t, self.look()));
    }

    fn set_glass(&mut self, i: usize, pm: &Pixmap) {
        let Some(m) = self.mons.get(i) else { return };
        let (x, y, w, h) = m.screen();
        let Some(mut c) = Pixmap::new((w / 8.0) as u32, (h / 8.0) as u32) else { return };
        let (cw, ch) = ((w / 8.0).floor(), (h / 8.0).floor());
        let mut p = Painter::new(&mut c, &mut self.g, 1.0);
        p.image(pm.as_ref(), 0.0, 0.0, cw, ch, 0.0, 1.0);
        if self.cfg.wallpaper.enabled {
            p.rect(0.0, 0.0, cw, ch, 0.0, Col::rgba(0, self.cfg.wallpaper.dim));
        }
        self.raw[i] = Some(pm.clone());
        let blur = |r: f32| Backdrop::new(c.as_ref(), (x, y), (w, h), r * m.s);
        self.glass[i] = blur(44.0);
        self.bar_glass[i] = blur(8.0 + 80.0 * self.cfg.bar.blur_amount);
        for b in self.bars.iter_mut().filter(|b| b.mon == i) {
            b.dirty = true;
        }
        for w in self.widgets.iter_mut() {
            w.dirty |= self.skins.iter().any(|s| s.id == w.cfg.skin && s.uses_glass);
        }
        if let Some(p) = self.panel_win.as_mut().filter(|p| p.live && p.mon == i) {
            p.back = None;
            p.dirty = true;
        }
    }

    fn redo_glass(&mut self) {
        for i in 0..self.raw.len() {
            if let Some(p) = self.raw[i].clone() {
                self.set_glass(i, &p);
            }
        }
    }

    // ---- taskbar ----

    fn seny_bar(&self) -> bool {
        self.cfg.bar.mode == BarMode::Seny
    }

    fn apply_bar(&mut self) {
        if !self.seny_bar() {
            for b in self.bars.drain(..) {
                shell::unreserve(b.win.hwnd);
            }
            shell::restore_taskbar();
            shell::tray_icon(self.root, true);
            self.tip_win = None;
            return;
        }
        shell::tray_icon(self.root, false);
        if clock() > self.peek_until {
            shell::hide_taskbar();
        }
        let want = if self.cfg.bar.every_display { self.mons.len() } else { 1.min(self.mons.len()) };
        while self.bars.len() > want {
            if let Some(b) = self.bars.pop() {
                shell::unreserve(b.win.hwnd);
            }
        }
        while self.bars.len() < want {
            let Some(win) = LWin::new(false, true, false, None) else { break };
            self.bars.push(BarWin {
                mon: self.bars.len(),
                win,
                ui: Ui::default(),
                pm: None,
                rect: RECT::default(),
                dirty: true,
                sig: 0,
                reserved: None,
                pop: bar::Pop { phase: 0.0, showing: true, origin: 0.0 },
                blank: false,
                keep: clock() + 2.5,
                fresh: true,
                edge: None,
                front: None,
                tip: None,
            });
        }
        let edge = self.cfg.bar.edge;
        let space = bar::reserved(&self.cfg.bar);
        for b in &mut self.bars {
            let m = &self.mons[b.mon];
            let px = (space * m.s).round() as i32;
            if b.reserved != Some((edge, px)) {
                shell::reserve(b.win.hwnd, m, edge, px, b.reserved.is_none());
                b.reserved = Some((edge, px));
            }
            b.dirty = true;
        }
        self.widgets.iter_mut().for_each(|w| w.dirty = true);
    }

    fn scan(&mut self) {
        self.tasks.scan();
        let f = tasks::foreground();
        if self.tasks.wins.iter().any(|w| w.h == f) {
            self.front = f;
            self.last_front = f;
            self.alerts.remove(&f);
        } else if self.is_ours(f) {
            // Our own panel keeps the app underneath marked as current.
            self.front = self.last_front;
        } else {
            self.front = 0;
        }
        let mut keys: Vec<String> = self.cfg.bar.pins.clone();
        for w in self.tasks.wins.iter().rev() {
            if !keys.contains(&w.key) {
                keys.push(w.key.clone());
            }
        }
        // Keep the order apps were opened in.
        let old: Vec<String> = self.items.iter().map(|i| i.key.clone()).collect();
        let pins = self.cfg.bar.pins.len();
        keys[pins..].sort_by_key(|k| old.iter().position(|o| o == k).unwrap_or(usize::MAX));
        for k in &keys {
            if self.asked.insert(k.clone()) {
                let _ = self.to_icons.send(k.clone());
            }
        }
        self.items = keys
            .into_iter()
            .map(|k| {
                let mine: Vec<&tasks::Win> = self.tasks.wins.iter().filter(|w| w.key == k).collect();
                let info = self.apps.get(&k);
                let active = mine.iter().any(|w| w.h == self.front);
                let name = info.map(|i| i.name.clone()).unwrap_or_default();
                let title = if mine.len() == 1 { mine[0].title.clone() } else { name };
                Item { title, icon: info.and_then(|i| i.icon.clone()), windows: mine.len(), active, alert: mine.iter().any(|w| self.alerts.contains(&w.h)), key: k }
            })
            .collect();
        self.check_cover();
    }

    fn is_ours(&self, h: isize) -> bool {
        self.panel_win.as_ref().is_some_and(|p| p.win.id() == h)
            || self.quick_win.as_ref().is_some_and(|p| p.win.id() == h)
            || self.menu_win.as_ref().is_some_and(|p| p.0.win.id() == h)
    }

    /// Which displays are hidden behind a full-size window.
    fn check_cover(&mut self) {
        let (cov, full) = self.tasks.cover(&self.mons, self.front);
        self.fullscreen = full;
        if cov != self.covered {
            self.covered = cov;
            self.push_pause();
        }
    }

    fn push_pause(&self) {
        let w = &self.cfg.wallpaper;
        let bat = w.pause_battery && self.data.battery >= 0.0 && !self.data.charging;
        self.wall_cmd(wall::Cmd::Pause(self.covered.iter().map(|c| bat || (w.pause_covered && *c)).collect()));
    }

    fn push_music(&self) {
        let _ = self.to_media.send(media::Cmd::Setup(self.cfg.music.spotify_only, self.cfg.music.lyrics));
    }

    // ---- widgets ----

    fn apply_widgets(&mut self) {
        let on = self.cfg.general.widgets;
        let want: Vec<Widget> = self.cfg.widgets.iter().filter(|w| on && !w.hidden && self.skins.iter().any(|s| s.id == w.skin)).cloned().collect();
        self.widgets.retain(|w| want.iter().any(|c| c.id == w.cfg.id && c.skin == w.cfg.skin && c.on_top == w.cfg.on_top));
        for c in want {
            if let Some(w) = self.widgets.iter_mut().find(|w| w.cfg.id == c.id) {
                if w.cfg.click_through != c.click_through {
                    w.win.click_through(c.click_through);
                }
                w.dirty |= w.cfg != c;
                w.cfg = c;
                continue;
            }
            // Owned by the desktop, so Win+D does not hide it.
            let owner = if c.on_top { None } else { shell::desktop_host() };
            let Some(win) = LWin::new(false, c.on_top, c.click_through, owner) else { continue };
            if !c.on_top {
                win.z(HWND_BOTTOM);
            }
            self.widgets.push(WidgetWin {
                cfg: c, win, pm: None, hits: vec![], hover: 0.0, inside: false, mouse: (0.0, 0.0), screen: (0, 0), scale: 1.0, size: (0, 0), due: 0.0, dirty: true, drag: None,
            });
        }
        let audio = self.widgets.iter().any(|w| self.skins.iter().any(|s| s.id == w.cfg.skin && s.uses_audio));
        self.sh.audio.store(audio, Ordering::Relaxed);
    }

    /// Free area for widgets on a display, physical pixels.
    fn free_area(&self, i: usize) -> RECT {
        self.beside_bar(i, bar::reserved(&self.cfg.bar))
    }

    fn beside_bar(&self, i: usize, depth: f32) -> RECT {
        let m = &self.mons[i];
        let mut r = m.r;
        if self.seny_bar() && (self.cfg.bar.every_display || i == 0) {
            let px = (depth * m.s) as i32;
            match self.cfg.bar.edge {
                Edge::Left => r.left += px,
                Edge::Top => r.top += px,
                Edge::Right => r.right -= px,
                Edge::Bottom => r.bottom -= px,
            }
        }
        r
    }

    fn draw_widget(&mut self, i: usize, now: f64, dt: f32) -> f64 {
        let a = self.free_area(self.widgets[i].cfg.display.min(self.mons.len() - 1));
        let mi = self.widgets[i].cfg.display.min(self.mons.len() - 1);
        let w = &mut self.widgets[i];
        let Some(sk) = self.skins.iter().find(|s| s.id == w.cfg.skin) else { return now + 9.0 };
        let to = w.inside as u8 as f32;
        let moving = (w.hover - to).abs() > 0.01;
        if moving {
            w.hover += (to - w.hover) * (1.0 - (-dt * 14.0).exp());
        } else {
            w.hover = to;
        }
        if !(w.dirty || moving || now >= w.due) {
            return w.due;
        }
        // Behind a full-size window nobody sees it.
        if self.covered.get(mi) == Some(&true) && !w.cfg.on_top && !w.dirty {
            w.due = now + 0.5;
            return w.due;
        }
        let s = self.mons[mi].s * w.cfg.scale;
        let (lw, lh) = sk.size(&self.data, &w.cfg.options);
        let (pw, ph) = (((lw * s).ceil() as i32).clamp(1, 7680), ((lh * s).ceil() as i32).clamp(1, 4320));
        let (x, y) = if w.drag.is_some_and(|d| d.1) {
            (w.win.x, w.win.y)
        } else {
            (a.left + ((a.right - a.left - pw) as f32 * w.cfg.x).round() as i32, a.top + ((a.bottom - a.top - ph) as f32 * w.cfg.y).round() as i32)
        };
        if w.pm.as_ref().is_none_or(|p| (p.width() as i32, p.height() as i32) != (pw, ph)) {
            w.pm = Pixmap::new(pw as u32, ph as u32);
        }
        let Some(pm) = &mut w.pm else { return now + 9.0 };
        pm.fill(tiny_skia::Color::TRANSPARENT);
        let mut p = Painter::new(pm, &mut self.g, s).with_backdrop(self.glass[mi].as_ref(), (x as f32, y as f32));
        w.hits = sk.render(&mut p, &self.data, &w.cfg.options, w.hover);
        (w.scale, w.size) = (s, (pw, ph));
        w.win.present(pm, x, y, w.cfg.opacity);
        w.dirty = false;
        let fps = sk.fps(&self.data, &w.cfg.options) as f64;
        // Slow widgets wake just after the clock ticks over.
        w.due = if moving {
            now
        } else if fps <= 2.0 {
            let ms = chrono::Local::now().timestamp_subsec_millis() as f64 / 1000.0;
            let step = 1.0 / fps;
            if step <= 1.0 { now + step - (ms % step) + 0.004 } else { now + 1.0 - ms + 0.004 + (step - 1.0).min(4.0) }
        } else {
            now + 1.0 / fps
        };
        w.due
    }

    fn widget_event(&mut self, i: usize, e: Ev) {
        if let Ev::Move(_, _, x, y) = e {
            self.widgets[i].screen = (x, y);
        }
        let w = &mut self.widgets[i];
        let (cx, cy) = w.screen;
        match e {
            Ev::Move(x, y, ..) => {
                w.mouse = (x as f32 / w.scale, y as f32 / w.scale);
                w.inside = true;
                if let Some((off, moved)) = &mut w.drag {
                    let (nx, ny) = (cx - off.0, cy - off.1);
                    if !*moved && (nx - w.win.x).abs().max((ny - w.win.y).abs()) < 4 {
                        return;
                    }
                    if w.cfg.locked {
                        return;
                    }
                    *moved = true;
                    // Dragging to another display hands the widget over.
                    let d = self.mons.iter().position(|m| cx >= m.r.left && cx < m.r.right && cy >= m.r.top && cy < m.r.bottom).unwrap_or(w.cfg.display.min(self.mons.len() - 1));
                    let (pw, ph) = w.size;
                    let a = self.free_area(d);
                    let snap = |v: i32, stops: [i32; 3]| stops.into_iter().find(|s| (s - v).abs() < 10).unwrap_or(v);
                    let g = (24.0 * self.mons[d].s) as i32;
                    let nx = snap(nx, [a.left + g, (a.left + a.right - pw) / 2, a.right - pw - g]);
                    let ny = snap(ny, [a.top + g, (a.top + a.bottom - ph) / 2, a.bottom - ph - g]);
                    let w = &mut self.widgets[i];
                    let glass = self.skins.iter().any(|s| s.id == w.cfg.skin && s.uses_glass);
                    let op = w.cfg.opacity;
                    if glass {
                        (w.win.x, w.win.y) = (nx, ny);
                        w.dirty = true;
                    } else {
                        w.win.place(nx, ny, op);
                    }
                    w.cfg.display = d;
                }
            }
            Ev::Down => {
                w.drag = Some(((cx - w.win.x, cy - w.win.y), false));
                self.menu_win = None;
                self.leave_quick();
            }
            Ev::Up => {
                let Some((_, moved)) = w.drag.take() else { return };
                if moved {
                    let (x, y, id, d) = (w.win.x, w.win.y, w.cfg.id, w.cfg.display);
                    let (pw, ph) = w.size;
                    let a = self.free_area(d);
                    let f = |v: i32, lo: i32, room: i32| if room > 0 { ((v - lo) as f32 / room as f32).clamp(0.0, 1.0) } else { 0.5 };
                    if let Some(c) = self.cfg.widgets.iter_mut().find(|c| c.id == id) {
                        c.x = f(x, a.left, a.right - a.left - pw);
                        c.y = f(y, a.top, a.bottom - a.top - ph);
                        c.display = d;
                    }
                } else if let Some(h) = w.hits.iter().rev().find(|h| h.has(w.mouse.0, w.mouse.1)).cloned() {
                    let k = ((w.mouse.0 - h.x) / h.w.max(1.0)).clamp(0.0, 1.0);
                    self.widget_action(&h.action, k);
                }
            }
            Ev::Wheel(d) => {
                if self.skins.iter().any(|s| s.id == w.cfg.skin && s.scroll == "volume") {
                    let _ = self.to_volume.send(Vol::Nudge(d * 0.02));
                }
            }
            Ev::Leave => w.inside = false,
            Ev::Right => {
                let c = &w.cfg;
                let name = self.skins.iter().find(|s| s.id == c.skin).map(|s| s.name.clone()).unwrap_or_default();
                let on = |icon, label: &str, act, on| Entry::Item { icon, label: label.into(), act, on };
                let v = vec![
                    Entry::Title(name),
                    item("sliders-horizontal", "Customise", 1),
                    on("lock", "Lock in place", 2, c.locked),
                    on("layers", "Keep above windows", 3, c.on_top),
                    Entry::Sep,
                    item("eye-off", "Hide", 4),
                    item("trash-2", "Remove", 5),
                    Entry::Sep,
                    item("settings-2", "Seny UI settings", 6),
                ];
                let id = c.id;
                self.open_menu(v, MenuFor::Widget(id), (cx, cy), None);
            }
            _ => {}
        }
    }

    fn widget_action(&mut self, a: &str, k: f32) {
        let dur = self.data.media.duration;
        let c = match a {
            "play_pause" => media::Cmd::PlayPause,
            "next" => media::Cmd::Next,
            "prev" => media::Cmd::Prev,
            "seek" => media::Cmd::Seek(k as f64 * dur),
            "shuffle" => media::Cmd::Shuffle,
            "repeat" => media::Cmd::Repeat,
            "mute" => {
                let _ = self.to_volume.send(Vol::Mute);
                return;
            }
            "volume" => {
                let _ = self.to_volume.send(Vol::Set(k));
                return;
            }
            "open_player" => return self.open_player(),
            a => {
                // Skins come from other people: links yes, programs no.
                if let Some(u) = a.strip_prefix("open:") {
                    if ["https://", "http://", "spotify:", "ms-settings:"].iter().any(|s| u.to_lowercase().starts_with(s)) {
                        shell::open(u);
                    }
                }
                return;
            }
        };
        if !self.data.media.present && matches!(c, media::Cmd::PlayPause) {
            return self.open_player();
        }
        let _ = self.to_media.send(c);
    }

    fn open_player(&mut self) {
        let app = if MAC && self.data.media.app == "Music" { "/music.app" } else { "spotify" };
        if let Some(w) = self.tasks.wins.iter().find(|w| w.key.to_lowercase().contains(app)) {
            tasks::activate(w.h);
        } else {
            shell::open("spotify:");
        }
    }

    // ---- popups ----

    fn close_popups(&mut self) {
        self.panel_win = None;
        self.quick_win = None;
        self.menu_win = None;
        self.tip_win = None;
        self.sh.quick_open.store(false, Ordering::Relaxed);
    }

    /// Opens a glass window next to `anchor` on display `mi`.
    fn popup(&mut self, size: (f32, f32), mi: usize, anchor: Anchor) -> Option<Popup> {
        let m = self.mons[mi].clone();
        // Next to the bar even where windows may pass below it.
        let a = self.beside_bar(mi, bar::depth(&self.cfg.bar));
        let g = (10.0 * m.s) as i32;
        // Small screens still have to fit the whole panel next to the bar.
        let s = m.s.min((a.right - a.left - 2 * g) as f32 / size.0).min((a.bottom - a.top - 2 * g) as f32 / size.1).max(0.4);
        let (pw, ph) = ((size.0 * s) as i32, (size.1 * s) as i32);
        let (x, y, from) = match anchor {
            Anchor::Bar(at) => {
                let along = (at * m.s) as i32;
                match self.cfg.bar.edge {
                    Edge::Bottom => (m.r.left + along - pw / 2, a.bottom - ph - g, (0.0, 1.0)),
                    Edge::Top => (m.r.left + along - pw / 2, a.top + g, (0.0, -1.0)),
                    Edge::Left => (a.left + g, m.r.top + along - ph / 2, (-1.0, 0.0)),
                    Edge::Right => (a.right - pw - g, m.r.top + along - ph / 2, (1.0, 0.0)),
                }
            }
            Anchor::Point(x, y) => (x, if y + ph > a.bottom - g { y - ph } else { y }, (0.0, 0.4)),
            Anchor::Center => ((a.left + a.right - pw) / 2, (a.top + a.bottom - ph) / 2, (0.0, 0.6)),
        };
        let x = x.clamp(a.left + g, (a.right - pw - g).max(a.left + g));
        let y = y.clamp(a.top + g, (a.bottom - ph - g).max(a.top + g));
        // Photograph what is behind before we cover it.
        // Where that is not allowed, the wallpaper stands in for it.
        let (sx, sy, sw, sh) = m.screen();
        let glass = grab(m.full, 8).as_ref().or(self.raw[mi].as_ref()).and_then(|p| Backdrop::new(p.as_ref(), (sx, sy), (sw, sh), 48.0 * m.s));
        let win = LWin::new(true, true, false, None)?;
        Some(Popup {
            win, ui: Ui::default(), pm: Pixmap::new(pw.max(1) as u32, ph.max(1) as u32), back: None, glass, scale: s, size, at: (x, y),
            born: clock(), settled: false, mon: mi, live: false, closing: None, dirty: true, from, next: 0.0,
        })
    }

    fn toggle_panel(&mut self, mi: usize, anchor: Anchor) {
        self.menu_win = None;
        if let Some(p) = &mut self.panel_win {
            p.closing.get_or_insert(clock());
            return;
        }
        self.quick_win = None;
        self.sh.quick_open.store(false, Ordering::Relaxed);
        self.panel_win = self.popup((panel::W, panel::H), mi, anchor);
        self.panel.refresh();
    }

    fn show_panel(&mut self, page: Page, widget: Option<u32>) {
        if self.panel_win.is_none() {
            self.toggle_panel(0, Anchor::Center);
        }
        if let Some(p) = &mut self.panel_win {
            p.closing = None;
            self.panel.show(page, widget, &mut p.ui);
            p.dirty = true;
        }
    }

    fn toggle_quick(&mut self, mi: usize, at: f32) {
        self.menu_win = None;
        if let Some(p) = &mut self.quick_win {
            p.closing.get_or_insert(clock());
            return;
        }
        if !self.panel.pinned {
            self.panel_win = None;
        }
        self.view = View::Main;
        self.sh.quick_open.store(true, Ordering::Relaxed);
        let _ = self.to_control.send(Ctl::Refresh);
        let h = quick::height(self.view, &self.quick);
        self.quick_win = self.popup((quick::W, h), mi, Anchor::Bar(at));
    }

    fn open_menu(&mut self, v: Vec<Entry>, f: MenuFor, at: (i32, i32), bar: Option<(usize, f32)>) {
        self.tip_win = None;
        let size = menu::size(&mut self.g, &v);
        let mi = bar.map(|b| b.0).unwrap_or_else(|| self.mons.iter().position(|m| at.0 >= m.r.left && at.0 < m.r.right && at.1 >= m.r.top && at.1 < m.r.bottom).unwrap_or(0));
        let a = match bar {
            Some((_, x)) => Anchor::Bar(x),
            None => Anchor::Point(at.0, at.1),
        };
        if let Some(p) = self.popup(size, mi, a) {
            self.menu_win = Some((p, v, f));
        }
    }

    fn popup_event(p: &mut Popup, e: Ev) {
        p.dirty = true;
        let i = &mut p.ui.inp;
        match e {
            Ev::Move(x, y, ..) => {
                (i.x, i.y, i.inside) = (x as f32 / p.scale, y as f32 / p.scale, true);
            }
            Ev::Down => (i.down, i.pressed) = (true, true),
            Ev::Up => (i.down, i.released) = (false, true),
            Ev::Wheel(d) => i.wheel += d,
            Ev::Leave => i.inside = false,
            Ev::Char(c) if !c.is_control() => i.text.push(c),
            Ev::Key(k) => {
                let k = VIRTUAL_KEY(k);
                let c = ctrl();
                let key = match k {
                    VK_BACK => Key::Back,
                    VK_DELETE => Key::Del,
                    VK_LEFT => Key::Left,
                    VK_RIGHT => Key::Right,
                    VK_HOME => Key::Home,
                    VK_END => Key::End,
                    VK_RETURN => Key::Enter,
                    VK_ESCAPE => Key::Esc,
                    VK_A if c => Key::All,
                    VK_C if c => Key::Copy,
                    VK_X if c => Key::Cut,
                    VK_V if c => Key::Paste(clipboard_text().unwrap_or_default()),
                    _ => return,
                };
                i.keys.push(key);
            }
            _ => {}
        }
    }

    /// Opening and closing motion. Returns false once a closed popup is done.
    fn motion(p: &mut Popup, now: f64) -> bool {
        let t = match p.closing {
            Some(c) => 1.0 - ((now - c) / 0.13).clamp(0.0, 1.0),
            // The first picture can take longer than the turn it was drawn in.
            None => ((now - p.born) / 0.22).clamp(0.0, 1.0),
        } as f32;
        p.settled = p.closing.is_none() && t >= 1.0;
        let e = 1.0 - (1.0 - t).powi(3);
        let d = (1.0 - e) * 14.0 * p.scale;
        p.win.place(p.at.0 + (p.from.0 * d) as i32, p.at.1 + (p.from.1 * d) as i32, e);
        !(p.closing.is_some() && t <= 0.0)
    }

    fn frame_popup(p: &mut Popup, g: &mut Gfx, dt: f32, draw: impl FnOnce(&mut Painter, &mut Ui)) {
        let Some(pm) = &mut p.pm else { return };
        match &p.back {
            Some(b) => pm.data_mut().copy_from_slice(b.data()),
            None => pm.fill(tiny_skia::Color::TRANSPARENT),
        }
        let mut pt = Painter::new(pm, g, p.scale).with_backdrop(p.glass.as_ref(), (p.at.0 as f32, p.at.1 as f32));
        p.ui.begin(dt);
        draw(&mut pt, &mut p.ui);
        p.dirty = p.ui.busy;
        if let Some(s) = p.ui.copied.take() {
            set_clipboard(&s);
        }
        let first = !p.win.shown;
        if p.settled || first {
            p.win.present(pm, p.at.0, p.at.1, if first { 0.0 } else { 1.0 });
        } else {
            let (x, y, a) = (p.win.x, p.win.y, p.win.alpha);
            p.win.present(pm, x, y, a);
        }
        if first {
            p.win.focus();
            p.born = clock();
        }
    }

    fn draw_panel(&mut self, now: f64, dt: f32) {
        let Some(mut p) = self.panel_win.take() else { return };
        // Songs move on by themselves; everything else waits for input.
        if p.dirty || now >= p.next {
            p.next = now + 0.25;
            if p.back.is_none() {
                let tint = Col { a: self.cfg.general.panel_opacity, ..Col::parse(&self.cfg.general.tint).unwrap_or(th::NIGHT) };
                if let Some(mut b) = p.pm.as_ref().and_then(|q| Pixmap::new(q.width(), q.height())) {
                    let glass = if p.live { self.glass[p.mon].as_ref() } else { p.glass.as_ref() };
                    Panel::back(&mut Painter::new(&mut b, &mut self.g, p.scale).with_backdrop(glass, (p.at.0 as f32, p.at.1 as f32)), tint);
                    p.back = Some(b);
                }
            }
            let header = p.ui.inp.pressed && p.ui.inp.y < 68.0 && !p.ui.open();
            let esc = p.ui.inp.keys.contains(&Key::Esc) && !p.ui.open() && !p.ui.typing();
            let mut acts = vec![];
            let (pn, cfg, data, demo, skins, walls, names, note, wn) =
                (&mut self.panel, &mut self.cfg, &self.data, &self.demo, &self.skins, &self.walls, &self.names, &self.city_note, &self.wall_note);
            Self::frame_popup(&mut p, &mut self.g, dt, |pt, ui| {
                let mut m = Model { cfg, data, demo, skins, walls, displays: names, city_note: note, wall_note: wn };
                acts = pn.draw(pt, ui, &mut m);
            });
            if header && !p.ui.hand {
                let c = cursor();
                self.grab = Some((c.0 - p.at.0, c.1 - p.at.1));
            }
            if esc {
                p.closing.get_or_insert(now);
            }
            self.panel_win = Some(p);
            for a in acts {
                self.act(a);
            }
        } else {
            self.panel_win = Some(p);
        }
        if let (Some((ox, oy)), Some(p)) = (self.grab, &mut self.panel_win) {
            if !left_down() {
                self.grab = None;
            }
            let c = cursor();
            let at = (c.0 - ox, c.1 - oy);
            if at != p.at {
                p.at = at;
                p.back = None;
                p.dirty = true;
            }
        }
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Close => {
                if let Some(p) = &mut self.panel_win {
                    p.closing.get_or_insert(clock());
                }
            }
            Act::AddWalls => self.pick(Pick::Wall, "Add wallpapers", "Pictures and videos", &wall::IMAGE.iter().chain(wall::VIDEO).map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";")),
            Act::AddSkin => self.pick(Pick::Skin, "Add a skin", "Seny skins", "*.zip;*.senyskin"),
            Act::AddFont => self.pick(Pick::Font, "Add fonts", "Fonts", "*.ttf;*.otf"),
            Act::OpenWalls => shell::open(&data_dir().join("wallpapers").to_string_lossy()),
            Act::OpenSkins => shell::open(&data_dir().join("skins").to_string_lossy()),
            Act::OpenData => shell::open(&data_dir().to_string_lossy()),
            Act::OpenLicenses => shell::open(&exe_dir().join("licenses").to_string_lossy()),
            Act::RemoveWall(k) => {
                // Only copies we made ourselves; the original file stays where it was.
                let p = data_dir().join("wallpapers").join(&k);
                if self.cfg.wallpaper.current == k {
                    self.cfg.wallpaper.current = Config::default().wallpaper.current;
                }
                self.cfg.wallpaper.per_display.retain(|_, v| *v != k);
                self.apply_wall();
                std::thread::spawn(move || {
                    // The player lets go of the file a moment later.
                    for _ in 0..20 {
                        if std::fs::remove_file(&p).is_ok() || !p.exists() {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                });
                self.walls.retain(|w| w.key != k);
            }
            Act::CopySkin(id) => {
                if let Some(s) = self.skins.iter().find(|s| s.id == id) {
                    let base = data_dir().join("skins");
                    let to = (1..).map(|n| base.join(format!("{id}-{n}"))).find(|p| !p.exists()).unwrap_or(base.join(&id));
                    if let Err(e) = copy_dir(&s.dir, &to) {
                        log(&format!("copy skin: {e}"));
                    }
                    let f = to.join("skin.toml");
                    if let Ok(t) = std::fs::read_to_string(&f) {
                        let _ = std::fs::write(&f, t.replacen(&format!("name = \"{}\"", s.name), &format!("name = \"My {}\"", s.name), 1));
                    }
                    self.load_skins();
                    shell::open(&f.to_string_lossy());
                }
            }
            Act::FindCity(c) => {
                if c.is_empty() {
                    self.cfg.general.city.clear();
                    self.city_note.clear();
                    let _ = self.to_sky.send(Sky::Place(0.0, 0.0, String::new()));
                } else {
                    self.city_note = format!("Looking for {c}");
                    let _ = self.to_sky.send(Sky::Find(c));
                }
            }
            Act::PlayPause => self.widget_action("play_pause", 0.0),
            Act::Next => self.widget_action("next", 0.0),
            Act::Prev => self.widget_action("prev", 0.0),
            Act::Seek(t) => {
                let _ = self.to_media.send(media::Cmd::Seek(t));
                self.data.media.position = t;
                self.data.media.stamp = clock();
            }
            Act::Volume(v) => self.set_volume(v),
            Act::Mute => {
                let _ = self.to_volume.send(Vol::Mute);
            }
            Act::OpenPlayer => self.open_player(),
            Act::Quit => self.quitting = true,
            Act::ResetAll => {
                let d = Config { bar: Bar { pins: self.cfg.bar.pins.clone(), pins_read: true, ..Bar::default() }, ..Config::default() };
                self.cfg = d;
                self.panel.refresh();
            }
        }
    }

    fn set_volume(&mut self, v: f32) {
        self.data.volume = v as f64;
        let _ = self.to_volume.send(Vol::Set(v));
    }

    fn pick(&self, what: Pick, title: &'static str, label: &'static str, pat: &str) {
        let (sh, pat) = (self.sh.clone(), pat.to_string());
        let go = move || sh.send(Msg::Picked(what, shell::pick(title, label, &pat)));
        if MAC {
            // Dialogs belong to the main thread there.
            go();
        } else {
            std::thread::spawn(go);
        }
    }

    fn picked(&mut self, what: Pick, v: Vec<PathBuf>) {
        match what {
            Pick::Wall => {
                let dir = data_dir().join("wallpapers");
                let mut last = None;
                for p in v {
                    if let Some(n) = p.file_name() {
                        if wall::kind(&p).is_none() {
                            continue;
                        }
                        let to = dir.join(n);
                        if p != to {
                            if let Err(e) = std::fs::copy(&p, &to) {
                                log(&format!("copy {}: {e}", p.display()));
                                continue;
                            }
                        }
                        last = Some(n.to_string_lossy().into_owned());
                    }
                }
                if let Some(k) = last {
                    self.load_walls();
                    self.cfg.wallpaper.current = k;
                    self.cfg.wallpaper.per_display.clear();
                    self.cfg.wallpaper.enabled = true;
                }
            }
            Pick::Skin => {
                for p in v {
                    if let Err(e) = unpack_skin(&p) {
                        log(&format!("skin {}: {e}", p.display()));
                    }
                }
                self.load_skins();
            }
            Pick::Font => {
                for p in v {
                    if let (Some(n), Ok(b)) = (p.file_name(), std::fs::read(&p)) {
                        let _ = std::fs::write(data_dir().join("fonts").join(n), &b);
                        self.g.add_font(b);
                    }
                }
                self.panel.refresh();
                self.dirty_all();
            }
        }
        if let Some(p) = &mut self.panel_win {
            p.dirty = true;
            p.win.focus();
        }
    }

    fn draw_quick(&mut self, dt: f32) {
        let Some(mut p) = self.quick_win.take() else { return };
        let h = quick::height(self.view, &self.quick);
        if (h - p.size.1).abs() > 0.5 {
            // Grow away from the bar.
            let ph = (h * p.scale) as i32;
            let old = (p.size.1 * p.scale) as i32;
            if self.cfg.bar.edge != Edge::Top {
                p.at.1 += old - ph;
            }
            p.size.1 = h;
            p.pm = Pixmap::new((quick::W * p.scale) as u32, ph.max(1) as u32);
            p.dirty = true;
        }
        if p.dirty {
            let esc = p.ui.inp.keys.contains(&Key::Esc);
            let tint = Col { a: self.cfg.general.panel_opacity, ..Col::parse(&self.cfg.general.tint).unwrap_or(th::NIGHT) };
            let mut acts = vec![];
            let (q, d, v) = (&self.quick, &self.data, &mut self.view);
            Self::frame_popup(&mut p, &mut self.g, dt, |pt, ui| {
                acts = quick::draw(pt, ui, h, q, d, v, tint);
                ui.end(pt, quick::W, h);
            });
            if esc {
                p.closing.get_or_insert(clock());
            }
            self.quick_win = Some(p);
            for a in acts {
                self.quick_act(a);
            }
        } else {
            self.quick_win = Some(p);
        }
    }

    fn leave_quick(&mut self) {
        if let Some(p) = &mut self.quick_win {
            p.closing.get_or_insert(clock());
        }
    }

    fn quick_act(&mut self, a: quick::Act) {
        use quick::Act as Q;
        let close = matches!(a, Q::Open(_) | Q::PeekTaskbar | Q::OpenProc(_) | Q::WifiSettings);
        let _ = match a {
            Q::Wifi(on) => {
                self.quick.st.wifi_on = on;
                self.to_control.send(Ctl::Wifi(on)).is_ok()
            }
            Q::Bluetooth(on) => {
                self.quick.bluetooth = Some(on);
                self.to_control.send(Ctl::Bluetooth(on)).is_ok()
            }
            Q::Connect(s) => self.to_control.send(Ctl::Connect(s)).is_ok(),
            Q::WifiSettings => {
                // Windows asks for the password, so we never handle it.
                shell::open("ms-availablenetworks:");
                true
            }
            Q::Volume(v) => {
                self.set_volume(v);
                true
            }
            Q::Mute => self.to_volume.send(Vol::Mute).is_ok(),
            Q::AppVolume(id, v) => {
                if let Some(x) = self.quick.apps.iter_mut().find(|x| x.id == id) {
                    x.volume = v;
                }
                self.to_volume.send(Vol::App(id, v)).is_ok()
            }
            Q::Brightness(b) => {
                self.quick.brightness = Some(b);
                self.to_control.send(Ctl::Brightness(b)).is_ok()
            }
            Q::OpenProc(e) => {
                tasks::launch(&e);
                true
            }
            Q::EndProc(pid) => {
                self.quick.procs.retain(|p| p.pid != pid);
                self.to_control.send(Ctl::End(pid)).is_ok()
            }
            Q::Open(s) => {
                shell::open(s);
                true
            }
            Q::PeekTaskbar => {
                self.peek_until = clock() + 12.0;
                shell::restore_taskbar();
                true
            }
            Q::Refresh => self.to_control.send(Ctl::Refresh).is_ok(),
        };
        if close {
            if let Some(p) = &mut self.quick_win {
                p.closing.get_or_insert(clock());
            }
        } else if let Some(p) = &mut self.quick_win {
            p.dirty = true;
        }
    }

    fn draw_menu(&mut self, dt: f32) {
        let Some((mut p, v, f)) = self.menu_win.take() else { return };
        let mut hit = None;
        if p.dirty {
            let esc = p.ui.inp.keys.contains(&Key::Esc);
            let (w, h) = p.size;
            Self::frame_popup(&mut p, &mut self.g, dt, |pt, ui| {
                hit = menu::draw(pt, ui, w, h, &v);
                ui.end(pt, w, h);
            });
            if esc {
                p.closing.get_or_insert(clock());
            }
        }
        match hit {
            Some(n) => self.menu_act(n, f),
            None => self.menu_win = Some((p, v, f)),
        }
    }

    fn menu_act(&mut self, n: u32, f: MenuFor) {
        match f {
            MenuFor::Widget(id) => {
                let Some(i) = self.cfg.widgets.iter().position(|w| w.id == id) else { return };
                let w = &mut self.cfg.widgets[i];
                match n {
                    1 => self.show_panel(Page::Widgets, Some(id)),
                    2 => w.locked = !w.locked,
                    3 => w.on_top = !w.on_top,
                    4 => w.hidden = true,
                    5 => {
                        self.cfg.widgets.remove(i);
                    }
                    _ => self.show_panel(Page::Widgets, None),
                }
            }
            MenuFor::App(k) => {
                let ws: Vec<isize> = self.tasks.wins.iter().filter(|w| w.key == k).map(|w| w.h).collect();
                match n {
                    1 => tasks::launch(&k),
                    2 => match self.cfg.bar.pins.iter().position(|p| *p == k) {
                        Some(i) => {
                            self.cfg.bar.pins.remove(i);
                        }
                        None => self.cfg.bar.pins.push(k),
                    },
                    3 => ws.into_iter().for_each(tasks::close),
                    4 => self.move_pin(&k, -1),
                    5 => self.move_pin(&k, 1),
                    n if n >= 100 => {
                        if let Some(h) = ws.get(n as usize - 100) {
                            tasks::activate(*h);
                        }
                    }
                    _ => {}
                }
                self.scan_at = 0.0;
            }
            MenuFor::Bar(mon, at) => match n {
                7 => self.toggle_quick(mon, at),
                1 => self.show_panel(Page::Taskbar, None),
                2 => self.show_panel(Page::Wallpaper, None),
                3 => shell::open("taskmgr"),
                4 => shell::show_desktop(),
                5 => self.quick_act(quick::Act::PeekTaskbar),
                _ => self.quitting = true,
            },
        }
    }

    fn move_pin(&mut self, k: &str, d: i32) {
        let p = &mut self.cfg.bar.pins;
        if let Some(i) = p.iter().position(|x| x == k) {
            let j = (i as i32 + d).clamp(0, p.len() as i32 - 1) as usize;
            p.swap(i, j);
        }
    }

    /// Where the bar's window is right now, and how solid.
    fn slid(c: &Bar, m: &Mon, b: &BarWin) -> (i32, i32, f32) {
        let e = 1.0 - (1.0 - b.pop.phase).powi(3);
        let k = if c.reveal == Reveal::Slide { ((bar::depth(c) + 2.0) * m.s * (1.0 - e)) as i32 } else { 0 };
        let (x, y) = (b.rect.left, b.rect.top);
        let (x, y) = match c.edge {
            Edge::Bottom => (x, y + k),
            Edge::Top => (x, y - k),
            Edge::Left => (x - k, y),
            Edge::Right => (x + k, y),
        };
        (x, y, if c.reveal == Reveal::Fade { e } else { 1.0 })
    }

    /// Finds out where Start or Search is open. Windows shows its taskbar with
    /// them, so ours comes along too.
    #[cfg(windows)]
    fn look_for_start(&mut self, now: f64) {
        let f = unsafe { GetForegroundWindow() };
        let id = f.0 as isize;
        if id != self.shell_ui.0 {
            self.shell_ui = (id, id != 0 && !self.is_ours(id) && tasks::is_shell_ui(f));
            self.launcher_at = 0.0;
        }
        if now < self.launcher_at {
            return;
        }
        self.launcher_at = now + 0.05;
        self.start_on = (self.shell_ui.1 || self.launcher.open()).then(|| {
            let mut r = RECT::default();
            let _ = unsafe { GetWindowRect(f, &mut r) };
            let (x, y) = if self.shell_ui.1 { ((r.left + r.right) / 2, (r.top + r.bottom) / 2) } else { cursor() };
            self.mons.iter().position(|m| x >= m.r.left && x < m.r.right && y >= m.r.top && y < m.r.bottom).unwrap_or(0)
        });
    }

    /// The Dock has nothing of the kind.
    #[cfg(target_os = "macos")]
    fn look_for_start(&mut self, _now: f64) {}

    fn draw_bar(&mut self, i: usize, now: f64, dt: f32) -> bool {
        let open = self.panel_win.is_some();
        let mon = self.bars[i].mon;
        let popup = self.panel_win.as_ref().is_some_and(|p| p.mon == mon)
            || self.quick_win.as_ref().is_some_and(|p| p.mon == mon)
            || self.menu_win.as_ref().is_some_and(|p| p.0.mon == mon);
        let full = self.fullscreen.get(mon) == Some(&true);
        let start = self.start_on == Some(mon);
        let b = &mut self.bars[i];
        let m = &self.mons[b.mon];
        let c = &self.cfg.bar;
        // Come up when pointed at, go away unless the pointer or a popup needs the bar.
        let (cx, cy) = cursor();
        let on_mon = cx >= m.r.left && cx < m.r.right && cy >= m.r.top && cy < m.r.bottom;
        let (away, along, lo, hi) = match c.edge {
            Edge::Bottom => (m.r.bottom - 1 - cy, cx, b.rect.left, b.rect.right),
            Edge::Top => (cy - m.r.top, cx, b.rect.left, b.rect.right),
            Edge::Left => (cx - m.r.left, cy, b.rect.top, b.rect.bottom),
            Edge::Right => (m.r.right - 1 - cx, cy, b.rect.top, b.rect.bottom),
        };
        let at = (along - lo).clamp(0, (hi - lo).max(1)) as f32 / m.s;
        let mut show = true;
        if c.autohide {
            let gone = b.pop.phase <= 0.0;
            let touch = on_mon && away < (c.zone * m.s).max(1.0) as i32 && !(gone && left_down());
            b.edge = if touch { b.edge.or(Some(now)) } else { None };
            // Over a film the pointer has to rest there for a moment. Games, which
            // hide the pointer, keep the edge to themselves.
            let near = b.edge.is_some_and(|t| !full || !gone || (now - t > 0.35 && cursor_visible()));
            let reach = ((bar::depth(c) + 8.0) * m.s) as i32;
            // Room beside a short bar, so it stays while the pointer is on its way.
            let slack = (if c.hugs() { 72.0 } else { 16.0 } * m.s) as i32;
            // Gaps between bubbles are not windows, so go by position, not by hover.
            let over = !gone && on_mon && away < reach && along > lo - slack && along < hi + slack;
            if near || over || popup || start {
                b.keep = b.keep.max(now + c.linger as f64);
            }
            show = now <= b.keep;
        }
        if show != b.pop.showing || (b.pop.phase <= 0.0 && !b.blank) {
            b.pop.showing = show;
            if show {
                // Something else may have gone on top in the meantime.
                b.front = None;
            }
            // Without a pointer nearby it opens from the middle.
            b.pop.origin = if on_mon && away < (bar::depth(c) * 2.0 * m.s) as i32 { at } else { (hi - lo) as f32 / m.s / 2.0 };
        }
        // Games and films get the whole screen, until the bar is called for.
        let front = !full || start || popup || (c.autohide && (show || b.pop.phase > 0.0));
        if b.front != Some(front) {
            if front && b.front.is_none() {
                // Leaving the top row and coming back puts it above everything
                // else up there. The bar is still invisible at this point.
                b.win.z(HWND_NOTOPMOST);
            }
            b.front = Some(front);
            b.win.z(if front { HWND_TOPMOST } else { HWND_BOTTOM });
        }
        let sliding = if show { b.pop.phase < 1.0 } else { b.pop.phase > 0.0 };
        if sliding {
            let secs = match (c.reveal, show) {
                (Reveal::Bubble, true) => 0.62,
                (Reveal::Bubble, false) => 0.34,
                (Reveal::Slide, _) => 0.24,
                (Reveal::Fade, _) => 0.18,
            };
            b.pop.phase = (b.pop.phase + (if show { dt } else { -dt }) / secs).clamp(0.0, 1.0);
        }
        if b.pop.phase <= 0.0 && b.blank {
            b.ui.inp = Default::default();
            b.tip = None;
            return false;
        }
        b.blank = b.pop.phase <= 0.0;
        b.fresh |= b.blank;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let d = &self.data;
        (d.now.format(if c.seconds { "%d%H%M%S" } else { "%d%H%M" }).to_string(), d.media.present, d.media.playing, &d.media.title, d.media.cover.is_some()).hash(&mut h);
        (bar::wifi_icon(&self.status), bar::volume_icon(d), bar::battery_icon(d), d.battery >= 0.0, open).hash(&mut h);
        for it in &self.items {
            (&it.key, &it.title, it.windows, it.active, it.alert, it.icon.is_some()).hash(&mut h);
        }
        let sig = h.finish();
        if sig != b.sig || b.dirty {
            b.ui.flat = None;
        }
        // Sliding and fading only move the finished picture.
        if sliding && c.reveal != Reveal::Bubble && !b.dirty && !b.ui.busy && sig == b.sig && !b.fresh {
            let (x, y, fade) = Self::slid(c, m, b);
            b.win.place(x, y, fade);
            return true;
        }
        if !(b.dirty || b.ui.busy || sliding || sig != b.sig) {
            return false;
        }
        b.sig = sig;
        b.dirty = false;
        let l = bar::layout(c, d, &self.items, m.lw(), m.lh(), &mut self.g);
        let (x, y) = (m.r.left + (l.rect.0 * m.s).round() as i32, m.r.top + (l.rect.1 * m.s).round() as i32);
        let (pw, ph) = (((l.rect.2 * m.s).round() as u32).max(1), ((l.rect.3 * m.s).round() as u32).max(1));
        b.rect = RECT { left: x, top: y, right: x + pw as i32, bottom: y + ph as i32 };
        if b.pm.as_ref().is_none_or(|p| (p.width(), p.height()) != (pw, ph)) {
            b.pm = Pixmap::new(pw, ph);
        }
        let (ox, oy, fade) = Self::slid(c, m, b);
        let Some(pm) = &mut b.pm else { return false };
        pm.fill(tiny_skia::Color::TRANSPARENT);
        let mut p = Painter::new(pm, &mut self.g, m.s).with_backdrop(self.bar_glass[b.mon].as_ref(), (x as f32, y as f32));
        b.ui.begin(dt);
        let pop = if c.reveal == Reveal::Bubble { b.pop } else { bar::Pop::FULL };
        let (ev, tip) = bar::draw(&mut p, &mut b.ui, c, d, &self.status, &self.items, &l, open, &pop);
        b.ui.end(&mut p, l.rect.2, l.rect.3);
        b.fresh = false;
        b.win.present(pm, ox, oy, fade);
        let start = if c.edge.vertical() { l.rect.1 } else { l.rect.0 };
        b.tip = tip.map(|(s, at)| {
            let t0 = b.tip.as_ref().filter(|t| t.0 == s).map_or(now, |t| t.2);
            (s, at + start, t0)
        });
        let busy = b.ui.busy || sliding;
        for e in ev {
            self.bar_event(e, mon, start);
        }
        busy
    }

    fn bar_event(&mut self, e: Event, mon: usize, start: f32) {
        self.tip_win = None;
        for b in &mut self.bars {
            b.tip = None;
        }
        let (ix, iy) = self.bars.iter().find(|b| b.mon == mon).map_or((0.0, 0.0), |b| (b.ui.inp.x, b.ui.inp.y));
        let at = start + if self.cfg.bar.edge.vertical() { iy } else { ix };
        if !matches!(e, Event::Quick | Event::Volume(_)) {
            self.leave_quick();
        }
        if matches!(e, Event::Start | Event::Search | Event::Tasks | Event::Clock) {
            // Windows takes a moment to open those.
            let now = clock();
            self.launcher_at = 0.0;
            self.bars.iter_mut().filter(|b| b.mon == mon).for_each(|b| b.keep = b.keep.max(now + 1.2));
        }
        match e {
            Event::Seny => self.toggle_panel(mon, Anchor::Bar(at)),
            Event::Start => shell::start(),
            Event::Search => shell::search(),
            Event::Tasks => shell::overview(),
            Event::Quick => self.toggle_quick(mon, at),
            Event::Clock => shell::clock(),
            Event::Media => self.show_panel(Page::Music, None),
            Event::PlayPause => self.widget_action("play_pause", 0.0),
            Event::Next => self.widget_action("next", 0.0),
            Event::Volume(d) => {
                let _ = self.to_volume.send(Vol::Nudge(d));
            }
            Event::AppNew(k) => tasks::launch(&k),
            Event::App(k) => {
                self.tasks.scan();
                let ws: Vec<isize> = self.tasks.wins.iter().filter(|w| w.key == k).map(|w| w.h).collect();
                let cur = self.front;
                match ws.as_slice() {
                    [] => tasks::launch(&k),
                    [one] if *one == cur => tasks::minimise(*one),
                    // Step through the windows of one app, oldest next.
                    v if v.contains(&cur) => tasks::activate(v[v.len() - 1]),
                    v => tasks::activate(v[0]),
                }
                self.scan_at = 0.0;
            }
            Event::AppMenu(k, x) => {
                let ws: Vec<&tasks::Win> = self.tasks.wins.iter().filter(|w| w.key == k).collect();
                let name = self.apps.get(&k).map(|a| a.name.clone()).unwrap_or_default();
                let pin = self.cfg.bar.pins.iter().position(|p| *p == k);
                let mut v = vec![Entry::Title(name)];
                if ws.len() > 1 {
                    for (i, w) in ws.iter().take(8).enumerate() {
                        v.push(Entry::Item { icon: "app-window", label: w.title.clone(), act: 100 + i as u32, on: w.h == self.front });
                    }
                    v.push(Entry::Sep);
                }
                v.push(item("plus", if ws.is_empty() { "Open" } else if MAC { "Show" } else { "New window" }, 1));
                v.push(if pin.is_some() { item("pin-off", "Unpin from bar", 2) } else { item("pin", "Pin to bar", 2) });
                if let Some(i) = pin {
                    if i > 0 {
                        v.push(item("chevron-left", "Move back", 4));
                    }
                    if i + 1 < self.cfg.bar.pins.len() {
                        v.push(item("chevron-right", "Move forward", 5));
                    }
                }
                if !ws.is_empty() {
                    v.push(Entry::Sep);
                    v.push(item("x", &if MAC { "Quit this app".into() } else if ws.len() > 1 { format!("Close {} windows", ws.len()) } else { "Close window".into() }, 3));
                }
                self.open_menu(v, MenuFor::App(k), (0, 0), Some((mon, start + x)));
            }
            Event::BarMenu(x) => {
                let v = vec![
                    item("panel-bottom", if MAC { "Bar settings" } else { "Taskbar settings" }, 1),
                    item("image", "Change wallpaper", 2),
                    item("sliders-horizontal", "Wi-Fi, sound and brightness", 7),
                    Entry::Sep,
                    item("cpu", if MAC { "Activity Monitor" } else { "Task Manager" }, 3),
                    item("monitor", "Show desktop", 4),
                    item("app-window", if MAC { "Show the Dock" } else { "Show Windows taskbar" }, 5),
                    Entry::Sep,
                    item("power", "Quit Seny UI", 6),
                ];
                self.open_menu(v, MenuFor::Bar(mon, start + x), (0, 0), Some((mon, start + x)));
            }
        }
    }

    fn tooltip(&mut self, now: f64) -> f64 {
        let t = self.bars.iter().find_map(|b| b.tip.clone().map(|t| (b.mon, t)));
        let Some((mi, (s, at, since))) = t.filter(|_| self.menu_win.is_none() && self.panel_win.is_none() && self.quick_win.is_none()) else {
            self.tip_win = None;
            return now + 9.0;
        };
        if now < since + 0.45 {
            return since + 0.45;
        }
        if self.tip_win.as_ref().is_some_and(|w| w.1 == s) {
            return now + 9.0;
        }
        let m = &self.mons[mi];
        let ts = th::t(12.5).mid().max(360.0);
        let w = (self.g.measure(&s, &ts).0 + 24.0).ceil();
        let h = 30.0;
        let (pw, ph) = ((w * m.s) as i32, (h * m.s) as i32);
        let Some(mut pm) = Pixmap::new(pw.max(1) as u32, ph.max(1) as u32) else { return now + 9.0 };
        {
            let mut p = Painter::new(&mut pm, &mut self.g, m.s);
            p.rect(0.0, 0.0, w, h, 9.0, Col::rgba(0x101C29, 0.96));
            p.edge(0.0, 0.0, w, h, 9.0, th::EDGE);
            p.text(&s, 12.0, h / 2.0, &ts, th::TEXT);
        }
        let g = (8.0 * m.s) as i32;
        let along = (at * m.s) as i32;
        let a = &self.bars.iter().find(|b| b.mon == mi).map(|b| b.rect).unwrap_or_default();
        let (x, y) = match self.cfg.bar.edge {
            Edge::Bottom => (m.r.left + along - pw / 2, a.top - ph - g),
            Edge::Top => (m.r.left + along - pw / 2, a.bottom + g),
            Edge::Left => (a.right + g, m.r.top + along - ph / 2),
            Edge::Right => (a.left - pw - g, m.r.top + along - ph / 2),
        };
        let x = x.clamp(m.r.left + g, (m.r.right - pw - g).max(m.r.left + g));
        if self.tip_win.is_none() {
            self.tip_win = LWin::new(false, true, true, None).map(|w| (w, String::new()));
        }
        if let Some(t) = &mut self.tip_win {
            t.0.present(&pm, x, y, 1.0);
            t.1 = s;
        }
        now + 9.0
    }

    // ---- loop ----

    fn dirty_all(&mut self) {
        self.widgets.iter_mut().for_each(|w| w.dirty = true);
        self.bars.iter_mut().for_each(|b| b.dirty = true);
    }

    fn pull(&mut self) {
        let l = self.sh.live.lock().unwrap_or_else(|e| e.into_inner());
        self.data.bands = l.bands;
        self.data.level = l.level;
        if l.gen == self.live_gen {
            return;
        }
        self.live_gen = l.gen;
        let d = &mut self.data;
        let song = l.media.title != d.media.title || l.media.playing != d.media.playing || l.media.cover.is_some() != d.media.cover.is_some() || l.media.lyrics.len() != d.media.lyrics.len();
        d.media = l.media.clone();
        let sky = d.weather.temp != l.weather.temp || d.weather.city != l.weather.city || d.weather.ok != l.weather.ok;
        d.weather = l.weather.clone();
        if !left_down() {
            // While a slider is held, the hand is right and the echo is late.
            d.volume = l.volume;
        }
        d.muted = l.muted;
        let s = &l.stats;
        let power = (d.charging, d.battery >= 0.0) != (s.charging, s.battery >= 0.0);
        (d.cpu, d.ram, d.ram_used, d.ram_total, d.disk, d.disk_free) = (s.cpu, s.ram, s.ram_used, s.ram_total, s.disk, s.disk_free);
        (d.down, d.up, d.uptime, d.battery, d.charging) = (s.down, s.up, s.uptime, s.battery, s.charging);
        if l.stats_gen != self.stats_gen {
            self.stats_gen = l.stats_gen;
            d.hist_cpu.push_back(s.cpu as f32);
            d.hist_down.push_back((s.down / 5e6) as f32);
            for h in [&mut d.hist_cpu, &mut d.hist_down] {
                if h.len() > 60 {
                    h.pop_front();
                }
            }
        }
        let mut q = l.quick.clone();
        drop(l);
        for a in &mut q.apps {
            a.icon = self.apps.get(&a.id).and_then(|i| i.icon.clone());
        }
        for a in &mut q.procs {
            a.icon = self.apps.get(&a.exe).and_then(|i| i.icon.clone());
        }
        if left_down() {
            q.brightness = self.quick.brightness;
            q.apps.iter_mut().for_each(|a| {
                if let Some(o) = self.quick.apps.iter().find(|o| o.id == a.id) {
                    a.volume = o.volume;
                }
            });
        }
        self.status = q.st.clone();
        self.quick = q;
        if let Some(p) = &mut self.quick_win {
            p.dirty = true;
        }
        if song || sky {
            self.widgets.iter_mut().for_each(|w| w.dirty = true);
            if let Some(p) = &mut self.panel_win {
                p.dirty = true;
            }
        }
        if power {
            self.push_pause();
        }
    }

    fn messages(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::App(k, name, pm) => {
                    self.apps.insert(k, AppInfo { name, icon: pm.map(Arc::new) });
                    self.scan_at = 0.0;
                    self.live_gen = u64::MAX;
                }
                Msg::Thumb(k, pm) => {
                    if let Some(w) = self.walls.iter_mut().find(|w| w.key == k) {
                        w.thumb = Some(Arc::new(pm));
                    }
                    self.panel.refresh();
                    if let Some(p) = &mut self.panel_win {
                        p.dirty = true;
                    }
                }
                Msg::Poster(i, pm) => {
                    if self.mons.get(i).is_some() {
                        self.set_glass(i, &pm);
                    }
                }
                Msg::City(n, a, b) => {
                    let g = &mut self.cfg.general;
                    (g.city, g.lat, g.lon) = (n, a, b);
                    self.city_note.clear();
                }
                Msg::NoCity(s) => self.city_note = s,
                Msg::WallNote(s) => self.wall_note = s,
                Msg::Picked(w, v) => self.picked(w, v),
            }
            if let Some(p) = &mut self.panel_win {
                p.dirty = true;
            }
        }
    }

    fn events(&mut self) {
        for (h, e) in drain() {
            match e {
                Ev::Quit => self.quitting = true,
                Ev::EndSession => {
                    self.save();
                    self.quitting = true;
                }
                Ev::Display => self.slow_at = f64::NEG_INFINITY,
                Ev::Hotkey => self.toggle_panel(0, Anchor::Center),
                Ev::Tray(WM_LBUTTONUP) => self.toggle_panel(0, Anchor::Center),
                Ev::Tray(WM_RBUTTONUP) => {
                    let v = vec![item("settings-2", "Seny UI settings", 1), item("image", "Change wallpaper", 2), Entry::Sep, item("power", "Quit Seny UI", 6)];
                    self.open_menu(v, MenuFor::Bar(0, 0.0), cursor(), None);
                }
                Ev::TaskbarCreated => {
                    log("Explorer restarted, attaching again");
                    self.wall_cmd(wall::Cmd::Reattach);
                    self.setup_displays();
                }
                Ev::Shell(c, w) => {
                    // 6 with the high bit is a window asking for attention.
                    if c == 0x8006 && w != self.front {
                        self.alerts.insert(w);
                    }
                    self.scan_at = 0.0;
                }
                e => {
                    if let Some(i) = self.widgets.iter().position(|w| w.win.id() == h) {
                        self.widget_event(i, e);
                    } else if let Some(b) = self.bars.iter_mut().find(|b| b.win.id() == h) {
                        let s = self.mons[b.mon].s;
                        let i = &mut b.ui.inp;
                        b.dirty = true;
                        match e {
                            Ev::Move(x, y, ..) => (i.x, i.y, i.inside) = (x as f32 / s, y as f32 / s, true),
                            Ev::Down => {
                                (i.down, i.pressed) = (true, true);
                                self.menu_win = None;
                            }
                            Ev::Up => {
                                (i.down, i.released) = (false, true);
                                // Draw right away, so a quick double click is two clicks.
                                let k = self.bars.iter().position(|b| b.win.id() == h).unwrap_or(0);
                                self.draw_bar(k, clock(), 0.016);
                            }
                            Ev::Right => i.right = true,
                            Ev::Middle => i.middle = true,
                            Ev::Wheel(d) => i.wheel += d,
                            Ev::Leave => i.inside = false,
                            Ev::AppBar(1, _) => {
                                // Another bar moved; ask for our strip again.
                                if let Some((e, px)) = b.reserved {
                                    shell::reserve(b.win.hwnd, &self.mons[b.mon], e, px, false);
                                }
                            }
                            _ => {}
                        }
                    } else {
                        self.route_popup(h, e);
                    }
                }
            }
        }
    }

    /// macOS may still be passing the keyboard around while a window opens;
    /// that is no reason to close it again.
    fn keep_focus(p: &Popup, now: f64) -> bool {
        let keep = seny_core::MAC && p.closing.is_none() && now - p.born < 0.8;
        if keep {
            p.win.focus();
        }
        keep
    }

    fn route_popup(&mut self, h: isize, e: Ev) {
        let now = clock();
        // Only a window of another program closes our popups.
        let lost = e == Ev::Active(false) && another_app_in_front();
        if let Some((p, ..)) = self.menu_win.as_mut().filter(|p| p.0.win.id() == h) {
            if lost && !Self::keep_focus(p, now) {
                p.closing.get_or_insert(now);
            }
            Self::popup_event(p, e.clone());
        }
        if let Some(p) = self.quick_win.as_mut().filter(|p| p.win.id() == h) {
            if lost && !Self::keep_focus(p, now) {
                p.closing.get_or_insert(now);
            }
            Self::popup_event(p, e.clone());
        }
        if let Some(p) = self.panel_win.as_mut().filter(|p| p.win.id() == h) {
            if lost && !Self::keep_focus(p, now) && !self.panel.pinned {
                p.closing.get_or_insert(now);
            }
            let up = e == Ev::Up;
            Self::popup_event(p, e);
            if up {
                self.draw_panel(now, 0.016);
            }
        }
    }

    /// Carries out whatever changed in the settings since the last frame.
    fn diff(&mut self, now: f64) {
        if self.cfg == self.saved {
            return;
        }
        let old = std::mem::replace(&mut self.saved, self.cfg.clone());
        let c = &self.cfg;
        let (w, ow) = (&c.wallpaper, &old.wallpaper);
        if (w.enabled, &w.current, &w.per_display) != (ow.enabled, &ow.current, &ow.per_display) {
            if let Some(p) = &mut self.panel_win {
                (p.live, p.back) = (true, None);
            }
            self.wall_note.clear();
            self.apply_wall();
            self.panel.refresh();
            self.shuffle_at = now;
        } else if w != ow {
            self.wall_cmd(wall::Cmd::Look(self.look()));
            self.push_pause();
            if w.dim != ow.dim {
                self.redo_glass();
            }
        }
        if self.cfg.bar != old.bar {
            if self.cfg.bar.blur_amount != old.bar.blur_amount {
                self.redo_glass();
            }
            let (b, o) = (&self.cfg.bar, &old.bar);
            if (b.back, b.reveal, b.autohide, b.shape) != (o.back, o.reveal, o.autohide, o.shape) {
                // Play the entrance once, so you see what you picked.
                for w in &mut self.bars {
                    (w.pop.phase, w.blank) = (0.0, false);
                }
            }
            self.apply_bar();
            self.scan_at = 0.0;
        }
        if self.cfg.widgets != old.widgets || self.cfg.general.widgets != old.general.widgets {
            self.apply_widgets();
        }
        if self.cfg.music != old.music {
            self.push_music();
        }
        let (g, og) = (&self.cfg.general, &old.general);
        if g != og {
            if g.startup != og.startup {
                shell::startup(g.startup);
            }
            if (&g.tint, g.panel_opacity) != (&og.tint, og.panel_opacity) {
                if let Some(p) = &mut self.panel_win {
                    p.back = None;
                }
            }
            self.dirty_all();
        }
        if let Some(p) = &mut self.panel_win {
            p.dirty = true;
        }
        self.save_at = Some(now + 0.6);
    }

    fn save(&mut self) {
        self.save_at = None;
        let (f, t) = (data_dir().join("config.toml"), data_dir().join("config.toml.new"));
        if std::fs::write(&t, self.cfg.text()).is_ok() {
            if let Err(e) = std::fs::rename(&t, &f) {
                log(&format!("saving settings: {e}"));
            }
        }
    }

    /// One turn of the loop. Returns seconds until the next one is needed.
    pub fn tick(&mut self) -> Option<f64> {
        let now = clock();
        let dt = ((now - self.last) as f32).clamp(0.001, 0.05);
        self.last = now;
        self.data.clock = now;
        self.data.now = chrono::Local::now().naive_local();
        self.data.h24 = self.cfg.general.h24;
        self.data.fahrenheit = self.cfg.general.fahrenheit;
        self.data.lyric_offset = self.cfg.music.offset as f64;
        self.events();
        self.messages();
        self.pull();
        self.look_for_start(now);
        // Lists of windows and files can wait until the bar has finished moving.
        let moving = self.bars.iter().any(|b| b.pop.showing && b.pop.phase > 0.0 && b.pop.phase < 1.0 || !b.pop.showing && b.pop.phase > 0.0);
        if now >= self.scan_at && !moving {
            self.scan();
            self.scan_at = now + 1.0;
        }
        if now >= self.slow_at && !moving {
            let first = self.slow_at == f64::NEG_INFINITY;
            self.slow_at = now + 2.0;
            let m = monitors();
            if !m.is_empty() && (first || m.len() != self.mons.len()) && !same(&m, &self.mons) {
                self.setup_displays();
            }
            if self.stamp() != self.skin_stamp {
                self.load_skins();
                self.apply_widgets();
            }
            if self.widgets.iter().any(|w| !w.win.alive()) {
                self.widgets.retain(|w| w.win.alive());
                self.apply_widgets();
            }
            let mins = self.cfg.wallpaper.shuffle_minutes as f64;
            if mins > 0.0 && now - self.shuffle_at > mins * 60.0 && self.walls.len() > 1 {
                let i = self.walls.iter().position(|w| w.key == self.cfg.wallpaper.current).unwrap_or(0);
                self.cfg.wallpaper.current = self.walls[(i + 1) % self.walls.len()].key.clone();
                self.shuffle_at = now;
            }
        }
        if self.seny_bar() {
            if self.peek_until > 0.0 && now > self.peek_until {
                self.peek_until = 0.0;
                shell::hide_taskbar();
            } else if self.peek_until == 0.0 && now >= self.hide_at {
                self.hide_at = now + 0.1;
                shell::keep_hidden();
            }
        }
        self.draw_panel(now, dt);
        self.draw_quick(dt);
        self.draw_menu(dt);
        self.diff(now);
        if self.save_at.is_some_and(|t| now >= t) {
            self.save();
        }
        let mut next = now + 0.25;
        for p in [self.panel_win.as_mut(), self.quick_win.as_mut(), self.menu_win.as_mut().map(|m| &mut m.0)].into_iter().flatten() {
            if p.dirty || p.closing.is_some() || !p.settled {
                next = now;
            } else {
                next = next.min(p.next.max(now));
            }
        }
        if self.panel_win.as_mut().is_some_and(|p| (p.closing.is_some() || !p.settled) && !Self::motion(p, now)) {
            self.panel_win = None;
        }
        if self.quick_win.as_mut().is_some_and(|p| (p.closing.is_some() || !p.settled) && !Self::motion(p, now)) {
            self.quick_win = None;
            self.sh.quick_open.store(false, Ordering::Relaxed);
        }
        if self.menu_win.as_mut().is_some_and(|p| (p.0.closing.is_some() || !p.0.settled) && !Self::motion(&mut p.0, now)) {
            self.menu_win = None;
        }
        let mut smooth = [self.panel_win.as_ref(), self.quick_win.as_ref(), self.menu_win.as_ref().map(|m| &m.0)].into_iter().flatten().any(|p| p.closing.is_some() || !p.settled);
        for i in 0..self.bars.len() {
            if self.draw_bar(i, now, dt) {
                next = now;
                smooth = true;
            }
        }
        if self.cfg.bar.autohide {
            next = next.min(now + 0.015);
        }
        next = next.min(self.tooltip(now));
        for i in 0..self.widgets.len() {
            // Widgets hold their breath for the half second a bar needs to pop up.
            if moving && !self.widgets[i].dirty && self.widgets[i].drag.is_none() {
                continue;
            }
            next = next.min(self.draw_widget(i, now, dt));
        }
        // Text layouts age by drawn frames; a hidden bar should come back warm.
        let drawn = PRESENTED.load(Ordering::Relaxed);
        if drawn != self.drawn {
            self.drawn = drawn;
            self.g.end_frame();
        }
        if self.quitting {
            self.shutdown();
            return None;
        }
        if smooth && next_refresh() {
            // In step with the monitor, 60, 144 or 240 times a second.
            return Some((now + 1.0 / 250.0 - clock()).max(0.0));
        }
        // Sixty frames a second at most.
        Some((next - clock()).max(now + 1.0 / 60.0 - clock()).max(0.0))
    }

    fn shutdown(&mut self) {
        self.save();
        self.sh.quit.store(true, Ordering::Relaxed);
        for b in self.bars.drain(..) {
            shell::unreserve(b.win.hwnd);
        }
        shell::tray_icon(self.root, false);
        self.close_popups();
        self.widgets.clear();
        self.wall_cmd(wall::Cmd::Stop);
        shell::restore_taskbar();
    }
}

enum Anchor {
    /// Along the bar, logical units from the display's corner.
    Bar(f32),
    Point(i32, i32),
    Center,
}

fn same(a: &[Mon], b: &[Mon]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.r == y.r && x.s == y.s)
}

fn copy_dir(a: &Path, b: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(b)?;
    for e in std::fs::read_dir(a)?.flatten() {
        let t = b.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &t)?;
        } else {
            std::fs::copy(e.path(), t)?;
        }
    }
    Ok(())
}

/// Unpacks a skin archive into its own folder. Nothing may land outside of it.
fn unpack_skin(p: &Path) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let mut z = zip::ZipArchive::new(std::fs::File::open(p).map_err(|x| e(&x))?).map_err(|x| e(&x))?;
    let names: Vec<PathBuf> = (0..z.len()).filter_map(|i| z.by_index(i).ok().and_then(|f| f.enclosed_name())).collect();
    let roots: Vec<PathBuf> = names.iter().filter(|n| n.file_name().is_some_and(|f| f == "skin.toml")).filter_map(|n| n.parent().map(Path::to_path_buf)).collect();
    if roots.is_empty() {
        return Err("no skin.toml inside".into());
    }
    for r in roots {
        let id = r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.file_stem().unwrap_or_default().to_string_lossy().into_owned());
        let to = data_dir().join("skins").join(&id);
        let mut left = 200u64 << 20;
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(|x| e(&x))?;
            let Some(n) = f.enclosed_name() else { continue };
            let Ok(rel) = n.strip_prefix(&r) else { continue };
            // A skin is text and pictures. Leave everything else in the archive.
            let ext = rel.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if f.is_dir() || !["toml", "png", "jpg", "jpeg", "webp", "txt", "md", "ttf", "otf"].contains(&ext.as_str()) {
                continue;
            }
            left = left.checked_sub(f.size()).ok_or("the skin is too large")?;
            let t = to.join(rel);
            std::fs::create_dir_all(t.parent().unwrap_or(&to)).map_err(|x| e(&x))?;
            let mut o = std::fs::File::create(&t).map_err(|x| e(&x))?;
            std::io::copy(&mut std::io::Read::take(&mut f, 200 << 20), &mut o).map_err(|x| e(&x))?;
        }
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn skins_stay_in_their_folder() {
        let d = std::env::temp_dir().join("seny-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // SAFETY: the only test that touches the environment.
        unsafe { std::env::set_var("SENY_DATA", &d) };
        let f = d.join("a.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&f).unwrap());
        for n in ["mine/skin.toml", "mine/art/a.png", "mine/run.exe", "../evil.toml", "mine/../../evil.toml", "C:/evil.toml"] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"x").unwrap();
        }
        z.finish().unwrap();
        unpack_skin(&f).unwrap();
        let s = d.join("skins").join("mine");
        assert!(s.join("skin.toml").exists() && s.join("art").join("a.png").exists());
        assert!(!s.join("run.exe").exists());
        assert!(!d.join("evil.toml").exists() && !d.join("skins").join("evil.toml").exists() && !d.parent().unwrap().join("evil.toml").exists());
        assert!(unpack_skin(&d.join("missing.zip")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Uses the program like a person would and notes what does not work. Runs on
/// a real Mac before every release: `Seny --rehearse`.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub struct Rehearsal {
    step: usize,
    at: f64,
    video: f64,
    lines: Vec<(bool, String)>,
    /// When the current step began to wait for something slow.
    since: Option<f64>,
    last: f64,
    longest: f64,
}

#[cfg(target_os = "macos")]
impl Rehearsal {
    fn check(&mut self, what: &str, ok: bool, note: String) {
        println!("{} {what}: {note}", if ok { "ok  " } else { "FAIL" });
        self.lines.push((ok, what.into()));
    }
    /// Worth knowing, but a borrowed Mac without a real screen may lack it.
    fn hope(&mut self, what: &str, ok: bool, note: String) {
        println!("{} {what}: {note}", if ok { "ok  " } else { "WARN" });
    }
    /// True while it is worth waiting a little longer for `ok`.
    fn wait(&mut self, ok: bool) -> bool {
        let now = clock();
        let since = *self.since.get_or_insert(now);
        let more = !ok && now - since < 8.0;
        if !more {
            self.since = None;
        }
        more
    }
    pub fn report(&self) -> i32 {
        let bad: Vec<&str> = self.lines.iter().filter(|l| !l.0).map(|l| l.1.as_str()).collect();
        println!("{} checks, {} failed {bad:?}", self.lines.len(), bad.len());
        !(bad.is_empty() && self.lines.len() >= 14) as i32
    }
}

#[cfg(target_os = "macos")]
impl App {
    pub fn rehearse(&mut self, r: &mut Rehearsal) {
        let now = clock();
        if r.last > 0.0 {
            r.longest = r.longest.max(now - r.last);
        }
        r.last = now;
        if now < r.at {
            return;
        }
        let save = |pm: &Option<Pixmap>, n: &str| {
            let some = pm.as_ref().map_or(0, |p| p.pixels().iter().filter(|c| c.alpha() > 0).count());
            if let Some(p) = pm {
                let _ = p.save_png(data_dir().join(format!("{n}.png")));
            }
            some
        };
        let panel = |p: &Option<Popup>| p.as_ref().is_some_and(|p| p.win.on_screen() && p.settled);
        let state = |p: &Option<Popup>| match p {
            Some(p) => format!("on screen {}, settled {}, closing {}, open for {:.1} s", p.win.on_screen(), p.settled, p.closing.is_some(), now - p.born),
            None => "closed by itself".into(),
        };
        let mut wait = 1.5;
        // A slow Mac may need longer than usual; a broken window never gets there.
        let ready = match r.step {
            3 | 4 => panel(&self.panel_win),
            6 => self.panel_win.is_none(),
            7 => panel(&self.quick_win),
            _ => true,
        };
        if r.wait(ready) {
            return;
        }
        match r.step {
            0 => {
                // Away from the edges, where it would call the bar.
                objc2_core_graphics::CGWarpMouseCursorPosition(objc2_core_foundation::CGPoint { x: 500.0, y: 400.0 });
                wait = 7.0;
            }
            1 => {
                r.check("displays", !self.mons.is_empty(), format!("{:?}", self.mons));
                let n = self.bars.iter().filter(|b| b.win.on_screen()).count();
                let px = self.bars.first().map_or(0, |b| save(&b.pm, "bar"));
                r.check("bar", n == self.bars.len() && n > 0 && px > 1000, format!("{n} shown, {px} pixels, {:?}", self.bars.first().map(|b| b.rect)));
                let n = self.widgets.iter().filter(|w| w.win.on_screen()).count();
                r.check("widgets", n > 0 && n == self.widgets.len(), format!("{n} of {}", self.widgets.len()));
                for (i, w) in self.widgets.iter().enumerate() {
                    save(&w.pm, &format!("widget-{i}-{}", w.cfg.skin));
                }
                let named = self.apps.values().filter(|a| !a.name.is_empty() && a.icon.is_some()).count();
                r.check("apps", !self.items.is_empty() && named > 0, format!("{} in the bar, {named} with name and icon, pins {:?}", self.items.len(), self.cfg.bar.pins));
                let (n, t) = wall::state();
                r.video = t;
                r.check("wallpaper", n == self.mons.len(), format!("{n} displays, video at {t:.2} s"));
                r.check("glass", self.glass.iter().all(|g| g.is_some()), String::new());
                let d = &self.data;
                r.check("memory", d.ram_total > 0.5 && d.ram > 0.0, format!("{:.1} GB", d.ram_total));
                r.hope("numbers", d.disk_free > 0.1 && d.uptime > 1.0 && d.cpu > 0.0, format!("cpu {:.2} ram {:.1}/{:.1} disk {:.2} free {:.0} battery {}", d.cpu, d.ram_used, d.ram_total, d.disk, d.disk_free, d.battery));
                wait = 2.0;
            }
            2 => {
                let t = wall::state().1;
                r.hope("video plays", t != r.video && t >= 0.0, format!("now at {t:.2} s"));
                self.toggle_panel(0, Anchor::Center);
            }
            3 => {
                let ok = panel(&self.panel_win);
                let px = self.panel_win.as_ref().map_or(0, |p| save(&p.pm, "panel"));
                r.check("settings", ok && px > 10_000, format!("{px} pixels, {}", state(&self.panel_win)));
                self.show_panel(Page::Taskbar, None);
            }
            4 => {
                self.panel_win.as_ref().map(|p| save(&p.pm, "panel-bar"));
                r.check("settings, bar", panel(&self.panel_win), state(&self.panel_win));
                self.show_panel(Page::Widgets, None);
            }
            5 => {
                self.panel_win.as_ref().map(|p| save(&p.pm, "panel-widgets"));
                self.toggle_panel(0, Anchor::Center);
            }
            6 => {
                r.check("settings close", self.panel_win.is_none(), state(&self.panel_win));
                self.toggle_quick(0, 400.0);
                wait = 4.0;
            }
            7 => {
                let px = self.quick_win.as_ref().map_or(0, |p| save(&p.pm, "quick"));
                r.check("quick panel", panel(&self.quick_win) && px > 10_000, format!("{px} pixels, speaker {:?}, online {}, brightness {:?}, {} programs", self.quick.speaker, self.status.online, self.quick.brightness, self.quick.procs.len()));
                self.toggle_quick(0, 400.0);
                self.bar_event(Event::BarMenu(100.0), 0, 0.0);
            }
            8 => {
                let ok = self.menu_win.as_ref().is_some_and(|m| m.0.win.on_screen());
                self.menu_win.as_ref().map(|m| save(&m.0.pm, "menu"));
                r.check("menu", ok, String::new());
                self.menu_win = None;
                self.cfg.wallpaper.current = "Dune.jpg".into();
                self.cfg.wallpaper.dim = 0.2;
            }
            9 => {
                let (n, t) = wall::state();
                r.check("picture", n == self.mons.len() && t < 0.0, format!("{n} displays"));
                self.cfg.wallpaper.current = DEFAULT_WALLPAPER.into();
                self.cfg.bar.edge = Edge::Left;
                self.cfg.bar.autohide = true;
                self.cfg.bar.reveal = Reveal::Slide;
            }
            10 => wait = 2.0,
            11 => {
                r.check("bar hides", self.bars.iter().all(|b| b.pop.phase <= 0.0), format!("{:?}", self.bars.first().map(|b| b.pop.phase)));
                self.cfg.bar.autohide = false;
                self.cfg.bar.edge = Edge::Bottom;
                self.cfg.bar.shape = Shape::ALL[0];
            }
            12 => {
                r.check("bar comes back", self.bars.iter().all(|b| b.pop.phase >= 1.0 && b.win.on_screen()), String::new());
                set_clipboard("Seny জ");
                r.check("clipboard", clipboard_text().as_deref() == Some("Seny জ"), String::new());
                self.cfg.bar.mode = BarMode::Windows;
            }
            13 => {
                r.check("bar off", self.bars.is_empty(), String::new());
                self.cfg.bar.mode = BarMode::Seny;
            }
            _ => {
                r.check("bar on again", self.bars.iter().all(|b| b.win.on_screen()), String::new());
                let t = std::fs::read_to_string(data_dir().join("log.txt")).unwrap_or_default();
                r.check("no crash", !t.contains("crash"), String::new());
                r.hope("quick", r.longest < 1.0, format!("the longest turn took {:.0} ms", r.longest * 1000.0));
                r.hope("clean log", t.is_empty(), t);
                self.quitting = true;
                wait = 999.0;
            }
        }
        r.step += 1;
        r.at = clock() + wait;
    }
}
