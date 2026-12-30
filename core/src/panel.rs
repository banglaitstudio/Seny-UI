//! The settings panel that opens from the star on the taskbar.

use crate::bar::volume_icon;
use crate::config::*;
use crate::data::{mmss, Data};
use crate::gfx::{Col, Gfx, Painter, Ts};
use crate::skin::{OptDef, OptKind, OptVal, Skin};
use crate::theme::{self as th, t};
use crate::ui::{id, sub, Rect, Ui};
use std::collections::HashMap;
use std::sync::Arc;
use tiny_skia::Pixmap;

pub const W: f32 = 880.0;
pub const H: f32 = 624.0;
const SIDE: f32 = 196.0;
const STRIP: f32 = 72.0;
const X: f32 = SIDE + 28.0;
const CW: f32 = W - X - 28.0;
const TOP: f32 = 76.0;
const ROW: f32 = 48.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Page {
    #[default]
    Wallpaper,
    Widgets,
    Taskbar,
    Music,
    General,
    About,
}

const PAGES: [(Page, &str, &str); 6] = [
    (Page::Wallpaper, "Wallpaper", "image"),
    (Page::Widgets, "Widgets", "layout-grid"),
    (Page::Taskbar, if crate::MAC { "Bar" } else { "Taskbar" }, "panel-bottom"),
    (Page::Music, "Music", "music-2"),
    (Page::General, "General", "settings-2"),
    (Page::About, "About", "info"),
];

#[derive(Clone)]
pub struct WallItem {
    pub key: String,
    pub name: String,
    pub video: bool,
    pub thumb: Option<Arc<Pixmap>>,
    /// Added by the person, so it can be removed again.
    pub own: bool,
}

pub struct Model<'a> {
    pub cfg: &'a mut Config,
    pub data: &'a Data,
    pub demo: &'a Data,
    pub skins: &'a [Skin],
    pub walls: &'a [WallItem],
    pub displays: &'a [String],
    pub city_note: &'a str,
    pub wall_note: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Close,
    AddWalls,
    OpenWalls,
    RemoveWall(String),
    AddSkin,
    OpenSkins,
    CopySkin(String),
    AddFont,
    FindCity(String),
    PlayPause,
    Next,
    Prev,
    Seek(f64),
    Volume(f32),
    Mute,
    OpenPlayer,
    Quit,
    ResetAll,
    OpenData,
    OpenLicenses,
}

#[derive(Default)]
pub struct Panel {
    pub page: Page,
    pub editing: Option<u32>,
    pub pinned: bool,
    pub display: usize,
    confirm: Option<(u64, f64)>,
    thumbs: HashMap<String, Arc<Pixmap>>,
    thumb_scale: u32,
}

impl Panel {
    /// Forget rendered previews, for example after fonts, skins or the wallpaper changed.
    pub fn refresh(&mut self) {
        self.thumbs.clear();
    }

    pub fn show(&mut self, page: Page, editing: Option<u32>, ui: &mut Ui) {
        self.page = page;
        self.editing = editing;
        ui.reset_scroll(id("page"));
        ui.unfocus();
        ui.close_overlay();
    }

    /// Static background: glass, sidebar and strip. Drawn once and reused.
    pub fn back(p: &mut Painter, tint: Col) {
        p.glass_logo(0.0, 0.0, W, H, 22.0, tint, Col::NONE);
        p.layer((0.0, 0.0, SIDE, H - STRIP), 1.0, |p| p.rect(0.0, 0.0, W, H, 22.0, Col::rgba(0x000000, 0.18)));
        p.layer((0.0, H - STRIP, W, STRIP), 1.0, |p| p.rect(0.0, 0.0, W, H, 22.0, Col::rgba(0x000000, 0.26)));
        p.rect(SIDE, 0.0, 1.0, H - STRIP, 0.0, th::HAIR);
        p.rect(0.0, H - STRIP, W, 1.0, 0.0, th::HAIR);
        p.edge(0.0, 0.0, W, H, 22.0, th::EDGE);
        p.icon("star", 22.0, 24.0, 24.0, th::ICE);
        p.text("Seny UI", 54.0, 36.0, &t(16.5).w(500).mid(), th::TEXT);
    }

    pub fn draw(&mut self, p: &mut Painter, ui: &mut Ui, m: &mut Model) -> Vec<Act> {
        let mut out = vec![];
        let k = (p.s * 100.0) as u32;
        if k != self.thumb_scale {
            self.thumb_scale = k;
            self.thumbs.clear();
        }
        let sel = PAGES.iter().position(|x| x.0 == self.page).unwrap_or(0);
        let sy = ui.anim(id("nav"), sel as f32, 200.0);
        p.rect(12.0, 72.0 + sy * 38.0, SIDE - 24.0, 36.0, 9.0, th::RAISED);
        for (i, (pg, label, icon)) in PAGES.iter().enumerate() {
            let y = 72.0 + i as f32 * 38.0;
            let a = ui.area(sub(id("nav"), i), (12.0, y, SIDE - 24.0, 36.0));
            let c = if i == sel { th::TEXT } else { th::TEXT2.mix(th::TEXT, a.glow) };
            p.rect(12.0, y, SIDE - 24.0, 36.0, 9.0, th::ICE.fade(if i == sel { 0.0 } else { 0.05 * a.glow }));
            p.icon(icon, 24.0, y + 10.0, 16.0, if i == sel { th::TEXT } else { th::MUTED });
            p.text(label, 52.0, y + 18.0, &t(14.0).w(if i == sel { 500 } else { 400 }).mid(), c);
            if a.clicked {
                self.show(*pg, None, ui);
            }
        }

        let edit = self.editing.and_then(|e| m.cfg.widgets.iter().position(|w| w.id == e));
        if self.page != Page::Widgets || edit.is_none() {
            self.editing = None;
        }
        let title = match edit {
            Some(i) if self.editing.is_some() => skin_name(m.skins, &m.cfg.widgets[i].skin),
            _ => PAGES[sel].1.to_string(),
        };
        let mut tx = X;
        if self.editing.is_some() {
            if ui.icon_button(p, id("back"), X - 6.0, 20.0, 32.0, "chevron-left", false) {
                self.show(Page::Widgets, None, ui);
            }
            tx += 34.0;
        }
        p.text(&title, tx, 37.0, &t(22.0).w(500).mid(), th::TEXT);
        if ui.icon_button(p, id("close"), W - 48.0, 20.0, 32.0, "x", false) {
            out.push(Act::Close);
        }
        if ui.icon_button(p, id("pin"), W - 84.0, 20.0, 32.0, if self.pinned { "pin" } else { "pin-off" }, self.pinned) {
            self.pinned = !self.pinned;
        }
        match self.page {
            Page::Wallpaper => {
                if ui.button(p, id("walls-dir"), (W - 84.0 - 126.0, 20.0, 114.0, 32.0), "Open folder", "", false) {
                    out.push(Act::OpenWalls);
                }
            }
            Page::Widgets if self.editing.is_none() => {
                if ui.button(p, id("skin-add"), (W - 84.0 - 116.0, 20.0, 104.0, 32.0), "Add skin", "plus", false) {
                    out.push(Act::AddSkin);
                }
                if ui.button(p, id("skin-dir"), (W - 84.0 - 238.0, 20.0, 114.0, 32.0), "Open folder", "", false) {
                    out.push(Act::OpenSkins);
                }
            }
            _ => {}
        }

        let r: Rect = (SIDE + 1.0, TOP - 8.0, W - SIDE - 2.0, H - STRIP - TOP + 8.0);
        let key = id("page");
        let off = ui.scroll(key, r);
        let y0 = TOP - off;
        let mut end = y0;
        p.layer(r, 1.0, |p| {
            end = match self.page {
                Page::Wallpaper => self.wallpaper(p, ui, m, y0, &mut out),
                Page::Widgets => match self.editing {
                    Some(e) => self.edit(p, ui, m, y0, e, &mut out),
                    None => self.widgets(p, ui, m, y0),
                },
                Page::Taskbar => taskbar(p, ui, m, y0),
                Page::Music => music(p, ui, m, y0),
                Page::General => self.general(p, ui, m, y0, &mut out),
                Page::About => about(p, ui, y0, &mut out),
            };
        });
        ui.end_scroll(p, key, r, end - y0 + 32.0);
        strip(p, ui, m, &mut out);
        ui.end(p, W, H);
        out
    }

    fn wallpaper(&mut self, p: &mut Painter, ui: &mut Ui, m: &mut Model, y0: f32, out: &mut Vec<Act>) -> f32 {
        let mut y = y0;
        if !m.wall_note.is_empty() {
            p.icon("circle-alert", X, y + 2.0, 16.0, th::BAD);
            p.text(m.wall_note, X + 26.0, y + 10.0, &t(13.0).mid().max(CW - 26.0), th::TEXT2);
            y += 34.0;
        }
        if m.displays.len() > 1 {
            let mut names = vec!["Every display"];
            names.extend(m.displays.iter().map(|s| s.as_str()));
            let w = (names.len() as f32 * 118.0).min(CW);
            if let Some(i) = ui.segments(p, id("wall-disp"), (X, y, w, 34.0), &names, self.display.min(names.len() - 1)) {
                self.display = i;
            }
            y += 50.0;
        }
        let disp = (self.display > 0).then(|| m.displays.get(self.display - 1).cloned()).flatten();
        let cur = disp.as_ref().and_then(|d| m.cfg.wallpaper.per_display.get(d)).unwrap_or(&m.cfg.wallpaper.current).clone();
        let (cw, ch) = ((CW - 24.0) / 3.0, 114.0);
        for i in 0..=m.walls.len() {
            let (cx, cy) = (X + (i % 3) as f32 * (cw + 12.0), y + (i / 3) as f32 * (ch + 40.0));
            if cy > H || cy + ch + 40.0 < 0.0 {
                continue;
            }
            if i == 0 {
                let a = ui.area(id("wall-add"), (cx, cy, cw, ch));
                p.rect(cx, cy, cw, ch, 12.0, th::ICE.fade(0.05 + 0.05 * a.glow));
                p.icon("plus", cx + cw / 2.0 - 10.0, cy + ch / 2.0 - 10.0, 20.0, th::TEXT2.mix(th::TEXT, a.glow));
                p.text("Add picture or video", cx + 2.0, cy + ch + 16.0, &t(13.0).mid(), th::TEXT);
                if a.clicked {
                    out.push(Act::AddWalls);
                }
                continue;
            }
            let it = &m.walls[i - 1];
            let on = it.key == cur;
            let k = sub(id("wall"), id(&it.key) as usize);
            let bin = (cx + cw - 34.0, cy + 6.0);
            let over_bin = it.own && ui.inp.x >= bin.0 && ui.inp.y < bin.1 + 28.0;
            let a = ui.area(k, (cx, cy, cw, ch + 30.0));
            match &it.thumb {
                Some(pm) => p.image((**pm).as_ref(), cx, cy, cw, ch, 12.0, 1.0),
                None => {
                    p.rect(cx, cy, cw, ch, 12.0, th::CARD);
                    p.icon(if it.video { "film" } else { "image" }, cx + cw / 2.0 - 10.0, cy + ch / 2.0 - 10.0, 20.0, th::MUTED);
                }
            }
            if on {
                p.border(cx - 3.0, cy - 3.0, cw + 6.0, ch + 6.0, 15.0, 2.0, th::ICE);
            } else {
                p.border(cx, cy, cw, ch, 12.0, 1.0, th::ICE.fade(0.1 + 0.4 * a.glow));
            }
            p.text(&it.name, cx + 2.0, cy + ch + 16.0, &t(13.0).mid().max(cw - 52.0), if on { th::TEXT } else { th::TEXT2 });
            p.text(if it.video { "Video" } else { "Picture" }, cx + cw - 2.0, cy + ch + 16.0, &t(12.0).mid().right(), th::MUTED);
            if it.own && a.glow > 0.05 {
                p.rect(bin.0, bin.1, 28.0, 28.0, 8.0, Col::rgba(0x0B121A, 0.75 * a.glow));
                p.icon("trash-2", bin.0 + 6.0, bin.1 + 6.0, 16.0, if over_bin { th::BAD } else { th::TEXT }.fade(a.glow));
            }
            if a.clicked {
                if over_bin {
                    out.push(Act::RemoveWall(it.key.clone()));
                } else {
                    match &disp {
                        Some(d) => {
                            m.cfg.wallpaper.per_display.insert(d.clone(), it.key.clone());
                        }
                        None => {
                            m.cfg.wallpaper.current = it.key.clone();
                            m.cfg.wallpaper.per_display.clear();
                        }
                    }
                    m.cfg.wallpaper.enabled = true;
                }
            }
        }
        y += ((m.walls.len() + 1).div_ceil(3)) as f32 * (ch + 40.0) - 12.0;
        let w = &mut m.cfg.wallpaper;
        let mut f = Form { p, ui, y };
        f.group("Picture", if crate::MAC { 3 } else { 4 });
        f.toggle("Use Seny wallpaper", if crate::MAC { "Off shows your Mac wallpaper" } else { "Off shows your Windows wallpaper" }, &mut w.enabled);
        f.choice("Fit", Fit::LABELS, w.fit.index(), 300.0, |i| w.fit = Fit::ALL[i]);
        f.slide("Darken", &mut w.dim, 0.0, 0.9, 0.01, pct);
        if !crate::MAC {
            f.choice("Method, if it stays hidden", &["Auto", "1", "2", "3"], w.layer.min(3) as usize, 220.0, |i| w.layer = i as u8);
        }
        f.group("Video", 5);
        f.slide("Sound", &mut w.volume, 0.0, 1.0, 0.01, |v| if v <= 0.0 { "Muted".into() } else { pct(v) });
        f.slide("Speed", &mut w.speed, 0.25, 2.0, 0.05, |v| format!("{v:.2}x"));
        f.toggle("Pause behind full-size windows", "Saves power while you work or play", &mut w.pause_covered);
        f.toggle("Pause on battery", "", &mut w.pause_battery);
        let mut mins = w.shuffle_minutes as f32;
        if f.slide("Change wallpaper every", &mut mins, 0.0, 120.0, 5.0, |v| if v < 1.0 { "Never".into() } else { format!("{v:.0} min") }) {
            w.shuffle_minutes = mins as u32;
        }
        f.y
    }

    fn preview(&mut self, g: &mut Gfx, s: f32, m: &Model, sk: &Skin, w: f32, h: f32) -> Arc<Pixmap> {
        if let Some(p) = self.thumbs.get(&sk.id) {
            return p.clone();
        }
        let pm = Arc::new(skin_scene(g, s, m, sk, &sk.defaults(), m.demo, w, h, 1.0));
        self.thumbs.insert(sk.id.clone(), pm.clone());
        pm
    }

    fn widgets(&mut self, p: &mut Painter, ui: &mut Ui, m: &mut Model, y0: f32) -> f32 {
        let mut y = y0;
        let mut remove = None;
        let mut open = None;
        let n = m.cfg.widgets.len();
        p.text("On your desktop", X, y + 10.0, &t(13.0).w(500).mid(), th::TEXT2);
        y += 28.0;
        let rows = n.max(1);
        p.rect(X, y, CW, rows as f32 * ROW, 14.0, th::CARD);
        for (i, w) in m.cfg.widgets.iter_mut().enumerate() {
            let yy = y + i as f32 * ROW;
            let k = sub(id("wrow"), w.id as usize);
            let a = ui.area(k, (X, yy, CW - 112.0, ROW));
            if i > 0 {
                p.rect(X + 16.0, yy, CW - 32.0, 1.0, 0.0, th::HAIR);
            }
            let sk = m.skins.iter().find(|s| s.id == w.skin);
            let name = sk.map_or_else(|| format!("{} (missing)", w.skin), |s| s.name.clone());
            let nw = p.text(&name, X + 16.0, yy + 24.0, &t(14.0).w(500).mid(), th::TEXT.fade(if w.hidden { 0.5 } else { 1.0 })).0;
            let d = sk.map_or("", |s| s.about.as_str());
            p.text(d, X + 28.0 + nw, yy + 24.0, &t(13.0).mid().max(CW - 172.0 - nw), th::MUTED.mix(th::TEXT2, a.glow));
            if a.clicked {
                open = Some(w.id);
            }
            if ui.icon_button(p, sub(k, 1), X + CW - 108.0, yy + 8.0, 32.0, if w.hidden { "eye-off" } else { "eye" }, false) {
                w.hidden = !w.hidden;
            }
            if ui.icon_button(p, sub(k, 2), X + CW - 74.0, yy + 8.0, 32.0, "sliders-horizontal", false) {
                open = Some(w.id);
            }
            if ui.icon_button(p, sub(k, 3), X + CW - 40.0, yy + 8.0, 32.0, "trash-2", false) {
                remove = Some(w.id);
            }
        }
        if n == 0 {
            p.text("Nothing yet. Pick one below", X + 16.0, y + 24.0, &t(14.0).mid(), th::MUTED);
        }
        y += rows as f32 * ROW + 32.0;
        p.text("Add a widget", X, y + 2.0, &t(13.0).w(500).mid(), th::TEXT2);
        y += 20.0;
        let (cw, ch) = ((CW - 24.0) / 3.0, 124.0);
        for (i, sk) in m.skins.iter().enumerate() {
            let (cx, cy) = (X + (i % 3) as f32 * (cw + 12.0), y + (i / 3) as f32 * (ch + 40.0));
            if cy > H || cy + ch + 40.0 < 0.0 {
                continue;
            }
            let a = ui.area(sub(id("gal"), i), (cx, cy, cw, ch + 30.0));
            let (g, s) = (&mut *p.g, p.s);
            let pm = self.preview(g, s, m, sk, cw, ch);
            p.image((*pm).as_ref(), cx, cy, cw, ch, 12.0, 1.0);
            p.border(cx, cy, cw, ch, 12.0, 1.0, th::ICE.fade(0.1 + 0.4 * a.glow));
            if a.glow > 0.05 {
                p.rect(cx + cw - 36.0, cy + 8.0, 28.0, 28.0, 8.0, th::ICE.fade(a.glow));
                p.icon("plus", cx + cw - 30.0, cy + 14.0, 16.0, th::NIGHT.fade(a.glow));
            }
            p.text(&sk.name, cx + 2.0, cy + ch + 16.0, &t(13.0).w(500).mid().max(cw - 66.0), if sk.errors.is_empty() { th::TEXT } else { th::BAD });
            p.text(&sk.group, cx + cw - 2.0, cy + ch + 16.0, &t(12.0).mid().right(), th::MUTED);
            if a.clicked {
                let nid = m.cfg.next_id();
                // The first free spot around the screen's edge, clear of this panel.
                const SPOTS: [(f32, f32); 7] = [(0.975, 0.5), (0.025, 0.05), (0.975, 0.93), (0.025, 0.5), (0.975, 0.05), (0.025, 0.93), (0.5, 0.05)];
                let free = |s: &&(f32, f32)| m.cfg.widgets.iter().all(|w| w.hidden || (w.x - s.0).abs() > 0.2 || (w.y - s.1).abs() > 0.2);
                let (x, y) = SPOTS.iter().find(free).copied().unwrap_or((0.5, 0.4 + (nid % 5) as f32 * 0.06));
                m.cfg.widgets.push(Widget { id: nid, skin: sk.id.clone(), x, y, ..Default::default() });
                m.cfg.general.widgets = true;
                open = Some(nid);
            }
        }
        if let Some(r) = remove {
            m.cfg.widgets.retain(|w| w.id != r);
        }
        if let Some(o) = open {
            self.show(Page::Widgets, Some(o), ui);
        }
        y + m.skins.len().div_ceil(3) as f32 * (ch + 40.0)
    }

    fn edit(&mut self, p: &mut Painter, ui: &mut Ui, m: &mut Model, y0: f32, wid: u32, out: &mut Vec<Act>) -> f32 {
        let Some(i) = m.cfg.widgets.iter().position(|w| w.id == wid) else { return y0 };
        let mut w = m.cfg.widgets[i].clone();
        let Some(sk) = m.skins.iter().find(|s| s.id == w.skin) else {
            p.text("The folder for this skin is missing", X, y0 + 20.0, &t(14.0), th::TEXT2);
            return y0 + 60.0;
        };
        let mut y = y0;
        let ph = 196.0;
        // Music widgets are easier to judge with a song in them.
        let mut d = if m.data.media.present { m.data.clone() } else { m.demo.clone() };
        d.now = m.data.now;
        d.h24 = m.data.h24;
        d.clock = m.data.clock;
        if !m.data.media.present {
            d.media.position = 14.0 + m.data.clock % 24.0;
            d.media.stamp = d.clock;
        }
        let pm = skin_scene(p.g, p.s, m, sk, &w.options, &d, CW, ph, w.opacity);
        p.image(pm.as_ref(), X, y, CW, ph, 14.0, 1.0);
        p.border(X, y, CW, ph, 14.0, 1.0, th::ICE.fade(0.12));
        ui.busy |= sk.fps(&d, &w.options) > 10.0;
        y += ph;
        if !sk.errors.is_empty() {
            y += 16.0;
        }
        for e in &sk.errors {
            p.icon("circle-alert", X, y, 16.0, th::BAD);
            p.text(e, X + 24.0, y + 8.0, &t(13.0).mid().max(CW - 24.0), th::BAD);
            y += 24.0;
        }
        if !sk.errors.is_empty() {
            y += 8.0;
        }
        let mut del = false;
        let mut copy = false;
        {
            let mut f = Form { p, ui, y };
            if !sk.options.is_empty() {
                f.group("Look", sk.options.len());
                for o in &sk.options {
                    f.option(o, &mut w.options);
                }
            }
            f.group("Place", 7);
            f.slide("Scale", &mut w.scale, 0.3, 3.0, 0.05, |v| format!("{:.0}%", v * 100.0));
            f.slide("Opacity", &mut w.opacity, 0.05, 1.0, 0.01, pct);
            let cy = f.row("Position", "Or drag it on the desktop");
            for k in 0..9 {
                let (c, r) = ((k % 3) as f32, (k / 3) as f32);
                let (sx, sy) = (X + CW - 16.0 - 66.0 + c * 23.0, cy - 21.0 + r * 14.0);
                let a = f.ui.area(sub(id("pos"), k), (sx, sy, 22.0, 14.0));
                let (px, py) = ([0.025, 0.5, 0.975][k % 3], [0.05, 0.5, 0.93][k / 3]);
                let on = (w.x - px).abs() < 0.02 && (w.y - py).abs() < 0.02;
                f.p.rect(sx + 1.0, sy + 1.0, 20.0, 12.0, 3.0, th::ICE.fade(0.12 + 0.15 * a.glow).mix(th::ICE, on as u8 as f32));
                if a.clicked {
                    (w.x, w.y) = (px, py);
                }
            }
            if m.displays.len() > 1 {
                let names: Vec<&str> = m.displays.iter().map(|s| s.as_str()).collect();
                f.choice("Display", &names, w.display.min(names.len() - 1), 300.0, |i| w.display = i);
            } else {
                f.toggle("Show on the desktop", "", &mut Neg(&mut w.hidden));
            }
            f.toggle("Lock in place", "", &mut w.locked);
            f.toggle("Keep above windows", "", &mut w.on_top);
            f.toggle("Let clicks pass through", "", &mut w.click_through);
            let by = f.y + 24.0;
            let bw = (CW - 36.0) / 4.0;
            if f.ui.button(f.p, id("w-dup"), (X, by, bw, 36.0), "Duplicate", "copy", false) {
                copy = true;
            }
            if f.ui.button(f.p, id("w-def"), (X + (bw + 12.0), by, bw, 36.0), "Reset look", "rotate-ccw", false) {
                w.options.clear();
            }
            if f.ui.button(f.p, id("w-own"), (X + 2.0 * (bw + 12.0), by, bw, 36.0), "Copy skin", "pencil", false) {
                out.push(Act::CopySkin(sk.id.clone()));
            }
            if f.ui.button(f.p, id("w-del"), (X + 3.0 * (bw + 12.0), by, bw, 36.0), "Remove", "trash-2", false) {
                del = true;
            }
            y = by + 36.0;
        }
        m.cfg.widgets[i] = w.clone();
        if del {
            m.cfg.widgets.remove(i);
            self.show(Page::Widgets, None, ui);
        } else if copy {
            w.id = m.cfg.next_id();
            w.x = (w.x + 0.04).min(1.0);
            w.y = (w.y + 0.06).min(1.0);
            let nid = w.id;
            m.cfg.widgets.push(w);
            self.show(Page::Widgets, Some(nid), ui);
        }
        y
    }

    fn general(&mut self, p: &mut Painter, ui: &mut Ui, m: &mut Model, y0: f32, out: &mut Vec<Act>) -> f32 {
        let g = &mut m.cfg.general;
        let mut f = Form { p, ui, y: y0 - 24.0 };
        f.group("Basics", 4);
        f.toggle(if crate::MAC { "Start at login" } else { "Start with Windows" }, "", &mut g.startup);
        f.toggle("Show widgets", "", &mut g.widgets);
        f.toggle("24-hour clock", "", &mut g.h24);
        f.choice("Temperature", &["Celsius", "Fahrenheit"], g.fahrenheit as usize, 200.0, |i| g.fahrenheit = i == 1);
        f.group("Weather", 1);
        let note = if m.city_note.is_empty() { "Used by weather widgets. Forecast by Open-Meteo" } else { m.city_note };
        let cy = f.row("City", note);
        let mut city = g.city.clone();
        if f.ui.field(f.p, id("city"), (X + CW - 216.0, cy - 17.0, 200.0, 34.0), &mut city, "Dhaka") {
            out.push(Act::FindCity(city.trim().to_string()));
        }
        f.group("This panel", 2);
        f.color("Glass tint", &mut g.tint);
        f.slide("Glass opacity", &mut g.panel_opacity, 0.3, 1.0, 0.01, pct);
        f.group("Files", 2);
        if f.button_row("Fonts", "Add a TTF or OTF for widgets to use", "Add font") {
            out.push(Act::AddFont);
        }
        if f.button_row("Settings folder", "Skins, wallpapers, fonts and config.toml", "Open") {
            out.push(Act::OpenData);
        }
        f.group("Leave", 2);
        let now = m.data.clock;
        let armed = self.confirm.is_some_and(|c| c.0 == id("reset") && now - c.1 < 4.0);
        if f.button_row("Reset everything", "Back to the settings Seny UI came with", if armed { "Press again" } else { "Reset" }) {
            if armed {
                self.confirm = None;
                out.push(Act::ResetAll);
            } else {
                self.confirm = Some((id("reset"), now));
            }
        }
        if f.button_row("Quit Seny UI", if crate::MAC { "Brings the Dock and your wallpaper back" } else { "Brings the Windows taskbar and wallpaper back" }, "Quit") {
            out.push(Act::Quit);
        }
        f.y
    }
}

fn skin_name(s: &[Skin], i: &str) -> String {
    s.iter().find(|x| x.id == i).map_or_else(|| i.to_string(), |x| x.name.clone())
}

/// A skin fitted into a box, on top of the current wallpaper.
#[allow(clippy::too_many_arguments)]
fn skin_scene(g: &mut Gfx, s: f32, m: &Model, sk: &Skin, o: &crate::skin::Opts, d: &Data, w: f32, h: f32, opacity: f32) -> Pixmap {
    let (pw, ph) = ((w * s).round().max(1.0) as u32, (h * s).round().max(1.0) as u32);
    let mut pm = Pixmap::new(pw, ph).expect("size");
    let wall = m.walls.iter().find(|x| x.key == m.cfg.wallpaper.current).and_then(|x| x.thumb.clone());
    {
        let mut p = Painter::new(&mut pm, g, s);
        match &wall {
            Some(t) => p.image((**t).as_ref(), 0.0, 0.0, w, h, 0.0, 1.0),
            None => p.rect_grad(0.0, 0.0, w, h, 0.0, th::NIGHT, th::SLATE, 17.0),
        }
    }
    let bd = crate::gfx::Backdrop::new(pm.as_ref(), (0.0, 0.0), (pw as f32, ph as f32), 24.0 * s);
    if wall.is_some() {
        // Out of focus, so the widget is the thing you look at.
        let mut p = Painter::new(&mut pm, g, s).with_backdrop(bd.as_ref(), (0.0, 0.0));
        p.glass(0.0, 0.0, w, h, 0.0, Col::rgba(0x0B121A, 0.28), Col::NONE);
    }
    let (sw, sh) = sk.size(d, o);
    let pad = if h > 150.0 { 20.0 } else { 14.0 };
    let k = ((w - 2.0 * pad) / sw).min((h - 2.0 * pad) / sh).min(1.0);
    let mut p = Painter::new(&mut pm, g, s * k).with_backdrop(bd.as_ref(), (0.0, 0.0));
    p.tx = ((w - sw * k) / 2.0 * s).round();
    p.ty = ((h - sh * k) / 2.0 * s).round();
    p.alpha = opacity;
    sk.render(&mut p, d, o, 1.0);
    pm
}

fn pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

trait Flag {
    fn get(&self) -> bool;
    fn set(&mut self, v: bool);
}
impl Flag for bool {
    fn get(&self) -> bool {
        *self
    }
    fn set(&mut self, v: bool) {
        *self = v
    }
}
/// Shows a stored "hidden" as a "visible" switch.
struct Neg<'a>(&'a mut bool);
impl Flag for Neg<'_> {
    fn get(&self) -> bool {
        !*self.0
    }
    fn set(&mut self, v: bool) {
        *self.0 = !v
    }
}

struct Form<'a, 'b, 'c> {
    p: &'a mut Painter<'c>,
    ui: &'b mut Ui,
    y: f32,
}

impl Form<'_, '_, '_> {
    fn group(&mut self, title: &str, rows: usize) {
        self.y += 24.0;
        self.p.text(title, X, self.y + 10.0, &t(13.0).w(500).mid(), th::TEXT2);
        self.y += 28.0;
        self.p.rect(X, self.y, CW, rows as f32 * ROW, 14.0, th::CARD);
        for i in 1..rows {
            self.p.rect(X + 16.0, self.y + i as f32 * ROW, CW - 32.0, 1.0, 0.0, th::HAIR);
        }
    }

    /// Draws the label and returns the row's middle.
    fn row(&mut self, label: &str, hint: &str) -> f32 {
        let cy = self.y + ROW / 2.0;
        self.y += ROW;
        if hint.is_empty() {
            self.p.text(label, X + 16.0, cy, &t(14.0).mid(), th::TEXT);
        } else {
            self.p.text(label, X + 16.0, cy - 9.0, &t(14.0).mid(), th::TEXT);
            self.p.text(hint, X + 16.0, cy + 9.0, &t(12.0).mid().max(CW - 260.0), th::MUTED);
        }
        cy
    }

    fn toggle(&mut self, label: &str, hint: &str, v: &mut dyn Flag) {
        let cy = self.row(label, hint);
        let mut b = v.get();
        if self.ui.toggle(self.p, id(label), X + CW - 52.0, cy - 10.0, &mut b) {
            v.set(b);
        }
    }

    fn slide(&mut self, label: &str, v: &mut f32, lo: f32, hi: f32, step: f32, show: impl Fn(f32) -> String) -> bool {
        let cy = self.row(label, "");
        let c = self.ui.slider(self.p, id(label), X + CW - 312.0, cy, 200.0, v, lo, hi, step);
        self.p.text(&show(*v), X + CW - 16.0, cy, &t(13.0).mid().right(), th::TEXT2);
        c
    }

    fn choice(&mut self, label: &str, items: &[&str], cur: usize, w: f32, set: impl FnOnce(usize)) {
        let cy = self.row(label, "");
        if let Some(i) = self.ui.segments(self.p, id(label), (X + CW - 16.0 - w, cy - 16.0, w, 32.0), items, cur) {
            set(i);
        }
    }

    fn color(&mut self, label: &str, v: &mut String) {
        let cy = self.row(label, "");
        self.ui.color(self.p, id(label), (X + CW - 136.0, cy - 16.0, 120.0, 32.0), v);
    }

    fn button_row(&mut self, label: &str, hint: &str, b: &str) -> bool {
        let cy = self.row(label, hint);
        self.ui.button(self.p, id(label), (X + CW - 128.0, cy - 16.0, 112.0, 32.0), b, "", false)
    }

    fn option(&mut self, o: &OptDef, v: &mut crate::skin::Opts) {
        let cur = v.get(&o.id).unwrap_or(&o.default).clone();
        let text = match &cur {
            OptVal::S(s) => s.clone(),
            o => o.val().text(),
        };
        let k = id(&o.id);
        let right = X + CW - 16.0;
        match o.kind {
            OptKind::Toggle => {
                let mut b = cur.val().truthy();
                let cy = self.row(&o.label, "");
                if self.ui.toggle(self.p, k, right - 36.0, cy - 10.0, &mut b) {
                    v.insert(o.id.clone(), OptVal::B(b));
                }
            }
            OptKind::Number => {
                let mut n = cur.val().num() as f32;
                let cy = self.row(&o.label, "");
                if self.ui.slider(self.p, k, X + CW - 312.0, cy, 200.0, &mut n, o.min as f32, o.max as f32, o.step as f32) {
                    v.insert(o.id.clone(), OptVal::N((n as f64 * 1000.0).round() / 1000.0));
                }
                let s = if o.step > 0.0 && o.step < 1.0 { format!("{n:.2}") } else { format!("{n:.0}") };
                let sp = if o.unit.is_empty() || o.unit == "%" || o.unit == "°" || o.unit == "x" { "" } else { " " };
                self.p.text(&format!("{s}{sp}{}", o.unit), right, cy, &t(13.0).mid().right(), th::TEXT2);
            }
            OptKind::Color => {
                let mut s = text;
                let cy = self.row(&o.label, "");
                if self.ui.color(self.p, k, (right - 120.0, cy - 16.0, 120.0, 32.0), &mut s) {
                    v.insert(o.id.clone(), OptVal::S(s));
                }
            }
            OptKind::Font => {
                let cy = self.row(&o.label, "");
                let fam = self.p.g.families().to_vec();
                if let Some(i) = self.ui.select(self.p, k, (right - 220.0, cy - 16.0, 220.0, 32.0), &text, &|| fam.clone(), true) {
                    if let Some(f) = fam.get(i) {
                        v.insert(o.id.clone(), OptVal::S(f.clone()));
                    }
                }
            }
            OptKind::Choice => {
                let cy = self.row(&o.label, "");
                if let Some(i) = self.ui.select(self.p, k, (right - 180.0, cy - 16.0, 180.0, 32.0), &text, &|| o.choices.clone(), false) {
                    if let Some(c) = o.choices.get(i) {
                        v.insert(o.id.clone(), OptVal::S(c.clone()));
                    }
                }
            }
            OptKind::Text => {
                let mut s = text;
                let cy = self.row(&o.label, "");
                if self.ui.field(self.p, k, (right - 220.0, cy - 16.0, 220.0, 32.0), &mut s, "") {
                    v.insert(o.id.clone(), OptVal::S(s));
                }
            }
        }
    }
}

fn taskbar(p: &mut Painter, ui: &mut Ui, m: &mut Model, y0: f32) -> f32 {
    let b = &mut m.cfg.bar;
    let mut f = Form { p, ui, y: y0 - 24.0 };
    let seny = b.mode == BarMode::Seny;
    f.group("Place", if !seny { 1 } else if crate::MAC { 5 } else { 6 });
    let modes = if crate::MAC { &["Seny bar", "Mac Dock"] } else { BarMode::LABELS };
    f.choice(if crate::MAC { "Show" } else { "Taskbar" }, modes, b.mode.index(), 280.0, |i| b.mode = BarMode::ALL[i]);
    if !seny {
        let y = f.y + 24.0;
        f.p.text(if crate::MAC { "The Dock is showing. Open this panel from the star in the menu bar" } else { "The Windows taskbar is showing. Open this panel from the star in the notification area" }, X, y, &t(13.0).mid().max(CW), th::MUTED);
        return y + 20.0;
    }
    f.choice("Edge", Edge::LABELS, b.edge.index(), 300.0, |i| b.edge = Edge::ALL[i]);
    f.choice("Shape", Shape::LABELS, b.shape.index(), 372.0, |i| b.set_shape(Shape::ALL[i]));
    f.choice("Icons", if b.edge.vertical() { &["Top", "Centre", "Bottom"] } else { &["Left", "Centre", "Right"] }, b.align.index(), 240.0, |i| b.align = Align::ALL[i]);
    f.toggle("Show on every display", "", &mut b.every_display);
    if !crate::MAC {
        f.toggle("Keep maximised windows off it", "", &mut b.keep_clear);
    }
    f.group("Hover", if b.autohide { 5 } else { 2 });
    f.choice("Visible", &["Always", "On hover"], b.autohide as usize, 220.0, |i| b.autohide = i == 1);
    if b.autohide {
        f.choice("Appears as", Reveal::LABELS, b.reveal.index(), 240.0, |i| b.reveal = Reveal::ALL[i]);
        f.slide("Hover area at the edge", &mut b.zone, 1.0, 100.0, 1.0, px);
        f.slide("Goes away after", &mut b.linger, 0.1, 5.0, 0.1, |v| format!("{v:.1} s"));
    }
    f.toggle("Icons grow under the pointer", "", &mut b.swell);
    f.group("Look", 14);
    f.choice("Theme", &["Dark", "Light"], b.is_light() as usize, 180.0, |i| b.set_light(i == 1));
    let (old, was) = (b.back, b.radius);
    f.choice("Background", Backing::LABELS, b.back.index(), 260.0, |i| b.back = Backing::ALL[i]);
    if b.back != old && b.back == Backing::Bubbles && was < 24.0 {
        // Bubbles are round. The slider below still squares them off.
        b.radius = 28.0;
    }
    f.color("Colour", &mut b.tint);
    f.slide("Brightness", &mut b.bright, -1.0, 1.0, 0.02, |v| match (v * 100.0).round() as i32 {
        0 => "Normal".into(),
        n if n < 0 => format!("{}% darker", -n),
        n => format!("{n}% brighter"),
    });
    f.slide("Opacity", &mut b.opacity, 0.0, 1.0, 0.01, pct);
    let mut blur = if b.blur { b.blur_amount } else { 0.0 };
    if f.slide("Blur", &mut blur, 0.0, 1.0, 0.01, |v| if v <= 0.0 { "Off".into() } else { pct(v) }) {
        (b.blur, b.blur_amount) = (blur > 0.0, blur);
    }
    f.slide("Corner radius", &mut b.radius, 0.0, 40.0, 1.0, px);
    f.slide("Thickness", &mut b.size, 36.0, 80.0, 1.0, px);
    f.slide("Distance from edge", &mut b.margin, 0.0, 32.0, 1.0, px);
    f.slide("Outline", &mut b.border, 0.0, 1.0, 0.01, pct);
    let top = b.size - 8.0;
    f.slide("Icon size", &mut b.icon, 16.0, 48f32.min(top), 1.0, px);
    f.slide("Icon spacing", &mut b.gap, 0.0, 20.0, 1.0, px);
    f.choice("Open app marker", Indicator::LABELS, b.indicator.index(), 220.0, |i| b.indicator = Indicator::ALL[i]);
    f.color("Marker colour", &mut b.accent);
    let mini = b.shape == Shape::Mini;
    let tail = b.has_tail();
    f.group("Show", if tail { 9 } else { 4 } + mini as usize);
    f.toggle(if crate::MAC { "All apps button" } else { "Start" }, "", &mut b.start);
    let s = if !b.search { 0 } else { 1 + b.search_wide as usize };
    f.choice("Search", &["Off", "Icon", "Box"], s, 220.0, |i| (b.search, b.search_wide) = (i > 0, i == 2));
    f.toggle("Task view", "", &mut b.tasks);
    f.toggle("Apps", "", &mut b.apps);
    if mini {
        f.toggle("Clock and buttons on the mini bar", "", &mut b.mini_tail);
    }
    // Compared again, because the switch above may just have changed it.
    if tail && b.has_tail() {
        f.toggle("Now playing", "", &mut b.media);
        f.toggle("Wi-Fi, sound and battery", "", &mut b.quick);
        f.toggle("Clock", "", &mut b.clock);
        f.toggle("Date", "", &mut b.date);
        f.toggle("Seconds", "", &mut b.seconds);
    }
    f.p.text("Right-click an app on the bar to pin or unpin it", X, f.y + 22.0, &t(13.0).mid(), th::MUTED);
    f.y + 32.0
}

fn px(v: f32) -> String {
    format!("{v:.0} px")
}

fn music(p: &mut Painter, ui: &mut Ui, m: &mut Model, y0: f32) -> f32 {
    let d = m.data;
    let h = 196.0;
    p.rect_grad(X, y0, CW, h, 14.0, Col::rgb(0x05090E), th::NAVY, 17.0);
    p.border(X, y0, CW, h, 14.0, 1.0, th::HAIR);
    let md = &d.media;
    let big = Ts::new("Instrument Serif", 32.0).mid().center();
    let mid = X + CW / 2.0;
    let say = |p: &mut Painter, a: &str, b: &str| {
        p.text(a, mid, y0 + h / 2.0 - 12.0, &big, th::TEXT);
        p.text(b, mid, y0 + h / 2.0 + 24.0, &t(13.0).mid().center().max(CW - 60.0), th::MUTED);
    };
    if !md.present {
        say(p, "Press play in Spotify", "Song, cover art and lyrics show up here by themselves");
    } else if !m.cfg.music.lyrics {
        say(p, &md.title, "Lyrics are off");
    } else if md.lyrics.is_empty() {
        say(p, &md.title, if md.lyrics_state == "loading" { "Looking for lyrics" } else { "No timed lyrics for this one" });
    } else {
        let at = md.line(d.lyric_time());
        let get = |o: i64| at.map_or(-1, |i| i as i64) + o;
        let line = |i: i64| if i >= 0 { md.lyrics.get(i as usize).map(|l| if l.text.trim().is_empty() { "· · ·".to_string() } else { l.text.clone() }) } else { None };
        for (o, y, a, s) in [(-1i64, 42.0, 0.35, 22.0), (0, 96.0, 1.0, 32.0), (1, 150.0, 0.45, 22.0)] {
            if let Some(tx) = line(get(o)) {
                let mut ts = Ts::new("Instrument Serif", s).mid().center();
                let w = p.g.measure(&tx, &ts).0;
                if w > CW - 48.0 {
                    ts.size *= ((CW - 48.0) / w).max(0.6);
                    ts.max_w = Some(CW - 48.0);
                }
                if o == 0 {
                    p.glow(&tx, mid, y0 + y, &ts, Col::rgb(0x8CC4F2), 22.0, 0.9);
                }
                p.text(&tx, mid, y0 + y, &ts, th::ICE.fade(a));
            }
        }
        ui.busy |= md.playing;
    }
    let c = &mut m.cfg.music;
    let mut f = Form { p, ui, y: y0 + h };
    f.group("Player", 1);
    f.choice("Listen to", &["Any player", "Spotify only"], c.spotify_only as usize, 220.0, |i| c.spotify_only = i == 1);
    f.group("Lyrics", 2);
    f.toggle("Find lyrics", "Sends title, artist, album and length to lrclib.net", &mut c.lyrics);
    f.slide("Show lines earlier", &mut c.offset, -3.0, 3.0, 0.05, |v| format!("{v:.2} s"));
    f.y
}

fn about(p: &mut Painter, ui: &mut Ui, y0: f32, out: &mut Vec<Act>) -> f32 {
    let h = 232.0;
    p.rect_grad(X, y0, CW, h, 14.0, Col::rgb(0x010101), Col::rgb(0x435B75), 17.0);
    p.icon("star", X + 36.0, y0 + 44.0, 190.0, th::ICE);
    p.text("Seny UI", X + 268.0, y0 + 96.0, &t(34.0).w(500).mid(), th::TEXT);
    p.text(
        if crate::MAC { "Wallpaper, widgets and a bar for the Mac, drawn by one small Rust program" } else { "Wallpaper, widgets and a taskbar for Windows, drawn by one small Rust program" },
        X + 268.0, y0 + 126.0, &t(14.5).max(300.0).lines(3), th::TEXT2,
    );
    p.text(&format!("Version {}", env!("CARGO_PKG_VERSION")), X + 268.0, y0 + 184.0, &t(13.0).mid(), th::TEXT2);
    p.text("Made by BanglaIT Studio", X + 268.0, y0 + 204.0, &t(13.0).mid(), th::TEXT);
    let mut f = Form { p, ui, y: y0 + h };
    f.group("Make it yours", 2);
    if f.button_row("Write a skin", "A skin is one text file. The guide is in the skins folder", "Open skins") {
        out.push(Act::OpenSkins);
    }
    if f.button_row("Licences", "Fonts under the SIL Open Font License, icons by Lucide", "Read") {
        out.push(Act::OpenLicenses);
    }
    f.y
}

fn strip(p: &mut Painter, ui: &mut Ui, m: &mut Model, out: &mut Vec<Act>) {
    let d = m.data;
    let md = &d.media;
    let y = H - STRIP;
    let cy = y + STRIP / 2.0;
    let on = md.present;
    let dim = if on { 1.0 } else { 0.4 };
    let a = ui.area(id("st-open"), (16.0, y + 12.0, 250.0, 48.0));
    match &md.cover {
        Some(c) if on => p.image((**c).as_ref(), 16.0, y + 12.0, 48.0, 48.0, 8.0, 1.0),
        _ => {
            p.rect(16.0, y + 12.0, 48.0, 48.0, 8.0, th::ICE.fade(0.08));
            p.icon("music-2", 32.0, y + 28.0, 16.0, th::MUTED);
        }
    }
    p.text(if on { &md.title } else { "Nothing playing" }, 76.0, cy - 9.0, &t(14.0).w(500).mid().max(188.0), th::TEXT.fade(0.92 + 0.08 * a.glow));
    p.text(if on { &md.artist } else { "Open Spotify" }, 76.0, cy + 10.0, &t(12.5).mid().max(188.0), th::MUTED.mix(th::TEXT2, a.glow));
    if a.clicked {
        out.push(Act::OpenPlayer);
    }
    let mid = W / 2.0 + 14.0;
    for (i, (ic, act)) in [("skip-back", Act::Prev), ("skip-forward", Act::Next)].into_iter().enumerate() {
        let bx = mid - 52.0 + i as f32 * 76.0;
        let a = ui.area(sub(id("st"), i), (bx, y + 10.0, 28.0, 32.0));
        p.icon_solid(ic, bx + 6.0, y + 17.0, 16.0, th::TEXT2.mix(th::TEXT, a.glow).fade(dim));
        if a.clicked && on {
            out.push(act);
        }
    }
    let a = ui.area(id("st-play"), (mid - 16.0, y + 9.0, 32.0, 32.0));
    p.circle(mid, y + 25.0, 16.0, th::ICE.fade(dim * (0.92 + 0.08 * a.glow)));
    p.icon_solid(if md.playing && on { "pause" } else { "play" }, mid - 6.5 + if md.playing { 0.0 } else { 1.0 }, y + 18.5, 13.0, th::NIGHT);
    if a.clicked && on {
        out.push(Act::PlayPause);
    }
    let (bx, bw, by) = (mid - 160.0, 320.0, y + 55.0);
    let pos = md.pos(d.clock);
    let mono = |s: f32| Ts::new(th::MONO, s).mid();
    p.text(&if on { mmss(pos) } else { "0:00".into() }, bx - 10.0, by, &mono(11.5).right(), th::MUTED.fade(dim));
    p.text(&if on { mmss(md.duration) } else { "0:00".into() }, bx + bw + 10.0, by, &mono(11.5), th::MUTED.fade(dim));
    let a = ui.area(id("st-seek"), (bx, by - 9.0, bw, 18.0));
    let mut k = if md.duration > 0.0 && on { (pos / md.duration) as f32 } else { 0.0 };
    if a.held && on {
        k = ((ui.inp.x - bx) / bw).clamp(0.0, 1.0);
    }
    p.rect(bx, by - 2.0, bw, 4.0, 2.0, th::ICE.fade(0.16));
    if k > 0.0 {
        p.rect(bx, by - 2.0, (bw * k).max(4.0), 4.0, 2.0, th::ICE.fade(0.85 + 0.15 * a.glow));
        if a.glow > 0.02 {
            p.circle(bx + bw * k, by, 6.0 * a.glow, th::ICE);
        }
    }
    if a.clicked && on {
        out.push(Act::Seek(k as f64 * md.duration));
    }
    if ui.icon_button(p, id("st-mute"), W - 170.0, cy - 16.0, 32.0, volume_icon(d), false) {
        out.push(Act::Mute);
    }
    let mut v = d.volume as f32;
    if ui.slider(p, id("st-vol"), W - 130.0, cy, 102.0, &mut v, 0.0, 1.0, 0.01) {
        out.push(Act::Volume(v));
    }
}
