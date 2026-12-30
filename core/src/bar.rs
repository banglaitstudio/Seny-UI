//! The taskbar. Drawn the same way on all four edges.

use crate::config::{Align, Backing, Bar, Edge, Indicator, Shape};
use crate::data::Data;
use crate::gfx::{self, Col, Painter, Ts};
use crate::theme::{self as th, t};
use crate::ui::{id, sub, Rect, Ui};
use std::sync::Arc;
use tiny_skia::Pixmap;

#[derive(Clone, Default)]
pub struct Item {
    pub key: String,
    pub title: String,
    pub icon: Option<Arc<Pixmap>>,
    pub windows: usize,
    pub active: bool,
    pub alert: bool,
}

#[derive(Clone, Default)]
pub struct Status {
    pub wifi_on: bool,
    /// 0 to 100
    pub signal: u32,
    pub wired: bool,
    pub online: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Seny,
    Start,
    Search,
    Tasks,
    App(String),
    AppNew(String),
    AppMenu(String, f32),
    BarMenu(f32),
    Quick,
    Clock,
    Media,
    PlayPause,
    Next,
    Volume(f32),
}

pub fn wifi_icon(s: &Status) -> &'static str {
    if s.wired {
        "ethernet-port"
    } else if !s.wifi_on || !s.online {
        "wifi-off"
    } else if s.signal > 66 {
        "wifi"
    } else if s.signal > 33 {
        "wifi-high"
    } else {
        "wifi-low"
    }
}

pub fn volume_icon(d: &Data) -> &'static str {
    if d.muted || d.volume < 0.005 {
        "volume-x"
    } else if d.volume < 0.34 {
        "volume"
    } else if d.volume < 0.67 {
        "volume-1"
    } else {
        "volume-2"
    }
}

pub fn battery_icon(d: &Data) -> &'static str {
    if d.charging {
        "battery-charging"
    } else if d.battery > 0.75 {
        "battery-full"
    } else if d.battery > 0.3 {
        "battery-medium"
    } else {
        "battery-low"
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cell {
    Seny,
    Start,
    Search,
    Tasks,
    Sep,
    App(usize),
    Media,
    Quick,
    Clock,
}

/// How far the bar has popped up. Every item has its own turn: those next to
/// `origin`, where the pointer is, come first and leave last.
#[derive(Clone, Copy, Debug)]
pub struct Pop {
    /// 0 gone, 1 all there. Runs at an even pace, the easing happens per item.
    pub phase: f32,
    pub showing: bool,
    /// Along the bar, logical units from its start.
    pub origin: f32,
}

impl Pop {
    pub const FULL: Pop = Pop { phase: 1.0, showing: true, origin: 0.0 };

    /// Size and opacity for something at `at` on a bar of length `len`.
    fn at(&self, at: f32, len: f32) -> (f32, f32) {
        if self.phase >= 1.0 {
            return (1.0, 1.0);
        }
        // The far end starts when a little under half of the time is over.
        const SPREAD: f32 = 0.45;
        let far = self.origin.max(len - self.origin).max(1.0);
        let wait = (at - self.origin).abs() / far * SPREAD;
        let u = ((self.phase - wait) / (1.0 - SPREAD)).clamp(0.0, 1.0);
        let k = if self.showing {
            // Swells a touch past its size, then settles, like a bubble does.
            let (c, v) = (1.9, u - 1.0);
            1.0 + (c + 1.0) * v * v * v + c * v * v
        } else {
            u * u * (3.0 - 2.0 * u)
        };
        (k.max(0.0), (u * 2.6).min(1.0))
    }
}

struct Placed {
    cell: Cell,
    at: f32,
    len: f32,
}

pub struct Laid {
    /// Bar rectangle relative to the display, logical units.
    pub rect: Rect,
    cells: Vec<Placed>,
    /// Smallest room between two neighbours.
    tight: f32,
    /// How many app icons did not fit.
    pub hidden: usize,
}

fn clock_lines(b: &Bar, d: &Data) -> (String, String) {
    use chrono::Timelike;
    let mut time = format!("{}:{:02}", d.hour_text(), d.now.minute());
    if b.seconds {
        time += &format!(":{:02}", d.now.second());
    }
    if !d.h24 && !b.edge.vertical() {
        time += if d.now.hour() < 12 { " AM" } else { " PM" };
    }
    let date = if b.edge.vertical() { d.now.format("%-d %b").to_string() } else { d.now.format("%a %-d %b").to_string() };
    (time, date)
}

/// Space the bar takes away from windows, logical units.
pub fn reserved(b: &Bar) -> f32 {
    if b.autohide || !b.keep_clear { 0.0 } else { depth(b) }
}

/// From the screen edge to the far side of the bar.
pub fn depth(b: &Bar) -> f32 {
    b.size + if b.shape == Shape::Full { 0.0 } else { b.margin }
}

/// Room between two neighbours.
fn between(b: &Bar, one: (Cell, f32), two: (Cell, f32), cell: f32) -> f32 {
    let boxed = |c: (Cell, f32)| match c.0 {
        Cell::Media | Cell::Quick => true,
        Cell::Search => c.1 > cell,
        _ => false,
    };
    // Things with a surface of their own must not touch, whatever the setting says.
    if b.back == Backing::Bubbles || boxed(one) || boxed(two) { b.gap.max(6.0) } else { b.gap }
}

/// Widest and narrowest search box. Below that it becomes an icon.
const SEARCH: [f32; 3] = [176.0, 144.0, 112.0];

pub fn layout(b: &Bar, d: &Data, items: &[Item], dw: f32, dh: f32, g: &mut gfx::Gfx) -> Laid {
    let vert = b.edge.vertical();
    let m = if b.shape == Shape::Full { 0.0 } else { b.margin };
    let long = if vert { dh } else { dw } - 2.0 * m;
    let cell = (b.size - 10.0).max(b.icon + 8.0).min(b.size);
    let pad = ((b.size - cell) / 2.0).max(4.0) + if b.radius > 14.0 { 2.0 } else { 0.0 };
    let items = if b.apps { items } else { &[] };
    let mut tail = vec![];
    if b.media && b.has_tail() && d.media.present {
        tail.push((Cell::Media, if vert { cell } else { 196.0 }));
    }
    let icons = 2 + (d.battery >= 0.0) as usize;
    if b.quick && b.has_tail() {
        tail.push((Cell::Quick, if vert { 14.0 + icons as f32 * 24.0 } else { 18.0 + icons as f32 * 26.0 }));
    }
    if b.clock && b.has_tail() {
        let (time, date) = clock_lines(b, d);
        let tw = g.measure(&time.replace(|c: char| c.is_ascii_digit(), "0"), &t(13.5).w(500)).0;
        let dww = if b.date { g.measure(&date, &t(12.0)).0 } else { 0.0 };
        tail.push((Cell::Clock, if vert { if b.date { 46.0 } else { 30.0 } } else { (tw.max(dww) + 24.0).ceil() }));
    }
    let span = |v: &[(Cell, f32)]| v.iter().map(|c| c.1).sum::<f32>() + v.windows(2).map(|w| between(b, w[0], w[1], cell)).sum::<f32>();
    let build = |search: f32, shown: usize| {
        let mut v = vec![(Cell::Seny, cell)];
        if b.start {
            v.push((Cell::Start, cell));
        }
        if b.search {
            v.push((Cell::Search, search.max(cell)));
        }
        if b.tasks {
            v.push((Cell::Tasks, cell));
        }
        if shown > 0 && b.back == Backing::Bar {
            v.push((Cell::Sep, 9.0));
        }
        v.extend((0..shown).map(|i| (Cell::App(i), cell)));
        v
    };
    // On a crowded bar the song gives way first, then the search box gets smaller,
    // and only then do apps drop off the end.
    let fits = |v: &[(Cell, f32)], tail: &[(Cell, f32)]| span(v) + span(tail) + 2.0 * pad + if tail.is_empty() { 0.0 } else { 20.0 } <= long + 0.01;
    let sizes: &[f32] = if b.search_wide && !vert { &SEARCH } else { &[0.0] };
    if !fits(&build(sizes[0], 0), &tail) && tail.first().is_some_and(|c| c.0 == Cell::Media) {
        tail.remove(0);
    }
    // A very short edge: the buttons at the end go before anything overlaps.
    while !tail.is_empty() && !fits(&build(0.0, 0), &tail) {
        tail.remove(0);
    }
    let search = sizes.iter().copied().find(|w| fits(&build(*w, items.len()), &tail)).unwrap_or(sizes[sizes.len() - 1]);
    let search = if fits(&build(search, 0), &tail) { search } else { 0.0 };
    let shown = (0..=items.len()).rev().find(|n| fits(&build(search, *n), &tail)).unwrap_or(0);
    let lead = build(search, shown);
    let (lead_len, tail_len) = (span(&lead), span(&tail));
    let compact = b.hugs();
    let len = if compact { (lead_len + tail_len + 2.0 * pad + if tail.is_empty() { 0.0 } else { 20.0 }).min(long) } else { long };
    let off = if compact {
        match b.align {
            Align::Start => m,
            Align::Center => m + (long - len) / 2.0,
            Align::End => m + long - len,
        }
    } else {
        m
    };
    let rect = match b.edge {
        Edge::Bottom => (off, dh - m - b.size, len, b.size),
        Edge::Top => (off, m, len, b.size),
        Edge::Left => (m, off, b.size, len),
        Edge::Right => (dw - m - b.size, off, b.size, len),
    };
    let tail_at = len - pad - tail_len;
    let start = if compact {
        pad
    } else {
        match b.align {
            Align::Start => pad,
            // Centred on the display, but never under the clock.
            Align::Center => ((len - lead_len) / 2.0).min(tail_at - if tail.is_empty() { 0.0 } else { 20.0 } - lead_len).max(pad),
            Align::End => (tail_at - if tail.is_empty() { 0.0 } else { 20.0 } - lead_len).max(pad),
        }
    };
    let mut cells = vec![];
    let mut tight = 99.0f32;
    let mut run = |v: Vec<(Cell, f32)>, mut at: f32| {
        for (i, c) in v.iter().enumerate() {
            cells.push(Placed { cell: c.0, at, len: c.1 });
            let room = v.get(i + 1).map_or(0.0, |n| between(b, *c, *n, cell));
            if i + 1 < v.len() {
                tight = tight.min(room);
            }
            at += c.1 + room;
        }
    };
    run(lead, start);
    run(tail, tail_at);
    Laid { rect, cells, tight, hidden: items.len() - shown }
}

/// Paints the bar into its own window and returns what was clicked, plus the
/// label to show as a tooltip and where.
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, ui: &mut Ui, b: &Bar, d: &Data, st: &Status, items: &[Item], l: &Laid, open: bool, pop: &Pop) -> (Vec<Event>, Option<(String, f32)>) {
    let (w, h) = (l.rect.2, l.rect.3);
    let vert = b.edge.vertical();
    let r = if b.shape == Shape::Full { 0.0 } else { b.radius.min(b.size / 2.0) };
    let tint = b.colour();
    // Icons and text flip to dark when the bar gets bright.
    let light = tint.luma() > 0.6 && tint.a > 0.45 && b.back != Backing::None;
    let ink = if light { th::NIGHT } else { th::ICE };
    // A marker in the bar's own shade would vanish on it.
    let accent = Col::parse(&b.accent).filter(|c| (c.luma() - if light { 1.0 } else { 0.0 }).abs() > 0.2).unwrap_or(ink);
    let saved = p.backdrop;
    if !b.blur || b.blur_amount <= 0.0 {
        p.backdrop = None;
    }
    // A fully clear pixel lets clicks fall through, so keep a trace of colour.
    let fill = Col { a: tint.a.max(0.012), ..tint };
    // Light glass gets a white rim, dark glass an icy one.
    let rim = if light { Col::rgba(0xFFFFFF, (b.border * 3.0).min(1.0)) } else { Col { a: b.border, ..ink } };
    let len = if vert { h } else { w };
    if pop.phase <= 0.0 {
        p.backdrop = saved;
        return (vec![], None);
    }
    if b.back == Backing::Bar {
        if pop.phase >= 1.0 {
            p.glass(0.0, 0.0, w, h, r, fill, rim);
        } else {
            // The bar itself inflates from the pointer to both ends.
            let (k, a) = pop.at(pop.origin, len);
            let (k, old) = (k.min(1.0), p.alpha);
            p.alpha *= a;
            let (o, q) = (pop.origin * (1.0 - k), (len * k).max(1.0));
            let t = b.size * (0.4 + 0.6 * k);
            let c = (b.size - t) / 2.0;
            if vert { p.glass(c, o, t, q, r.min(t / 2.0), fill, rim) } else { p.glass(o, c, q, t, r.min(t / 2.0), fill, rim) }
            p.alpha = old;
        }
    }
    if pop.phase < 1.0 {
        // While it pops, everything is drawn once at its normal size and that
        // picture is scaled item by item. Text at a new size for every frame is
        // what used to make this stutter.
        let (pw, ph) = (p.pm.width(), p.pm.height());
        let old = ui.flat.take().filter(|f| (f.width(), f.height()) == (pw, ph));
        let (mut ev, mut tip) = (vec![], None);
        let flat = match old {
            // Without the pointer on it nothing changes, so one picture does.
            Some(f) if !ui.inp.inside && !ui.busy => f,
            old => {
                let Some(mut f) = old.or_else(|| Pixmap::new(pw, ph)) else { return (ev, tip) };
                f.fill(tiny_skia::Color::TRANSPARENT);
                let mut q = Painter::new(&mut f, p.g, p.s).with_backdrop(p.backdrop, p.screen);
                (ev, tip) = cells(&mut q, ui, b, d, st, items, l, open, Look { ink, accent, fill, rim, r });
                f
            }
        };
        for c in &l.cells {
            let mid = c.at + c.len / 2.0;
            let (k, a) = pop.at(mid, len);
            if k < 0.02 || a < 0.01 {
                continue;
            }
            // The overshoot stays within the room to the neighbours.
            let k = if k > 1.0 { 1.0 + (k - 1.0).min((l.tight - 1.0).max(1.5) / c.len) } else { k };
            let (e, s) = (l.tight / 2.0, p.s);
            let (x, y, cw, ch, ax, ay) = if vert { (0.0, c.at - e, w, c.len + 2.0 * e, w / 2.0, mid) } else { (c.at - e, 0.0, c.len + 2.0 * e, h, mid, h / 2.0) };
            let (ax, ay) = (ax * s, ay * s);
            let to = |v: f32, a: f32| a + (v * s - a) * k;
            p.part(flat.as_ref(), (to(x, ax), to(y, ay), cw * s * k, ch * s * k), k, (ax * (1.0 - k), ay * (1.0 - k)), a);
        }
        ui.flat = Some(flat);
        p.backdrop = saved;
        return (ev, tip);
    }
    ui.flat = None;
    let r = cells(p, ui, b, d, st, items, l, open, Look { ink, accent, fill, rim, r });
    p.backdrop = saved;
    r
}

/// Colours and corner of the bar, worked out once per frame.
struct Look {
    ink: Col,
    accent: Col,
    fill: Col,
    rim: Col,
    r: f32,
}

/// How much something may grow under the pointer. Two neighbours can both be
/// large while the pointer moves from one to the other, and still never touch.
fn swell(l: &Laid, b: &Bar, long: f32, cs: f32) -> f32 {
    if long > cs * 1.5 {
        return 0.0;
    }
    (0.1f32).min((l.tight - 1.0).clamp(0.0, 5.0) / long).min((b.size / cs - 1.0).max(0.0))
}

/// Everything on the bar, at its normal size.
#[allow(clippy::too_many_arguments)]
fn cells(p: &mut Painter, ui: &mut Ui, b: &Bar, d: &Data, st: &Status, items: &[Item], l: &Laid, open: bool, k: Look) -> (Vec<Event>, Option<(String, f32)>) {
    let Look { ink, accent, fill, rim, r } = k;
    let (w, h) = (l.rect.2, l.rect.3);
    let vert = b.edge.vertical();
    let mut ev = vec![];
    let mut tip = None;
    let cs = l.cells.first().map_or(40.0, |c| c.len);
    let cross = (b.size - cs) / 2.0;
    let inner = (r - cross).clamp(6.0, 14.0);
    for c in &l.cells {
        let (x, y, cw, ch) = if vert { (cross, c.at, cs, c.len) } else { (c.at, cross, c.len, cs) };
        let (cx, cy) = (x + cw / 2.0, y + ch / 2.0);
        if c.cell == Cell::Sep {
            let q = b.size * 0.2;
            let line = ink.fade(0.18);
            if vert {
                p.rect(cx - q, cy, q * 2.0, 1.0, 0.0, line);
            } else {
                p.rect(cx, cy - q, 1.0, q * 2.0, 0.0, line);
            }
            continue;
        }
        let key = match c.cell {
            Cell::App(i) => sub(id("app"), id(&items[i].key) as usize),
            c => id(&format!("{c:?}")),
        };
        let a = ui.area(key, (x, y, cw, ch));
        let press = ui.anim(sub(key, 3), if a.held && a.hover { 1.0 } else { 0.0 }, 110.0);
        let right = a.hover && ui.inp.right;
        let mid = a.hover && ui.inp.middle;
        // Everything below draws at its normal size; the canvas shrinks and
        // swells around the middle of the item instead.
        let long = cw.max(ch);
        let grow = if b.swell { swell(l, b, long, cs) * a.glow } else { 0.0 };
        let k = ((1.0 + grow) * 200.0).round() / 200.0;
        let old = (p.s, p.tx, p.ty, p.alpha);
        p.tx += cx * p.s * (1.0 - k);
        p.ty += cy * p.s * (1.0 - k);
        p.s *= k;
        // Two lines of clock need more of the corner than a circle leaves.
        let round = b.radius.min(cw / 2.0).min(ch / 2.0).min(if vert && c.cell == Cell::Clock { 13.0 } else { 99.0 });
        match b.back {
            Backing::Bar => {}
            Backing::Bubbles => {
                p.glass(x, y, cw, ch, round, fill, rim);
            }
            Backing::None => {
                // App icons stand on the wallpaper as they are. Only thin white
                // lines and text get a hint of shade, or snow would swallow them.
                if !matches!(c.cell, Cell::App(_)) {
                    // Song titles and the clock are small text, so their shade
                    // reaches all the way to the ends and is a little deeper.
                    let wide = cw > ch * 1.6;
                    let (sx, sy) = if wide { (10.0, ch * 0.26) } else { (cw * 0.24, ch * 0.3) };
                    p.shadow(x + sx, y + sy, cw - 2.0 * sx, ch - 2.0 * sy, ch * 0.2, 14.0, Col::rgba(0x060A10, if wide { 0.5 } else { 0.3 }));
                }
                p.rect(x, y, cw, ch, 0.0, Col::rgba(0x060A10, 0.012));
            }
        }
        let bubble = b.back == Backing::Bubbles;
        let inner = if bubble { round } else { inner };
        let soft = if b.back == Backing::None { 0.9 } else { 0.68 };
        let hover_bg = |p: &mut Painter, base: f32| {
            // A bubble is already a surface of its own.
            let base = if b.back != Backing::Bar && base < 0.06 { 0.0 } else { base };
            let v = base + 0.10 * a.glow;
            if v > 0.003 {
                p.rect(x, y, cw, ch, inner, ink.fade(v));
            }
        };
        let is = b.icon * (1.0 - 0.07 * press);
        let mut name = String::new();
        match c.cell {
            Cell::Seny => {
                hover_bg(p, if open { 0.14 } else { 0.0 });
                // The one flourish: the star leans into its long diagonal while the panel is open.
                let turn = ui.anim(sub(key, 4), if open { 1.0 } else { 0.0 }, 320.0);
                let s = is * 0.96;
                if turn > 0.01 {
                    p.rotated((cx - s, cy - s, s * 2.0, s * 2.0), (cx, cy), turn * 60.0, |p| p.icon("star", cx - s / 2.0, cy - s / 2.0, s, ink));
                } else {
                    p.icon("star", cx - s / 2.0, cy - s / 2.0, s, ink);
                }
                name = "Seny UI settings".into();
                if a.clicked {
                    ev.push(Event::Seny);
                }
            }
            Cell::Start => {
                hover_bg(p, 0.0);
                let s = is * 0.74;
                // Four tiles for Start, nine for the apps of a Mac.
                let (n, q, r) = if crate::MAC { (3, s * 0.25, 2.0) } else { (2, s * 0.455, 1.5) };
                let step = (s - q) / (n - 1) as f32;
                for i in 0..n * n {
                    p.rect(cx - s / 2.0 + (i % n) as f32 * step, cy - s / 2.0 + (i / n) as f32 * step, q, q, r, ink);
                }
                name = if crate::MAC { "Apps" } else { "Start" }.into();
                if a.clicked {
                    ev.push(Event::Start);
                }
            }
            Cell::Search if cw > ch * 1.5 => {
                hover_bg(p, 0.05);
                p.icon_w("search", x + 14.0, cy - 8.0, 16.0, 1.6, ink.fade(0.8));
                p.text("Search", x + 40.0, cy, &t(13.5).mid(), ink.fade(0.72));
                if a.clicked {
                    ev.push(Event::Search);
                }
            }
            Cell::Search | Cell::Tasks => {
                hover_bg(p, 0.0);
                let s = is * 0.8;
                let (ic, e, n) = if c.cell == Cell::Search { ("search", Event::Search, "Search") } else { ("layers", Event::Tasks, if crate::MAC { "Mission Control" } else { "Task view" }) };
                p.icon_w(ic, cx - s / 2.0, cy - s / 2.0, s, 1.6, ink);
                name = n.into();
                if a.clicked {
                    ev.push(e);
                }
            }
            Cell::App(i) => {
                let it = &items[i];
                let on = ui.anim(sub(key, 5), it.active as u8 as f32, 180.0);
                hover_bg(p, on * if b.indicator == Indicator::Fill { 0.2 } else { 0.1 });
                match &it.icon {
                    Some(pm) => p.image((**pm).as_ref(), cx - is / 2.0, cy - is / 2.0, is, is, 0.0, 1.0),
                    None => {
                        p.rect(cx - is / 2.0, cy - is / 2.0, is, is, 7.0, ink.fade(0.16));
                        let ch: String = it.title.chars().take(1).collect::<String>().to_uppercase();
                        p.text(&ch, cx, cy, &t(is * 0.5).w(500).mid().center(), ink);
                    }
                }
                let run = ui.anim(sub(key, 6), (it.windows > 0) as u8 as f32, 200.0);
                if run > 0.01 && b.indicator != Indicator::Fill {
                    let c = if it.alert { th::BAD } else { accent.fade(0.45 + 0.55 * on) };
                    let l = if b.indicator == Indicator::Line { 5.0 + 11.0 * on + if it.windows > 1 { 3.0 } else { 0.0 } } else { 4.0 } * run;
                    let th_ = if b.indicator == Indicator::Line { 3.0 } else { 4.0 };
                    match b.edge {
                        Edge::Bottom => p.rect(cx - l / 2.0, h - th_ - 1.5, l, th_, th_ / 2.0, c),
                        Edge::Top => p.rect(cx - l / 2.0, 1.5, l, th_, th_ / 2.0, c),
                        Edge::Left => p.rect(1.5, cy - l / 2.0, th_, l, th_ / 2.0, c),
                        Edge::Right => p.rect(w - th_ - 1.5, cy - l / 2.0, th_, l, th_ / 2.0, c),
                    }
                }
                name = it.title.clone();
                if a.clicked {
                    ev.push(Event::App(it.key.clone()));
                } else if mid {
                    ev.push(Event::AppNew(it.key.clone()));
                } else if right {
                    ev.push(Event::AppMenu(it.key.clone(), if vert { cy } else { cx }));
                }
            }
            Cell::Media => {
                let m = &d.media;
                hover_bg(p, 0.05);
                let cs2 = (cs - 12.0).min(32.0);
                let ax = if vert { cx - cs2 / 2.0 } else { x + 6.0 };
                match &m.cover {
                    Some(c) => p.image((**c).as_ref(), ax, cy - cs2 / 2.0, cs2, cs2, 5.0, 1.0),
                    None => {
                        p.rect(ax, cy - cs2 / 2.0, cs2, cs2, 5.0, ink.fade(0.14));
                        p.icon("music-2", ax + cs2 / 2.0 - 8.0, cy - 8.0, 16.0, ink);
                    }
                }
                let mut on_btn = false;
                if !vert {
                    let tx = x + 6.0 + cs2 + 10.0;
                    let mw = x + cw - tx - 58.0;
                    p.text(&m.title, tx, cy - 8.0, &t(12.5).w(500).mid().max(mw), ink);
                    p.text(&m.artist, tx, cy + 9.0, &t(11.5).mid().max(mw), ink.fade(soft));
                    for (k, (ic, e)) in [(if m.playing { "pause" } else { "play" }, Event::PlayPause), ("skip-forward", Event::Next)].into_iter().enumerate() {
                        let bx = x + cw - 54.0 + 26.0 * k as f32;
                        let over = a.hover && ui.inp.x >= bx - 2.0 && ui.inp.x < bx + 24.0;
                        p.icon_solid(ic, bx + 4.0, cy - 7.0, 14.0, ink.fade(if over { 1.0 } else { 0.7 }));
                        if over {
                            on_btn = true;
                            if a.clicked {
                                ev.push(e);
                            }
                        }
                    }
                }
                name = format!("{}, {}", m.title, m.artist);
                if a.clicked && !on_btn {
                    ev.push(Event::Media);
                }
            }
            Cell::Quick => {
                hover_bg(p, 0.05);
                let mut ic = vec![wifi_icon(st), volume_icon(d)];
                if d.battery >= 0.0 {
                    ic.push(battery_icon(d));
                }
                let step = if vert { 24.0 } else { 26.0 };
                let n = ic.len() as f32;
                for (k, i) in ic.iter().enumerate() {
                    let o = (k as f32 - (n - 1.0) / 2.0) * step;
                    let (ix, iy) = if vert { (cx, cy + o) } else { (cx + o, cy) };
                    p.icon(i, ix - 8.5, iy - 8.5, 17.0, ink);
                }
                name = "Wi-Fi, sound and background apps".into();
                if a.clicked {
                    ev.push(Event::Quick);
                }
                if a.hover && ui.inp.wheel != 0.0 {
                    ev.push(Event::Volume(ui.inp.wheel * 0.02));
                }
            }
            Cell::Clock => {
                hover_bg(p, 0.0);
                let (time, date) = clock_lines(b, d);
                let two = b.date && b.size >= 40.0;
                if vert {
                    let ts = Ts { size: 13.0, ..t(13.0).w(500).mid().center() };
                    p.text(&time, cx, if two { cy - 9.0 } else { cy }, &ts, ink);
                    if two {
                        p.text(&date, cx, cy + 10.0, &t(11.0).mid().center(), ink.fade(soft));
                    }
                } else {
                    let rx = x + cw - 12.0;
                    p.text(&time, rx, if two { cy - 8.5 } else { cy }, &t(13.5).w(500).mid().right(), ink);
                    if two {
                        p.text(&date, rx, cy + 9.0, &t(12.0).mid().right(), ink.fade(soft));
                    }
                }
                name = d.now.format("%A %-d %B %Y").to_string();
                if a.clicked {
                    ev.push(Event::Clock);
                }
            }
            Cell::Sep => {}
        }
        (p.s, p.tx, p.ty, p.alpha) = old;
        if a.hover && !name.is_empty() {
            tip = Some((name, if vert { cy } else { cx }));
        }
        if right && !matches!(c.cell, Cell::App(_)) {
            ev.push(Event::BarMenu(if vert { cy } else { cx }));
        }
    }
    if ui.inp.right && !ev.iter().any(|e| matches!(e, Event::AppMenu(..) | Event::BarMenu(..))) {
        ev.push(Event::BarMenu(if vert { ui.inp.y } else { ui.inp.x }));
    }
    (ev, tip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Gfx;

    #[test]
    fn pops_from_the_pointer_outwards() {
        let p = Pop { phase: 0.3, showing: true, origin: 100.0 };
        let (near, far) = (p.at(110.0, 1000.0).0, p.at(900.0, 1000.0).0);
        assert!(near > 0.5 && far < 0.05, "{near} {far}");
        // It overshoots a little on the way in, never on the way out.
        let peak = |showing| (0..=100).map(|i| Pop { phase: i as f32 / 100.0, showing, origin: 0.0 }.at(0.0, 500.0).0).fold(0.0, f32::max);
        assert!(peak(true) > 1.04 && peak(true) < 1.15);
        assert!(peak(false) <= 1.0);
        for o in [0.0, 500.0] {
            assert_eq!(Pop { phase: 1.0, showing: true, origin: o }.at(250.0, 500.0), (1.0, 1.0));
            assert_eq!(Pop { phase: 0.0, showing: true, origin: o }.at(o, 500.0).1, 0.0);
        }
    }

    #[test]
    fn mini_is_only_as_wide_as_its_icons() {
        let mut g = Gfx::new(vec![], false);
        let items: Vec<Item> = (0..10).map(|i| Item { key: i.to_string(), ..Default::default() }).collect();
        let mut b = Bar::default();
        b.set_shape(Shape::Mini);
        let l = layout(&b, &Data::demo(None), &items, 1920.0, 1080.0, &mut g);
        assert!(l.rect.2 < 620.0, "{}", l.rect.2);
        assert_eq!(l.hidden, 0);
        let last = l.cells.last().unwrap();
        let (left, right) = (l.cells[0].at, l.rect.2 - last.at - last.len);
        assert!((left - right).abs() < 0.6, "uneven ends: {left} {right}");
        b.set_shape(Shape::Floating);
        assert_eq!(b, Bar::default());
    }

    fn with_font() -> Gfx {
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/fonts/Geist_400Regular.ttf");
        Gfx::new(vec![std::fs::read(f).unwrap()], false)
    }

    /// Every item keeps its place, also at its largest under the pointer.
    #[test]
    fn nothing_collides() {
        let mut g = with_font();
        let mut n = 0;
        for edge in [Edge::Bottom, Edge::Left] {
            for shape in Shape::ALL {
                for back in Backing::ALL {
                    for (search_wide, mini_tail, seconds, tasks) in [(true, false, false, false), (true, true, true, true), (false, true, false, true), (false, false, true, false)] {
                        for (size, icon) in [(34.0, 18.0), (46.0, 24.0), (52.0, 26.0), (80.0, 48.0)] {
                            for gap in [0.0, 4.0, 12.0] {
                                for apps in [0, 3, 9, 30] {
                                    for width in [700.0, 1024.0, 1366.0, 1920.0, 2560.0] {
                                        let mut b = Bar { edge, back: *back, search_wide, mini_tail, seconds, tasks, ..Bar::default() };
                                        b.set_shape(*shape);
                                        (b.size, b.icon, b.gap) = (size, icon, gap);
                                        let items = vec![Item::default(); apps];
                                        let l = layout(&b, &Data::demo(None), &items, width, width * 0.6, &mut g);
                                        let len = if b.edge.vertical() { l.rect.3 } else { l.rect.2 };
                                        let cs = l.cells[0].len;
                                        for w in l.cells.windows(2) {
                                            let room = w[1].at - w[0].at - w[0].len;
                                            let grown: f32 = w.iter().filter(|c| c.cell != Cell::Sep).map(|c| c.len.max(cs) * swell(&l, &b, c.len.max(cs), cs) / 2.0).sum();
                                            assert!(room - grown > -0.01, "{:?} {:?} {:?} at {width}: room {room}, grown {grown}, {b:?}", w[0].cell, w[1].cell, shape);
                                            // Two surfaces never touch at all.
                                            let boxed = |c: &Placed| matches!(c.cell, Cell::Media | Cell::Quick) || c.cell == Cell::Search && c.len > cs;
                                            assert!(!(boxed(&w[0]) || boxed(&w[1])) || room - grown >= 0.99, "{:?} {:?}: {room} {grown}", w[0].cell, w[1].cell);
                                        }
                                        let end = l.cells.last().unwrap();
                                        assert!(l.cells[0].at >= 0.0 && end.at + end.len <= len + 0.01, "{shape:?} at {width}: {} of {len}", end.at + end.len);
                                        n += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(n > 5000);
    }

    /// The popped picture has to end up as the bar that stays.
    #[test]
    fn the_pop_ends_without_a_jump() {
        let mut g = with_font();
        let (d, st, items) = (Data::demo(None), Status::default(), vec![Item::default(); 5]);
        for back in Backing::ALL {
            for edge in [Edge::Bottom, Edge::Right] {
                let b = Bar { back: *back, edge, search_wide: true, ..Bar::default() };
                let l = layout(&b, &d, &items, 1280.0, 720.0, &mut g);
                let mut shot = |phase: f32| {
                    let mut pm = Pixmap::new(l.rect.2.ceil() as u32, l.rect.3.ceil() as u32).unwrap();
                    let mut p = Painter::new(&mut pm, &mut g, 1.0);
                    draw(&mut p, &mut Ui::default(), &b, &d, &st, &items, &l, false, &Pop { phase, showing: true, origin: 0.0 });
                    pm
                };
                let (a, z) = (shot(0.9999), shot(1.0));
                let off = a.data().iter().zip(z.data()).filter(|(a, z)| a.abs_diff(**z) > 24).count();
                assert!(off * 200 < a.data().len(), "{back:?} {edge:?}: {off} of {}", a.data().len());
            }
        }
    }

    #[test]
    fn everything_can_be_switched_off() {
        let mut g = Gfx::new(vec![], false);
        let b = Bar { start: false, search: false, apps: false, media: false, quick: false, clock: false, ..Bar::default() };
        for edge in Edge::ALL {
            for shape in Shape::ALL {
                for back in Backing::ALL {
                    let b = Bar { edge: *edge, shape: *shape, back: *back, ..b.clone() };
                    let l = layout(&b, &Data::demo(None), &[Item::default()], 1920.0, 1080.0, &mut g);
                    // Only the star is left, so the settings stay reachable.
                    assert_eq!(l.cells.len(), 1);
                    assert!(l.rect.2 > 0.0 && l.rect.3 > 0.0 && l.cells[0].at >= 0.0);
                }
            }
        }
    }
}
