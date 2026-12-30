//! A small immediate mode toolkit: each control draws itself and reports what happened.

use crate::gfx::{Col, Painter};
use crate::theme::{self as th, t};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Back,
    Del,
    Left,
    Right,
    Home,
    End,
    Enter,
    Esc,
    All,
    Copy,
    Cut,
    Paste(String),
}

#[derive(Clone, Default)]
pub struct Input {
    pub x: f32,
    pub y: f32,
    /// Pointer is over this window.
    pub inside: bool,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub right: bool,
    pub middle: bool,
    pub wheel: f32,
    pub text: String,
    pub keys: Vec<Key>,
}

pub type Rect = (f32, f32, f32, f32);

fn has(r: Rect, x: f32, y: f32) -> bool {
    x >= r.0 && y >= r.1 && x < r.0 + r.2 && y < r.1 + r.3
}

pub fn id(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

pub fn sub(a: u64, i: usize) -> u64 {
    (a ^ (i as u64 + 1)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

#[derive(Clone, Copy, Default)]
pub struct Resp {
    pub hover: bool,
    pub held: bool,
    pub clicked: bool,
    /// 0 to 1, eased.
    pub glow: f32,
}

enum Overlay {
    List { id: u64, r: Rect, items: Vec<String>, sel: usize, fonts: bool, filter: String, scroll: f32 },
    Color { id: u64, r: Rect, h: f32, s: f32, v: f32, a: f32, drag: u8 },
}

#[derive(Default)]
pub struct Ui {
    /// The taskbar's picture of itself while it pops up.
    pub flat: Option<tiny_skia::Pixmap>,
    pub inp: Input,
    pub dt: f32,
    /// Something is still moving, so draw another frame.
    pub busy: bool,
    pub hand: bool,
    pub copied: Option<String>,
    active: u64,
    focus: u64,
    anims: HashMap<u64, f32>,
    scrolls: HashMap<u64, (f32, f32, f32)>,
    clip: Option<Rect>,
    overlay: Option<Overlay>,
    modal: bool,
    picked: Option<(u64, usize)>,
    colored: Option<(u64, Col)>,
    edit: String,
    caret: usize,
    all: bool,
    blink: f32,
}

impl Ui {
    pub fn begin(&mut self, dt: f32) {
        self.dt = dt.min(0.1);
        self.busy = false;
        self.hand = false;
        self.modal = self.overlay.is_some();
        self.clip = None;
        self.blink += dt;
    }

    /// Call after drawing. Draws open lists on top and forgets one-shot input.
    pub fn end(&mut self, p: &mut Painter, w: f32, h: f32) {
        self.draw_overlay(p, w, h);
        if self.inp.pressed && !self.modal && self.focus != 0 && self.active == 0 {
            self.focus = 0;
        }
        if self.inp.released {
            self.active = 0;
        }
        let i = &mut self.inp;
        i.pressed = false;
        i.released = false;
        i.right = false;
        i.middle = false;
        i.wheel = 0.0;
        i.text.clear();
        i.keys.clear();
    }

    pub fn typing(&self) -> bool {
        self.focus != 0
    }
    pub fn open(&self) -> bool {
        self.overlay.is_some()
    }
    pub fn close_overlay(&mut self) -> bool {
        self.overlay.take().is_some()
    }
    pub fn unfocus(&mut self) {
        self.focus = 0;
    }

    /// Eases towards `to`; quick at first, then settles.
    pub fn anim(&mut self, id: u64, to: f32, ms: f32) -> f32 {
        let v = self.anims.entry(id).or_insert(to);
        let k = 1.0 - (-self.dt * 1000.0 / ms * 4.0).exp();
        *v += (to - *v) * k;
        if (*v - to).abs() < 0.004 {
            *v = to;
        } else {
            self.busy = true;
        }
        *v
    }
    pub fn set_anim(&mut self, id: u64, v: f32) {
        self.anims.insert(id, v);
    }

    pub fn area(&mut self, id: u64, r: Rect) -> Resp {
        let (x, y) = (self.inp.x, self.inp.y);
        let over = self.inp.inside && !self.modal && has(r, x, y) && self.clip.is_none_or(|c| has(c, x, y));
        let hover = over && (self.active == 0 || self.active == id);
        if hover && self.inp.pressed {
            self.active = id;
        }
        let held = self.active == id;
        let clicked = held && over && self.inp.released;
        if hover {
            self.hand = true;
        }
        let glow = self.anim(id, if hover || held { 1.0 } else { 0.0 }, 140.0);
        Resp { hover, held, clicked, glow }
    }

    pub fn button(&mut self, p: &mut Painter, idn: u64, r: Rect, label: &str, icon: &str, primary: bool) -> bool {
        let a = self.area(idn, r);
        let k = self.anim(sub(idn, 1), if a.held && a.hover { 1.0 } else { 0.0 }, 120.0) * 0.015;
        let (x, y, w, h) = (r.0 + r.2 * k, r.1 + r.3 * k, r.2 * (1.0 - 2.0 * k), r.3 * (1.0 - 2.0 * k));
        let (bg, fg) = if primary { (th::ICE.fade(0.92 + 0.08 * a.glow), th::NIGHT) } else { (th::ICE.fade(0.08 + 0.06 * a.glow), th::TEXT) };
        p.rect(x, y, w, h, 9.0, bg);
        let ts = t(13.5).w(500).mid();
        let tw = p.g.measure(label, &ts).0;
        let iw = if icon.is_empty() { 0.0 } else { 16.0 + if label.is_empty() { 0.0 } else { 8.0 } };
        let sx = x + (w - tw - iw) / 2.0;
        if !icon.is_empty() {
            p.icon(icon, sx, y + h / 2.0 - 8.0, 16.0, fg);
        }
        p.text(label, sx + iw, y + h / 2.0, &ts, fg);
        a.clicked
    }

    pub fn icon_button(&mut self, p: &mut Painter, idn: u64, x: f32, y: f32, s: f32, icon: &str, on: bool) -> bool {
        let a = self.area(idn, (x, y, s, s));
        p.rect(x, y, s, s, 8.0, th::ICE.fade(if on { 0.14 } else { 0.0 } + 0.1 * a.glow));
        let c = if on { th::TEXT } else { th::MUTED.mix(th::TEXT, a.glow) };
        p.icon(icon, x + s / 2.0 - 8.0, y + s / 2.0 - 8.0, 16.0, c);
        a.clicked
    }

    pub fn toggle(&mut self, p: &mut Painter, idn: u64, x: f32, y: f32, v: &mut bool) -> bool {
        let a = self.area(idn, (x - 4.0, y - 6.0, 44.0, 32.0));
        if a.clicked {
            *v = !*v;
        }
        let k = self.anim(sub(idn, 2), *v as u8 as f32, 160.0);
        p.rect(x, y, 36.0, 20.0, 10.0, th::ICE.fade(0.16 + 0.05 * a.glow).mix(th::ICE, k));
        p.circle(x + 10.0 + 16.0 * k, y + 10.0, 7.0, th::ICE.fade(0.85).mix(th::NIGHT, k));
        a.clicked
    }

    pub fn slider(&mut self, p: &mut Painter, idn: u64, x: f32, y: f32, w: f32, v: &mut f32, lo: f32, hi: f32, step: f32) -> bool {
        let a = self.area(idn, (x - 8.0, y - 14.0, w + 16.0, 28.0));
        let old = *v;
        if a.held {
            let k = ((self.inp.x - x) / w).clamp(0.0, 1.0);
            *v = lo + (hi - lo) * k;
            if step > 0.0 {
                *v = ((*v / step).round() * step).clamp(lo, hi);
                // Keep saved values short.
                *v = (*v * 1000.0).round() / 1000.0;
            }
        }
        let k = ((*v - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0);
        p.rect(x, y - 2.0, w, 4.0, 2.0, th::ICE.fade(0.16));
        // Values that go both ways fill from zero.
        let z = if lo < 0.0 && hi > 0.0 { -lo / (hi - lo) } else { 0.0 };
        p.rect(x + w * z.min(k), y - 2.0, (w * (k - z).abs()).max(4.0), 4.0, 2.0, th::ICE);
        let r = 7.0 + a.glow;
        p.circle(x + w * k, y, r, th::ICE);
        *v != old
    }

    pub fn segments(&mut self, p: &mut Painter, idn: u64, r: Rect, items: &[&str], sel: usize) -> Option<usize> {
        let (x, y, w, h) = r;
        p.rect(x, y, w, h, 9.0, th::ICE.fade(0.06));
        let n = items.len().max(1) as f32;
        let sw = (w - 4.0) / n;
        let k = self.anim(idn, sel as f32, 180.0);
        p.rect(x + 2.0 + sw * k, y + 2.0, sw, h - 4.0, 7.0, th::ICE.fade(0.16));
        let mut out = None;
        for (i, s) in items.iter().enumerate() {
            let a = self.area(sub(idn, i + 10), (x + 2.0 + sw * i as f32, y, sw, h));
            let c = if i == sel { th::TEXT } else { th::MUTED.mix(th::TEXT, a.glow * 0.8) };
            p.text(s, x + 2.0 + sw * (i as f32 + 0.5), y + h / 2.0, &t(13.0).w(500).mid().center(), c);
            if a.clicked && i != sel {
                out = Some(i);
            }
        }
        out
    }

    /// Closed list box. Returns the picked index once.
    pub fn select(&mut self, p: &mut Painter, idn: u64, r: Rect, cur: &str, items: &dyn Fn() -> Vec<String>, fonts: bool) -> Option<usize> {
        let a = self.area(idn, r);
        let (x, y, w, h) = r;
        p.rect(x, y, w, h, 9.0, th::ICE.fade(0.08 + 0.05 * a.glow));
        let mut ts = t(13.5).mid().max(w - 44.0);
        if fonts {
            ts.family = cur.into();
        }
        p.text(cur, x + 12.0, y + h / 2.0, &ts, th::TEXT);
        p.icon("chevron-down", x + w - 28.0, y + h / 2.0 - 8.0, 16.0, th::MUTED);
        if a.clicked {
            let items = items();
            let sel = items.iter().position(|i| i == cur).unwrap_or(0);
            let lh = (items.len() as f32 * 32.0 + 8.0 + if fonts { 40.0 } else { 0.0 }).min(300.0);
            let view = lh - 8.0 - if fonts { 40.0 } else { 0.0 };
            let scroll = (sel as f32 * 32.0 - view / 2.0 + 16.0).clamp(0.0, (items.len() as f32 * 32.0 - view).max(0.0));
            let lw = w.max(if fonts { 260.0 } else { 0.0 });
            self.overlay = Some(Overlay::List { id: idn, r: (x + w - lw, y + h + 4.0, lw, lh), items, sel, fonts, filter: String::new(), scroll });
            self.busy = true;
        }
        match self.picked {
            Some((i, n)) if i == idn => {
                self.picked = None;
                Some(n)
            }
            _ => None,
        }
    }

    pub fn color(&mut self, p: &mut Painter, idn: u64, r: Rect, v: &mut String) -> bool {
        let a = self.area(idn, r);
        let (x, y, w, h) = r;
        let c = Col::parse(v).unwrap_or(th::ICE);
        p.rect(x, y, w, h, 9.0, th::ICE.fade(0.08 + 0.05 * a.glow));
        p.rect(x + 6.0, y + 6.0, h - 12.0, h - 12.0, 5.0, c);
        p.border(x + 6.0, y + 6.0, h - 12.0, h - 12.0, 5.0, 1.0, th::ICE.fade(0.25));
        p.text(&Col { a: 1.0, ..c }.hex(), x + h + 4.0, y + h / 2.0, &crate::gfx::Ts::new(th::MONO, 12.5).mid(), th::TEXT2);
        if a.clicked {
            let (hh, s, vv) = c.hsv();
            self.overlay = Some(Overlay::Color { id: idn, r: (x + w - 232.0, y + h + 4.0, 232.0, 236.0), h: hh, s, v: vv, a: c.a, drag: 0 });
            self.edit = Col { a: 1.0, ..c }.hex();
            self.busy = true;
        }
        match self.colored {
            Some((i, c)) if i == idn => {
                self.colored = None;
                *v = c.hex();
                true
            }
            _ => false,
        }
    }

    /// Single line text box. Returns true when Enter is pressed or focus leaves after a change.
    pub fn field(&mut self, p: &mut Painter, idn: u64, r: Rect, v: &mut String, hint: &str) -> bool {
        let a = self.area(idn, r);
        let (x, y, w, h) = r;
        let ts = t(13.5).mid();
        let mut done = false;
        if a.hover && self.inp.pressed && self.focus != idn {
            self.focus = idn;
            self.edit = v.clone();
            self.caret = self.edit.chars().count();
            self.all = !self.edit.is_empty();
            self.blink = 0.0;
        }
        let on = self.focus == idn;
        if on {
            if self.inp.pressed && !a.hover {
                self.focus = 0;
                done = *v != self.edit;
                *v = self.edit.clone();
            } else {
                let (text, keys) = (std::mem::take(&mut self.inp.text), std::mem::take(&mut self.inp.keys));
                for k in keys {
                    match k {
                        Key::Enter => {
                            done = true;
                            *v = self.edit.clone();
                            self.focus = 0;
                        }
                        Key::Esc => self.focus = 0,
                        k => self.key(k),
                    }
                }
                self.insert(&text);
            }
            self.busy = true;
        }
        p.rect(x, y, w, h, 9.0, th::ICE.fade(0.08 + 0.04 * a.glow));
        if on {
            p.border(x, y, w, h, 9.0, 1.5, th::ICE.fade(0.6));
        }
        let shown = if self.focus == idn { self.edit.clone() } else { v.clone() };
        if shown.is_empty() {
            p.text(hint, x + 12.0, y + h / 2.0, &ts.clone().max(w - 24.0), th::MUTED);
        }
        let tw = p.g.measure(&shown, &ts).0;
        if self.focus == idn {
            let pre: String = shown.chars().take(self.caret).collect();
            let cx = p.g.measure(&pre, &ts).0;
            let sh = (cx - (w - 28.0)).max(0.0);
            if self.all && tw > 0.0 {
                p.rect(x + 11.0, y + 7.0, tw.min(w - 22.0) + 2.0, h - 14.0, 3.0, th::STEEL.fade(0.8));
            }
            let sc = shown.clone();
            p.layer((x + 10.0, y, w - 20.0, h), 1.0, |p| {
                p.text(&sc, x + 12.0 - sh, y + h / 2.0, &ts, th::TEXT);
            });
            if !self.all && self.blink % 1.06 < 0.53 {
                p.rect(x + 12.5 - sh + cx, y + 8.0, 1.5, h - 16.0, 0.0, th::ICE);
            }
        } else {
            p.text(&shown, x + 12.0, y + h / 2.0, &ts.max(w - 24.0), th::TEXT);
        }
        done
    }

    fn insert(&mut self, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        if s.is_empty() {
            return;
        }
        if self.all {
            self.edit.clear();
            self.caret = 0;
            self.all = false;
        }
        if self.edit.chars().count() + s.chars().count() > 400 {
            return;
        }
        let at = self.edit.char_indices().nth(self.caret).map_or(self.edit.len(), |c| c.0);
        self.edit.insert_str(at, &s);
        self.caret += s.chars().count();
        self.blink = 0.0;
    }

    fn key(&mut self, k: Key) {
        let n = self.edit.chars().count();
        self.blink = 0.0;
        let cut = |s: &mut String, i: usize| {
            if let Some((at, _)) = s.char_indices().nth(i) {
                s.remove(at);
            }
        };
        match k {
            Key::Back | Key::Del | Key::Cut if self.all => {
                if k == Key::Cut {
                    self.copied = Some(self.edit.clone());
                }
                self.edit.clear();
                self.caret = 0;
            }
            Key::Back if self.caret > 0 => {
                self.caret -= 1;
                cut(&mut self.edit, self.caret);
            }
            Key::Del => cut(&mut self.edit, self.caret),
            Key::Left => self.caret = if self.all { 0 } else { self.caret.saturating_sub(1) },
            Key::Right => self.caret = if self.all { n } else { (self.caret + 1).min(n) },
            Key::Home => self.caret = 0,
            Key::End => self.caret = n,
            Key::Copy | Key::Cut => {
                self.copied = Some(self.edit.clone());
                return;
            }
            Key::All => {
                self.all = n > 0;
                return;
            }
            Key::Paste(s) => {
                self.insert(&s);
                return;
            }
            _ => {}
        }
        self.all = false;
    }

    /// Starts a scrolling region and returns how far it is scrolled.
    pub fn scroll(&mut self, idn: u64, r: Rect) -> f32 {
        let inside = !self.modal && self.inp.inside && has(r, self.inp.x, self.inp.y);
        let wheel = if inside { self.inp.wheel } else { 0.0 };
        let dt = self.dt;
        let e = self.scrolls.entry(idn).or_default();
        let max = (e.2 - r.3).max(0.0);
        e.1 = (e.1 - wheel * 88.0).clamp(0.0, max);
        e.0 += (e.1 - e.0) * (1.0 - (-dt * 18.0).exp());
        if (e.0 - e.1).abs() < 0.3 {
            e.0 = e.1;
        } else {
            self.busy = true;
        }
        let off = e.0;
        self.clip = Some(r);
        off
    }

    pub fn end_scroll(&mut self, p: &mut Painter, idn: u64, r: Rect, content: f32) {
        self.clip = None;
        let Some(e) = self.scrolls.get_mut(&idn) else { return };
        if (e.2 - content).abs() > 0.5 {
            e.2 = content;
            self.busy = true;
        }
        let (off, max) = (e.0, content - r.3);
        if max > 1.0 {
            let th_h = (r.3 * r.3 / content).max(28.0);
            let y = r.1 + (r.3 - th_h) * (off / max).clamp(0.0, 1.0);
            p.rect(r.0 + r.2 - 5.0, y, 3.0, th_h, 1.5, th::ICE.fade(0.22));
        }
    }

    pub fn reset_scroll(&mut self, idn: u64) {
        self.scrolls.remove(&idn);
    }

    fn draw_overlay(&mut self, p: &mut Painter, pw: f32, ph: f32) {
        let Some(mut o) = self.overlay.take() else { return };
        // Opened during this very frame: ignore the click that opened it.
        let fresh = !self.modal;
        let inp = self.inp.clone();
        let mut keep = true;
        let place = |r: &mut Rect| {
            if r.1 + r.3 > ph - 12.0 {
                r.1 = (r.1 - r.3 - 42.0).max(12.0).min(ph - 12.0 - r.3);
            }
            r.0 = r.0.clamp(12.0, (pw - r.2 - 12.0).max(12.0));
        };
        match &mut o {
            Overlay::List { id, r, items, sel, fonts, filter, scroll } => {
                if fresh {
                    place(r);
                }
                let (x, y, w, h) = *r;
                p.shadow(x, y + 6.0, w, h, 12.0, 24.0, Col::rgba(0, 0.55));
                p.rect(x, y, w, h, 12.0, Col::rgb(0x142130));
                p.edge(x, y, w, h, 12.0, th::EDGE);
                let mut top = y + 4.0;
                if *fonts {
                    if !fresh {
                        for k in &inp.keys {
                            if *k == Key::Back {
                                filter.pop();
                                *scroll = 0.0;
                            }
                        }
                        let add: String = inp.text.chars().filter(|c| !c.is_control()).collect();
                        if !add.is_empty() {
                            *filter += &add;
                            *scroll = 0.0;
                        }
                    }
                    p.icon("search", x + 14.0, y + 14.0, 16.0, th::MUTED);
                    let (s, c) = if filter.is_empty() { ("Type to search", th::MUTED) } else { (filter.as_str(), th::TEXT) };
                    p.text(s, x + 40.0, y + 22.0, &t(13.5).mid(), c);
                    p.rect(x, y + 43.0, w, 1.0, 0.0, th::HAIR);
                    top = y + 44.0;
                }
                let f = filter.to_lowercase();
                let list: Vec<(usize, &String)> = items.iter().enumerate().filter(|(_, n)| f.is_empty() || n.to_lowercase().contains(&f)).collect();
                let vh = y + h - 4.0 - top;
                let max = (list.len() as f32 * 32.0 - vh).max(0.0);
                if !fresh {
                    *scroll -= inp.wheel * 72.0;
                }
                *scroll = scroll.clamp(0.0, max);
                let (sc, sl) = (*scroll, *sel);
                let mut chosen = None;
                let hov = has((x, top, w, vh), inp.x, inp.y);
                p.layer((x, top, w, vh), 1.0, |p| {
                    for (k, (n, s)) in list.iter().enumerate() {
                        let yy = top + k as f32 * 32.0 - sc;
                        if yy < top - 32.0 || yy > top + vh {
                            continue;
                        }
                        let over = hov && inp.y >= yy && inp.y < yy + 32.0;
                        if over || *n == sl {
                            p.rect(x + 4.0, yy, w - 8.0, 32.0, 8.0, th::ICE.fade(if over { 0.12 } else { 0.06 }));
                        }
                        let mut ts = t(13.5).mid().max(w - 48.0);
                        if *fonts {
                            ts.family = (*s).clone();
                            ts.size = 14.5;
                        }
                        p.text(s, x + 14.0, yy + 16.0, &ts, th::TEXT);
                        if *n == sl {
                            p.icon("check", x + w - 30.0, yy + 8.0, 16.0, th::TEXT2);
                        }
                        if over && inp.released && !fresh {
                            chosen = Some(*n);
                        }
                    }
                    if list.is_empty() {
                        p.text("No match", x + 14.0, top + 16.0, &t(13.5).mid(), th::MUTED);
                    }
                });
                if max > 0.0 {
                    let bh = (vh * vh / (vh + max)).max(24.0);
                    p.rect(x + w - 6.0, top + (vh - bh) * sc / max, 3.0, bh, 1.5, th::ICE.fade(0.25));
                }
                if let Some(n) = chosen {
                    self.picked = Some((*id, n));
                    keep = false;
                }
                if !fresh && inp.pressed && !has(*r, inp.x, inp.y) {
                    keep = false;
                }
                self.hand |= hov;
            }
            Overlay::Color { id, r, h, s, v, a, drag } => {
                if fresh {
                    place(r);
                }
                let (x, y, w, hh) = *r;
                p.shadow(x, y + 6.0, w, hh, 12.0, 24.0, Col::rgba(0, 0.55));
                p.rect(x, y, w, hh, 12.0, Col::rgb(0x142130));
                p.edge(x, y, w, hh, 12.0, th::EDGE);
                let sq = (x + 12.0, y + 12.0, w - 24.0, 112.0);
                let bars = [(x + 12.0, y + 136.0, w - 24.0, 12.0), (x + 12.0, y + 160.0, w - 24.0, 12.0)];
                if inp.pressed && !fresh {
                    let big = |r: Rect| (r.0 - 6.0, r.1 - 5.0, r.2 + 12.0, r.3 + 10.0);
                    *drag = if has(big(sq), inp.x, inp.y) { 1 } else if has(big(bars[0]), inp.x, inp.y) { 2 } else if has(big(bars[1]), inp.x, inp.y) { 3 } else { 0 };
                }
                let fx = ((inp.x - sq.0) / sq.2).clamp(0.0, 1.0);
                let mut ch = *drag != 0 && (inp.down || inp.released);
                match *drag {
                    1 => (*s, *v) = (fx, 1.0 - ((inp.y - sq.1) / sq.3).clamp(0.0, 1.0)),
                    2 => *h = fx.min(0.9999),
                    3 => *a = (fx * 100.0).round() / 100.0,
                    _ => ch = false,
                }
                if !inp.down {
                    *drag = 0;
                }
                // Typing or pasting a hex value works while the picker is open.
                if !fresh {
                    let mut e = self.edit.clone();
                    for k in &inp.keys {
                        match k {
                            Key::Back => {
                                e.pop();
                            }
                            Key::Paste(s) => e = s.trim().chars().take(9).collect(),
                            Key::Enter => keep = false,
                            _ => {}
                        }
                    }
                    for c in inp.text.chars().filter(|c| c.is_ascii_hexdigit() || *c == '#') {
                        if e.len() >= 7 {
                            e = "#".into();
                        }
                        e.push(c.to_ascii_uppercase());
                    }
                    if e != self.edit {
                        if !e.starts_with('#') {
                            e.insert(0, '#');
                        }
                        if let (Some(c), true) = (Col::parse(&e), e.len() >= 7) {
                            (*h, *s, *v) = c.hsv();
                            ch = true;
                        }
                        self.edit = e;
                    } else if ch {
                        self.edit = Col::from_hsv(*h, *s, *v, 1.0).hex();
                    }
                }
                let col = Col::from_hsv(*h, *s, *v, *a);
                p.rect_grad(sq.0, sq.1, sq.2, sq.3, 6.0, Col::rgb(0xffffff), Col::from_hsv(*h, 1.0, 1.0, 1.0), 90.0);
                p.rect_grad(sq.0, sq.1, sq.2, sq.3, 6.0, Col::rgba(0, 0.0), Col::rgb(0), 0.0);
                let (kx, ky) = (sq.0 + *s * sq.2, sq.1 + (1.0 - *v) * sq.3);
                p.circle(kx, ky, 7.0, Col::rgb(0xffffff));
                p.circle(kx, ky, 5.0, Col { a: 1.0, ..col });
                let b = bars[0];
                for i in 0..6 {
                    let sw = b.2 / 6.0;
                    p.rect_grad(b.0 + sw * i as f32, b.1, sw + 0.5, b.3, 0.0, Col::from_hsv(i as f32 / 6.0, 0.85, 0.95, 1.0), Col::from_hsv((i + 1) as f32 / 6.0, 0.85, 0.95, 1.0), 90.0);
                }
                let b2 = bars[1];
                p.rect(b2.0, b2.1, b2.2, b2.3, 0.0, th::ICE.fade(0.12));
                p.rect_grad(b2.0, b2.1, b2.2, b2.3, 0.0, Col { a: 0.0, ..col }, Col { a: 1.0, ..col }, 90.0);
                for (q, b) in [(*h, b), (*a, b2)] {
                    p.rect(b.0 + q * b.2 - 3.0, b.1 - 3.0, 6.0, b.3 + 6.0, 3.0, Col::rgb(0xffffff));
                }
                p.rect(x + 12.0, y + 188.0, w - 24.0, 36.0, 8.0, th::ICE.fade(0.08));
                p.text(&self.edit, x + 24.0, y + 206.0, &crate::gfx::Ts::new(th::MONO, 13.0).mid(), th::TEXT);
                p.text(&format!("{}%", (*a * 100.0).round()), x + w - 24.0, y + 206.0, &crate::gfx::Ts::new(th::MONO, 13.0).mid().right(), th::MUTED);
                if ch {
                    self.colored = Some((*id, col));
                }
                if !fresh && inp.pressed && *drag == 0 && !has(*r, inp.x, inp.y) {
                    keep = false;
                }
            }
        }
        if inp.keys.contains(&Key::Esc) && !fresh {
            keep = false;
        }
        self.busy = true;
        if keep {
            self.overlay = Some(o);
        }
    }
}
