//! Software canvas: shapes, shaped text, glow and frosted glass.
//! Everything Seny UI shows on screen goes through [`Painter`].

use crate::icons;
use cosmic_text::{
    fontdb, Attrs, Buffer, CacheKeyFlags, Ellipsize, EllipsizeHeightLimit, Family, FontSystem,
    LayoutGlyph, LetterSpacing, Metrics, Shaping, Style, SwashCache, SwashContent, Weight, Wrap,
};
use std::collections::HashMap;
use std::rc::Rc;
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient,
    Paint, Path, PathBuilder, Pattern, Pixmap, PixmapMut, PixmapPaint, PixmapRef, Point, Shader,
    SpreadMode, Stroke, Transform,
};

/// Straight (not premultiplied) sRGB colour.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Col {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Col {
    pub const fn rgb(v: u32) -> Self {
        Self { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a: 1.0 }
    }
    pub const fn rgba(v: u32, a: f32) -> Self {
        Self { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8, a }
    }
    pub const NONE: Col = Col { r: 0, g: 0, b: 0, a: 0.0 };

    /// Parses `#RGB`, `#RRGGBB` and `#RRGGBBAA`.
    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().strip_prefix('#')?;
        if !h.is_ascii() {
            return None;
        }
        let p = |a: usize, b: usize| u8::from_str_radix(&h[a..b], 16).ok();
        match h.len() {
            3 => {
                let d = |i: usize| p(i, i + 1).map(|v| v * 17);
                Some(Self { r: d(0)?, g: d(1)?, b: d(2)?, a: 1.0 })
            }
            6 => Some(Self { r: p(0, 2)?, g: p(2, 4)?, b: p(4, 6)?, a: 1.0 }),
            8 => Some(Self { r: p(0, 2)?, g: p(2, 4)?, b: p(4, 6)?, a: p(6, 8)? as f32 / 255.0 }),
            _ => None,
        }
    }
    pub fn hex(self) -> String {
        if self.a >= 0.998 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            let a = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, a)
        }
    }
    /// Multiplies the alpha.
    pub fn fade(self, a: f32) -> Self {
        Self { a: (self.a * a).clamp(0.0, 1.0), ..self }
    }
    pub fn mix(self, o: Col, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Self { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: self.a + (o.a - self.a) * t }
    }
    pub fn luma(self) -> f32 {
        (0.2126 * self.r as f32 + 0.7152 * self.g as f32 + 0.0722 * self.b as f32) / 255.0
    }
    pub fn from_hsv(h: f32, s: f32, v: f32, a: f32) -> Self {
        let h = h.rem_euclid(1.0) * 6.0;
        let f = |n: f32| {
            let k = (n + h) % 6.0;
            v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        let q = |x: f32| (x * 255.0).round() as u8;
        Self { r: q(f(5.0)), g: q(f(3.0)), b: q(f(1.0)), a }
    }
    pub fn hsv(self) -> (f32, f32, f32) {
        let (r, g, b) = (self.r as f32 / 255.0, self.g as f32 / 255.0, self.b as f32 / 255.0);
        let mx = r.max(g).max(b);
        let d = mx - r.min(g).min(b);
        let h = if d <= 0.0 {
            0.0
        } else if mx == r {
            ((g - b) / d).rem_euclid(6.0) / 6.0
        } else if mx == g {
            ((b - r) / d + 2.0) / 6.0
        } else {
            ((r - g) / d + 4.0) / 6.0
        };
        (h, if mx > 0.0 { d / mx } else { 0.0 }, mx)
    }
    fn sk(self, alpha: f32) -> Color {
        Color::from_rgba(
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            (self.a * alpha).clamp(0.0, 1.0),
        )
        .unwrap_or(Color::TRANSPARENT)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// What `y` refers to when drawing text. `Top`, `Middle` and `Bottom` use the
/// capital letters, so labels line up optically whatever the font.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug)]
pub struct Ts {
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    /// Letter spacing in em.
    pub spacing: f32,
    pub line_height: f32,
    pub max_w: Option<f32>,
    pub max_lines: usize,
    pub align: Align,
    pub valign: VAlign,
}

impl Ts {
    pub fn new(family: &str, size: f32) -> Self {
        Self {
            family: family.into(),
            size,
            weight: 400,
            italic: false,
            spacing: 0.0,
            line_height: 1.4,
            max_w: None,
            max_lines: 1,
            align: Align::Left,
            valign: VAlign::Top,
        }
    }
    pub fn w(mut self, w: u16) -> Self {
        self.weight = w;
        self
    }
    pub fn max(mut self, w: f32) -> Self {
        self.max_w = Some(w.max(1.0));
        self
    }
    pub fn lines(mut self, n: usize) -> Self {
        self.max_lines = n;
        self
    }
    pub fn center(mut self) -> Self {
        self.align = Align::Center;
        self
    }
    pub fn right(mut self) -> Self {
        self.align = Align::Right;
        self
    }
    pub fn mid(mut self) -> Self {
        self.valign = VAlign::Middle;
        self
    }
    pub fn track(mut self, em: f32) -> Self {
        self.spacing = em;
        self
    }
}

struct Line {
    w: f32,
    y: f32,
    glyphs: Vec<LayoutGlyph>,
}

/// Shaped text in physical pixels. `lines[0].y` is 0 on the first baseline.
pub struct Layout {
    lines: Vec<Line>,
    pub w: f32,
    pub h: f32,
    pub cap: f32,
}

#[derive(Hash, PartialEq, Eq, Clone)]
struct Key {
    text: String,
    family: String,
    size: u32,
    weight: u16,
    italic: bool,
    spacing: i32,
    max_w: u32,
    lines: usize,
    lh: u32,
}

/// Fonts plus every cache that outlives a frame.
pub struct Gfx {
    pub fs: FontSystem,
    swash: SwashCache,
    layouts: HashMap<Key, (Rc<Layout>, u32)>,
    paths: HashMap<String, Option<Rc<Path>>>,
    frame: u32,
    families: Vec<String>,
}

impl Gfx {
    /// `fonts` are extra font files' bytes. `system` also loads installed fonts.
    pub fn new(fonts: Vec<Vec<u8>>, system: bool) -> Self {
        let mut db = fontdb::Database::new();
        for f in fonts {
            db.load_font_data(f);
        }
        if system {
            db.load_system_fonts();
        }
        db.set_sans_serif_family("Geist");
        db.set_monospace_family("Geist Mono");
        db.set_serif_family("Newsreader");
        let mut families: Vec<String> = db
            .faces()
            .filter_map(|f| f.families.first().map(|n| n.0.clone()))
            .filter(|n| !n.starts_with('.') && !n.starts_with('@'))
            .collect();
        families.sort_by_key(|a| a.to_lowercase());
        families.dedup();
        Self {
            fs: FontSystem::new_with_locale_and_db("en-US".into(), db),
            swash: SwashCache::new(),
            layouts: HashMap::new(),
            paths: HashMap::new(),
            frame: 0,
            families,
        }
    }

    pub fn families(&self) -> &[String] {
        &self.families
    }

    pub fn add_font(&mut self, data: Vec<u8>) {
        self.fs.db_mut().load_font_data(data);
        let mut f: Vec<String> = self
            .fs
            .db_mut()
            .faces()
            .filter_map(|f| f.families.first().map(|n| n.0.clone()))
            .filter(|n| !n.starts_with('.') && !n.starts_with('@'))
            .collect();
        f.sort_by_key(|a| a.to_lowercase());
        f.dedup();
        self.families = f;
        self.layouts.clear();
    }

    /// Call once per presented frame; drops layouts nobody used for a while.
    pub fn end_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if self.frame % 600 == 0 {
            let now = self.frame;
            self.layouts.retain(|_, v| now.wrapping_sub(v.1) < 900);
            if self.paths.len() > 600 {
                self.paths.clear();
            }
        }
        if self.swash.image_cache.len() > 6000 {
            self.swash.image_cache.clear();
        }
        if self.swash.outline_command_cache.len() > 2000 {
            self.swash.outline_command_cache.clear();
        }
    }

    pub fn layout(&mut self, text: &str, ts: &Ts, s: f32) -> Rc<Layout> {
        let key = Key {
            text: text.into(),
            family: ts.family.clone(),
            size: (ts.size * s).to_bits(),
            weight: ts.weight,
            italic: ts.italic,
            spacing: (ts.spacing * 1000.0) as i32,
            max_w: ts.max_w.map_or(0, |w| (w * s).to_bits()),
            lines: ts.max_lines,
            lh: ts.line_height.to_bits(),
        };
        let now = self.frame;
        if let Some(v) = self.layouts.get_mut(&key) {
            v.1 = now;
            return v.0.clone();
        }
        let px = (ts.size * s).max(1.0);
        let mut attrs = Attrs::new()
            .family(Family::Name(&ts.family))
            .weight(Weight(ts.weight))
            .style(if ts.italic { Style::Italic } else { Style::Normal })
            .cache_key_flags(CacheKeyFlags::DISABLE_HINTING);
        if ts.spacing != 0.0 {
            attrs.letter_spacing_opt = Some(LetterSpacing(ts.spacing));
        }
        let mut b = Buffer::new(&mut self.fs, Metrics::new(px, px * ts.line_height));
        b.set_wrap(if ts.max_lines > 1 { Wrap::WordOrGlyph } else { Wrap::None });
        b.set_size(ts.max_w.map(|w| w * s), None);
        if ts.max_w.is_some() {
            b.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(ts.max_lines.max(1))));
        }
        b.set_text(text, &attrs, Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fs, false);
        let mut lines = Vec::new();
        let mut base = None;
        let mut w = 0f32;
        for r in b.layout_runs() {
            if ts.max_w.is_some() && lines.len() >= ts.max_lines.max(1) {
                break;
            }
            let y0 = *base.get_or_insert(r.line_y);
            // The trailing letter space would push centred text off centre.
            let lw = (r.line_w - if r.glyphs.is_empty() { 0.0 } else { ts.spacing * px }).max(0.0);
            w = w.max(lw);
            // A wrapped line can begin with the space it broke at.
            let lead = r.glyphs.iter().take_while(|g| r.text[g.start..g.end].trim().is_empty()).count();
            let mut glyphs = r.glyphs[if lines.is_empty() { 0 } else { lead }..].to_vec();
            let shift = if lines.is_empty() { 0.0 } else { glyphs.first().map_or(0.0, |g| g.x) };
            glyphs.iter_mut().for_each(|g| g.x -= shift);
            lines.push(Line { w: lw - shift, y: r.line_y - y0, glyphs });
        }
        let id = self.fs.db_mut().query(&fontdb::Query {
            families: &[Family::Name(&ts.family), Family::Name("Geist"), Family::SansSerif],
            weight: Weight(ts.weight),
            ..Default::default()
        });
        let cap = id
            .and_then(|id| self.fs.get_font(id, Weight(ts.weight)))
            .map(|f| {
                let m = f.metrics();
                m.cap_height.filter(|c| *c > 0.0).unwrap_or(m.ascent * 0.72) / m.units_per_em as f32
            })
            .unwrap_or(0.7)
            * px;
        let h = lines.last().map_or(0.0, |l| l.y) + cap;
        let l = Rc::new(Layout { lines, w, h, cap });
        self.layouts.insert(key, (l.clone(), now));
        l
    }

    /// Width and height in logical units.
    pub fn measure(&mut self, text: &str, ts: &Ts) -> (f32, f32) {
        // Shape at 2x so rounding does not leak into layout.
        let l = self.layout(text, ts, 2.0);
        (l.w / 2.0, l.h / 2.0)
    }

    pub fn path(&mut self, d: &str) -> Option<Rc<Path>> {
        if let Some(p) = self.paths.get(d) {
            return p.clone();
        }
        let p = kurbo::BezPath::from_svg(d).ok().and_then(|b| {
            let mut pb = PathBuilder::new();
            for e in b.elements() {
                use kurbo::PathEl::*;
                match e {
                    MoveTo(p) => pb.move_to(p.x as f32, p.y as f32),
                    LineTo(p) => pb.line_to(p.x as f32, p.y as f32),
                    QuadTo(a, p) => pb.quad_to(a.x as f32, a.y as f32, p.x as f32, p.y as f32),
                    CurveTo(a, c, p) => pb.cubic_to(
                        a.x as f32, a.y as f32, c.x as f32, c.y as f32, p.x as f32, p.y as f32,
                    ),
                    ClosePath => pb.close(),
                }
            }
            pb.finish().map(Rc::new)
        });
        self.paths.insert(d.to_string(), p.clone());
        p
    }
}

/// A small blurred picture of whatever is behind a window.
pub struct Backdrop {
    pub pm: Pixmap,
    /// Physical screen pixels per backdrop pixel.
    pub k: f32,
    /// Screen position of the backdrop's top left corner.
    pub origin: (f32, f32),
}

impl Backdrop {
    /// Shrinks and blurs `src`, which covers `size` physical pixels at `origin`.
    pub fn new(src: PixmapRef, origin: (f32, f32), size: (f32, f32), radius: f32) -> Option<Self> {
        let k = 8.0f32;
        let (w, h) = ((size.0 / k).ceil().max(4.0) as u32, (size.1 / k).ceil().max(4.0) as u32);
        let mut pm = shrink(src, w, h)?;
        blur_rgba(&mut pm, (radius / k).round().max(1.0) as usize);
        Some(Self { pm, k, origin })
    }
}

/// Area-average resize for shrinking, bilinear for growing.
pub fn shrink(src: PixmapRef, w: u32, h: u32) -> Option<Pixmap> {
    let mut out = Pixmap::new(w, h)?;
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let d = src.data();
    let o = out.data_mut();
    let (fx, fy) = (sw as f32 / w as f32, sh as f32 / h as f32);
    if fx <= 1.0 && fy <= 1.0 {
        out.draw_pixmap(
            0, 0, src,
            &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() },
            Transform::from_scale(1.0 / fx, 1.0 / fy), None,
        );
        return Some(out);
    }
    for y in 0..h as usize {
        let y0 = (y as f32 * fy) as usize;
        let y1 = (((y + 1) as f32 * fy).ceil() as usize).clamp(y0 + 1, sh.max(y0 + 1)).min(sh);
        let sy = ((y1 - y0.min(y1)) / 4).max(1);
        for x in 0..w as usize {
            let x0 = (x as f32 * fx) as usize;
            let x1 = (((x + 1) as f32 * fx).ceil() as usize).max(x0 + 1).min(sw);
            let sx = ((x1 - x0.min(x1)) / 4).max(1);
            let (mut a, mut n) = ([0u32; 4], 0u32);
            let mut yy = y0;
            while yy < y1 {
                let mut xx = x0;
                while xx < x1 {
                    let i = (yy * sw + xx) * 4;
                    for c in 0..4 {
                        a[c] += d[i + c] as u32;
                    }
                    n += 1;
                    xx += sx;
                }
                yy += sy;
            }
            let i = (y * w as usize + x) * 4;
            for c in 0..4 {
                o[i + c] = (a[c] / n.max(1)) as u8;
            }
        }
    }
    Some(out)
}

fn box_pass(src: &[u8], dst: &mut [u8], n: usize, step: usize, r: usize) {
    // One line of `n` samples `step` bytes apart, edge clamped.
    let at = |i: isize| src[(i.clamp(0, n as isize - 1) as usize) * step] as u32;
    let win = (2 * r + 1) as u32;
    let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
    for i in 0..n {
        dst[i * step] = ((sum + win / 2) / win) as u8;
        sum = sum + at(i as isize + r as isize + 1) - at(i as isize - r as isize);
    }
}

fn blur_planes(d: &mut Vec<u8>, w: usize, h: usize, ch: usize, r: usize) {
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut t = vec![0u8; d.len()];
    for _ in 0..3 {
        for y in 0..h {
            for c in 0..ch {
                let o = y * w * ch + c;
                box_pass(&d[o..], &mut t[o..], w, ch, r);
            }
        }
        for x in 0..w * ch {
            box_pass(&t[x..], &mut d[x..], h, w * ch, r);
        }
    }
}

pub fn blur_rgba(pm: &mut Pixmap, r: usize) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let mut v = pm.data().to_vec();
    blur_planes(&mut v, w, h, 4, r);
    pm.data_mut().copy_from_slice(&v);
}

pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let mut p = PathBuilder::new();
    if r < 0.01 {
        p.push_rect(tiny_skia::Rect::from_xywh(x, y, w, h)?);
        return p.finish();
    }
    let k = r * 0.552_284_8;
    let (x2, y2) = (x + w, y + h);
    p.move_to(x + r, y);
    p.line_to(x2 - r, y);
    p.cubic_to(x2 - r + k, y, x2, y + r - k, x2, y + r);
    p.line_to(x2, y2 - r);
    p.cubic_to(x2, y2 - r + k, x2 - r + k, y2, x2 - r, y2);
    p.line_to(x + r, y2);
    p.cubic_to(x + r - k, y2, x, y2 - r + k, x, y2 - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish()
}

fn arc_path(cx: f32, cy: f32, r: f32, start: f32, sweep: f32) -> Option<Path> {
    let n = ((sweep.abs() / 45.0).ceil() as usize).max(1);
    let st = sweep.to_radians() / n as f32;
    let k = 4.0 / 3.0 * (st / 4.0).tan();
    let mut a = (start - 90.0).to_radians();
    let mut p = PathBuilder::new();
    p.move_to(cx + r * a.cos(), cy + r * a.sin());
    for _ in 0..n {
        let b = a + st;
        let (ca, sa, cb, sb) = (a.cos(), a.sin(), b.cos(), b.sin());
        p.cubic_to(
            cx + r * (ca - k * sa), cy + r * (sa + k * ca),
            cx + r * (cb + k * sb), cy + r * (sb - k * cb),
            cx + r * cb, cy + r * sb,
        );
        a = b;
    }
    p.finish()
}

/// Draws in logical units onto a physical pixmap.
pub struct Painter<'a> {
    pub pm: PixmapMut<'a>,
    pub g: &'a mut Gfx,
    /// Physical pixels per logical unit.
    pub s: f32,
    pub tx: f32,
    pub ty: f32,
    pub alpha: f32,
    pub backdrop: Option<&'a Backdrop>,
    /// Screen position of this canvas, for lining the backdrop up.
    pub screen: (f32, f32),
}

impl<'a> Painter<'a> {
    pub fn new(pm: &'a mut Pixmap, g: &'a mut Gfx, s: f32) -> Self {
        Self { pm: pm.as_mut(), g, s, tx: 0.0, ty: 0.0, alpha: 1.0, backdrop: None, screen: (0.0, 0.0) }
    }
    pub fn with_backdrop(mut self, b: Option<&'a Backdrop>, screen: (f32, f32)) -> Self {
        self.backdrop = b;
        self.screen = screen;
        self
    }
    fn px(&self, x: f32) -> f32 {
        x * self.s + self.tx
    }
    fn py(&self, y: f32) -> f32 {
        y * self.s + self.ty
    }
    fn paint(&self, c: Col) -> Paint<'static> {
        Paint { shader: Shader::SolidColor(c.sk(self.alpha)), anti_alias: true, ..Default::default() }
    }

    /// Runs `f` on a separate surface and composites the result.
    pub fn layer(&mut self, r: (f32, f32, f32, f32), alpha: f32, f: impl FnOnce(&mut Painter)) {
        self.layer_t(r, alpha, None, f)
    }

    /// Like [`layer`](Self::layer), then turns the result by `deg` around `pivot`.
    pub fn rotated(&mut self, r: (f32, f32, f32, f32), pivot: (f32, f32), deg: f32, f: impl FnOnce(&mut Painter)) {
        let p = (self.px(pivot.0), self.py(pivot.1));
        self.layer_t(r, 1.0, Some(Transform::from_rotate_at(deg, p.0, p.1)), f)
    }

    fn layer_t(&mut self, r: (f32, f32, f32, f32), alpha: f32, t: Option<Transform>, f: impl FnOnce(&mut Painter)) {
        let (mut x0, mut y0) = (self.px(r.0).floor(), self.py(r.1).floor());
        let (mut x1, mut y1) = (self.px(r.0 + r.2).ceil(), self.py(r.1 + r.3).ceil());
        if t.is_none() {
            x0 = x0.max(0.0);
            y0 = y0.max(0.0);
            x1 = x1.min(self.pm.width() as f32);
            y1 = y1.min(self.pm.height() as f32);
        }
        if x1 <= x0 || y1 <= y0 || alpha <= 0.0 || x1 - x0 > 8000.0 || y1 - y0 > 8000.0 {
            return;
        }
        let Some(mut pm) = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else { return };
        {
            let mut p = Painter {
                pm: pm.as_mut(),
                g: self.g,
                s: self.s,
                tx: self.tx - x0,
                ty: self.ty - y0,
                alpha: 1.0,
                backdrop: self.backdrop,
                screen: (self.screen.0 + x0, self.screen.1 + y0),
            };
            f(&mut p);
        }
        let q = if t.is_some() { FilterQuality::Bilinear } else { FilterQuality::Nearest };
        let paint = PixmapPaint { opacity: (alpha * self.alpha).clamp(0.0, 1.0), blend_mode: BlendMode::SourceOver, quality: q };
        self.pm.draw_pixmap(x0 as i32, y0 as i32, pm.as_ref(), &paint, t.unwrap_or_default(), None);
    }

    pub fn fill_path(&mut self, p: &Path, c: Col) {
        if c.a * self.alpha > 0.001 {
            let paint = self.paint(c);
            self.pm.fill_path(p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Col) {
        if let Some(p) = rrect(self.px(x), self.py(y), w * self.s, h * self.s, r * self.s) {
            self.fill_path(&p, c);
        }
    }

    /// Linear gradient, `angle` in degrees, 0 is top to bottom, 90 left to right.
    pub fn rect_grad(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c1: Col, c2: Col, angle: f32) {
        let Some(p) = rrect(self.px(x), self.py(y), w * self.s, h * self.s, r * self.s) else { return };
        let (cx, cy) = (self.px(x + w / 2.0), self.py(y + h / 2.0));
        let a = angle.to_radians();
        let (dx, dy) = (a.sin(), a.cos());
        let l = ((w * self.s * dx).abs() + (h * self.s * dy).abs()) / 2.0;
        if let Some(sh) = LinearGradient::new(
            Point::from_xy(cx - dx * l, cy - dy * l),
            Point::from_xy(cx + dx * l, cy + dy * l),
            vec![GradientStop::new(0.0, c1.sk(self.alpha)), GradientStop::new(1.0, c2.sk(self.alpha))],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let paint = Paint { shader: sh, anti_alias: true, ..Default::default() };
            self.pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Outline drawn inside the box; never thinner than one physical pixel.
    pub fn border(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Col) {
        let sw = (width * self.s).max(1.0);
        let (px, py) = (self.px(x) + sw / 2.0, self.py(y) + sw / 2.0);
        if let Some(p) = rrect(px, py, w * self.s - sw, h * self.s - sw, r * self.s - sw / 2.0) {
            self.stroke_raw(&p, sw, c, false);
        }
    }

    fn stroke_raw(&mut self, p: &Path, w: f32, c: Col, round: bool) {
        if c.a * self.alpha <= 0.001 {
            return;
        }
        let paint = self.paint(c);
        let st = Stroke {
            width: w,
            line_cap: if round { LineCap::Round } else { LineCap::Butt },
            line_join: if round { LineJoin::Round } else { LineJoin::Miter },
            ..Default::default()
        };
        self.pm.stroke_path(p, &paint, &st, Transform::identity(), None);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Col) {
        if let Some(p) = PathBuilder::from_circle(self.px(cx), self.py(cy), (r * self.s).max(0.05)) {
            self.fill_path(&p, c);
        }
    }

    /// `start` and `sweep` in degrees, clockwise, 0 at twelve o'clock.
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, w: f32, c: Col, round: bool) {
        if sweep.abs() < 0.05 || r <= 0.0 {
            return;
        }
        if sweep.abs() >= 359.95 {
            if let Some(p) = PathBuilder::from_circle(self.px(cx), self.py(cy), r * self.s) {
                self.stroke_raw(&p, w * self.s, c, false);
            }
            return;
        }
        if let Some(p) = arc_path(self.px(cx), self.py(cy), r * self.s, start, sweep) {
            self.stroke_raw(&p, w * self.s, c, round);
        }
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, w: f32, c: Col, round: bool) {
        let mut p = PathBuilder::new();
        p.move_to(self.px(x1), self.py(y1));
        p.line_to(self.px(x2), self.py(y2));
        if let Some(p) = p.finish() {
            self.stroke_raw(&p, w * self.s, c, round);
        }
    }

    /// Open smooth curve through points, filled down to `base` when given.
    pub fn curve(&mut self, pts: &[(f32, f32)], w: f32, c: Col, fill: Option<(f32, Col)>) {
        if pts.len() < 2 {
            return;
        }
        let q: Vec<(f32, f32)> = pts.iter().map(|p| (self.px(p.0), self.py(p.1))).collect();
        let build = |close: Option<f32>| {
            let mut p = PathBuilder::new();
            p.move_to(q[0].0, q[0].1);
            for i in 0..q.len() - 1 {
                let p0 = q[i.saturating_sub(1)];
                let (p1, p2) = (q[i], q[i + 1]);
                let p3 = q[(i + 2).min(q.len() - 1)];
                p.cubic_to(
                    p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0,
                    p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0,
                    p2.0, p2.1,
                );
            }
            if let Some(b) = close {
                p.line_to(q[q.len() - 1].0, b);
                p.line_to(q[0].0, b);
                p.close();
            }
            p.finish()
        };
        if let Some((b, fc)) = fill {
            if let Some(p) = build(Some(self.py(b))) {
                self.fill_path(&p, fc);
            }
        }
        if w > 0.0 {
            if let Some(p) = build(None) {
                self.stroke_raw(&p, w * self.s, c, true);
            }
        }
    }

    /// SVG path data placed at `x, y`, scaled by `k`. Fills, strokes or both.
    pub fn svg(&mut self, d: &str, x: f32, y: f32, k: f32, fill: Option<Col>, stroke: Option<(f32, Col)>) {
        let Some(p) = self.g.path(d) else { return };
        let t = Transform::from_row(k * self.s, 0.0, 0.0, k * self.s, self.px(x), self.py(y));
        let Some(p) = (*p).clone().transform(t) else { return };
        if let Some(c) = fill {
            self.fill_path(&p, c);
        }
        if let Some((w, c)) = stroke {
            self.stroke_raw(&p, w * self.s, c, true);
        }
    }

    pub fn icon(&mut self, name: &str, x: f32, y: f32, size: f32, c: Col) {
        self.icon_w(name, x, y, size, 1.5, c)
    }

    pub fn icon_w(&mut self, name: &str, x: f32, y: f32, size: f32, stroke: f32, c: Col) {
        if name == "star" {
            let k = size / icons::STAR_W;
            self.svg(icons::STAR, x, y + (size - icons::STAR_H * k) / 2.0, k, Some(c), None);
            return;
        }
        if let Ok(i) = icons::ICONS.binary_search_by(|e| e.0.cmp(name)) {
            self.svg(icons::ICONS[i].1, x, y, size / 24.0, None, Some((stroke, c)));
        }
    }

    /// Filled variant for transport controls, which read better solid.
    pub fn icon_solid(&mut self, name: &str, x: f32, y: f32, size: f32, c: Col) {
        if let Ok(i) = icons::ICONS.binary_search_by(|e| e.0.cmp(name)) {
            self.svg(icons::ICONS[i].1, x, y, size / 24.0, Some(c), Some((1.5, c)));
        }
    }

    /// Picture cropped to cover the box.
    pub fn image(&mut self, src: PixmapRef, x: f32, y: f32, w: f32, h: f32, r: f32, opacity: f32) {
        let (sw, sh) = (src.width() as f32, src.height() as f32);
        let k = (w * self.s / sw).max(h * self.s / sh);
        let (dx, dy) = (self.px(x) + (w * self.s - sw * k) / 2.0, self.py(y) + (h * self.s - sh * k) / 2.0);
        let Some(p) = rrect(self.px(x), self.py(y), w * self.s, h * self.s, r * self.s) else { return };
        // Sampling a much larger picture directly would alias.
        let small = if k < 0.6 { shrink(src, (sw * k).ceil().max(1.0) as u32, (sh * k).ceil().max(1.0) as u32) } else { None };
        let (src, k) = match &small {
            Some(m) => (m.as_ref(), 1.0),
            None => (src, k),
        };
        let paint = Paint {
            shader: Pattern::new(
                src, SpreadMode::Pad, FilterQuality::Bilinear, (opacity * self.alpha).clamp(0.0, 1.0),
                Transform::from_row(k, 0.0, 0.0, k, dx, dy),
            ),
            anti_alias: true,
            ..Default::default()
        };
        self.pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
    }

    /// Neutral drop shadow for floating things.
    pub fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, blur: f32, c: Col) {
        let q = 4.0; // drawn at quarter size, nobody can tell once blurred
        let pad = blur * 1.6;
        let (bx, by) = (self.px(x - pad).floor(), self.py(y - pad).floor());
        let (mw, mh) = (((w + 2.0 * pad) * self.s / q).ceil() as u32 + 1, ((h + 2.0 * pad) * self.s / q).ceil() as u32 + 1);
        let Some(mut m) = Pixmap::new(mw, mh) else { return };
        if let Some(p) = rrect((self.px(x) - bx) / q, (self.py(y) - by) / q, w * self.s / q, h * self.s / q, r * self.s / q) {
            let paint = self.paint(c);
            m.as_mut().fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
        blur_rgba(&mut m, (blur * self.s / q / 2.6).round().max(1.0) as usize);
        self.pm.draw_pixmap(
            0, 0, m.as_ref(),
            &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() },
            Transform::from_row(q, 0.0, 0.0, q, bx, by), None,
        );
    }

    /// Frosted glass: the blurred backdrop, a tint, and a lit top edge.
    pub fn glass(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, tint: Col, edge: Col) {
        let Some(p) = rrect(self.px(x), self.py(y), w * self.s, h * self.s, r * self.s) else { return };
        if let Some(b) = self.backdrop {
            let paint = Paint {
                shader: Pattern::new(
                    b.pm.as_ref(), SpreadMode::Pad, FilterQuality::Bilinear, self.alpha,
                    Transform::from_row(b.k, 0.0, 0.0, b.k, b.origin.0 - self.screen.0, b.origin.1 - self.screen.1),
                ),
                anti_alias: true,
                ..Default::default()
            };
            self.pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
        self.fill_path(&p, tint);
        self.edge(x, y, w, h, r, edge);
    }

    /// Glass tinted with the logo's own gradient, black at the top left to slate.
    pub fn glass_logo(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, tint: Col, edge: Col) {
        self.glass(x, y, w, h, r, Col::NONE, Col::NONE);
        let a = tint.mix(Col { r: 0, g: 0, b: 0, a: tint.a }, 0.35);
        let b = tint.mix(Col { r: 0x2D, g: 0x43, b: 0x5B, a: tint.a }, 0.62);
        self.rect_grad(x, y, w, h, r, a, b, 17.0);
        self.edge(x, y, w, h, r, edge);
    }

    /// Copies one part of another canvas of the same size, scaled. All in physical pixels:
    /// `to` is where it lands, and a point lands at `k` times itself plus `by`.
    pub fn part(&mut self, src: PixmapRef, to: (f32, f32, f32, f32), k: f32, by: (f32, f32), opacity: f32) {
        let Some(r) = tiny_skia::Rect::from_xywh(to.0, to.1, to.2, to.3) else { return };
        let paint = Paint {
            shader: Pattern::new(src, SpreadMode::Pad, FilterQuality::Bilinear, opacity * self.alpha, Transform::from_row(k, 0.0, 0.0, k, by.0, by.1)),
            anti_alias: false,
            ..Default::default()
        };
        self.pm.fill_rect(r, &paint, Transform::identity(), None);
    }

    /// One pixel outline that is brightest at the top, like a lit rim.
    pub fn edge(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Col) {
        if c.a <= 0.0 {
            return;
        }
        let sw = (1.0 * self.s).round().max(1.0);
        let (px, py) = (self.px(x), self.py(y));
        let Some(p) = rrect(px + sw / 2.0, py + sw / 2.0, w * self.s - sw, h * self.s - sw, (r * self.s - sw / 2.0).max(0.0)) else { return };
        let Some(sh) = LinearGradient::new(
            Point::from_xy(px, py),
            Point::from_xy(px, py + h * self.s),
            vec![
                GradientStop::new(0.0, c.sk(self.alpha)),
                GradientStop::new(0.35, c.fade(0.45).sk(self.alpha)),
                GradientStop::new(1.0, c.fade(0.3).sk(self.alpha)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else { return };
        let paint = Paint { shader: sh, anti_alias: true, ..Default::default() };
        self.pm.stroke_path(&p, &paint, &Stroke { width: sw, ..Default::default() }, Transform::identity(), None);
    }

    fn origin(&self, l: &Layout, x: f32, y: f32, ts: &Ts) -> (f32, f32) {
        let by = match ts.valign {
            VAlign::Top => self.py(y) + l.cap,
            VAlign::Middle => self.py(y) + l.cap - l.h / 2.0,
            VAlign::Bottom => self.py(y) - (l.h - l.cap),
        };
        // A whole-pixel baseline keeps small text sharp.
        (self.px(x), if l.cap < 40.0 { by.round() } else { by })
    }

    fn line_x(l: &Line, x: f32, a: Align) -> f32 {
        match a {
            Align::Left => x,
            Align::Center => x - l.w / 2.0,
            Align::Right => x - l.w,
        }
    }

    /// Draws text and returns its logical size.
    pub fn text(&mut self, text: &str, x: f32, y: f32, ts: &Ts, c: Col) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let l = self.g.layout(text, ts, self.s);
        let (ox, oy) = self.origin(&l, x, y, ts);
        for ln in &l.lines {
            let lx = Self::line_x(ln, ox, ts.align);
            for gl in &ln.glyphs {
                let ph = gl.physical((lx, oy + ln.y), 1.0);
                if let Some(img) = self.g.swash.get_image(&mut self.g.fs, ph.cache_key) {
                    blit(&mut self.pm, img, ph.x + img.placement.left, ph.y - img.placement.top, c, self.alpha);
                }
            }
        }
        (l.w / self.s, l.h / self.s)
    }

    /// Soft light behind text. `radius` is logical, `strength` 0 to 1.
    pub fn glow(&mut self, text: &str, x: f32, y: f32, ts: &Ts, c: Col, radius: f32, strength: f32) {
        if text.is_empty() || strength <= 0.0 || radius <= 0.0 {
            return;
        }
        let l = self.g.layout(text, ts, self.s);
        let (ox, oy) = self.origin(&l, x, y, ts);
        let q = if radius * self.s > 6.0 { 4.0f32 } else { 2.0 };
        let pad = radius * self.s * 2.2 + 4.0;
        let left = match ts.align {
            Align::Left => ox,
            Align::Center => ox - l.w / 2.0,
            Align::Right => ox - l.w,
        };
        let (bx, by) = ((left - pad).floor(), (oy - l.cap - pad).floor());
        let (w, h) = (((l.w + 2.0 * pad) / q).ceil() as usize + 1, ((l.h + l.cap * 0.4 + 2.0 * pad) / q).ceil() as usize + 1);
        if w * h > 4_000_000 {
            return;
        }
        let mut acc = vec![0u16; w * h];
        for ln in &l.lines {
            let lx = Self::line_x(ln, ox, ts.align);
            for gl in &ln.glyphs {
                let ph = gl.physical((lx, oy + ln.y), 1.0);
                let Some(img) = self.g.swash.get_image(&mut self.g.fs, ph.cache_key) else { continue };
                let (gx, gy) = (ph.x + img.placement.left, ph.y - img.placement.top);
                let (iw, ih) = (img.placement.width as usize, img.placement.height as usize);
                let bpp = if img.content == SwashContent::Mask { 1 } else { 4 };
                for yy in 0..ih {
                    let my = ((gy as f32 + yy as f32 - by) / q) as isize;
                    if my < 0 || my as usize >= h {
                        continue;
                    }
                    for xx in 0..iw {
                        let v = img.data[(yy * iw + xx) * bpp + bpp - 1];
                        if v > 0 {
                            let mx = ((gx as f32 + xx as f32 - bx) / q) as isize;
                            if mx >= 0 && (mx as usize) < w {
                                acc[my as usize * w + mx as usize] += v as u16;
                            }
                        }
                    }
                }
            }
        }
        let div = (q * q) as u16;
        let mk = || acc.iter().map(|v| (*v / div).min(255) as u8).collect::<Vec<u8>>();
        let mut wide = mk();
        let mut tight = mk();
        blur_planes(&mut wide, w, h, 1, (radius * self.s / q / 1.6).round().max(1.0) as usize);
        blur_planes(&mut tight, w, h, 1, (radius * self.s / q / 5.0).round().max(1.0) as usize);
        let Some(mut m) = Pixmap::new(w as u32, h as u32) else { return };
        for (i, px) in m.data_mut().chunks_exact_mut(4).enumerate() {
            let v = (wide[i] as f32 * 4.2 + tight[i] as f32 * 1.6) / 255.0 * strength * c.a * self.alpha;
            let a = 1.0 - (-v).exp();
            px[0] = (c.r as f32 * a) as u8;
            px[1] = (c.g as f32 * a) as u8;
            px[2] = (c.b as f32 * a) as u8;
            px[3] = (255.0 * a) as u8;
        }
        self.pm.draw_pixmap(
            0, 0, m.as_ref(),
            &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() },
            Transform::from_row(q, 0.0, 0.0, q, bx, by), None,
        );
    }

    /// Text as outlines: hollow letters, or letters filled in one go at any size.
    pub fn text_outline(&mut self, text: &str, x: f32, y: f32, ts: &Ts, width: f32, c: Col) -> (f32, f32) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let l = self.g.layout(text, ts, self.s);
        let (ox, oy) = self.origin(&l, x, y, ts);
        let mut pb = PathBuilder::new();
        for ln in &l.lines {
            let lx = Self::line_x(ln, ox, ts.align);
            for gl in &ln.glyphs {
                let ph = gl.physical((0.0, 0.0), 1.0);
                let (gx, gy) = (lx + gl.x + gl.font_size * gl.x_offset, oy + ln.y + gl.y - gl.font_size * gl.y_offset);
                let mut key = ph.cache_key;
                key.x_bin = cosmic_text::SubpixelBin::Zero;
                key.y_bin = cosmic_text::SubpixelBin::Zero;
                let Some(cmds) = self.g.swash.get_outline_commands(&mut self.g.fs, key) else { continue };
                use cosmic_text::Command::*;
                let p = |x: f32, y: f32| (gx + x, gy - y);
                for cmd in cmds {
                    match cmd {
                        MoveTo(a) => { let a = p(a.x, a.y); pb.move_to(a.0, a.1) }
                        LineTo(a) => { let a = p(a.x, a.y); pb.line_to(a.0, a.1) }
                        QuadTo(a, b) => { let (a, b) = (p(a.x, a.y), p(b.x, b.y)); pb.quad_to(a.0, a.1, b.0, b.1) }
                        CurveTo(a, b, d) => { let (a, b, d) = (p(a.x, a.y), p(b.x, b.y), p(d.x, d.y)); pb.cubic_to(a.0, a.1, b.0, b.1, d.0, d.1) }
                        Close => pb.close(),
                    }
                }
            }
        }
        if let Some(p) = pb.finish() {
            if width <= 0.0 {
                self.fill_path(&p, c);
            } else {
                self.stroke_raw(&p, width * self.s, c, true);
            }
        }
        (l.w / self.s, l.h / self.s)
    }
}

fn blit(pm: &mut PixmapMut, img: &cosmic_text::SwashImage, x: i32, y: i32, c: Col, alpha: f32) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let (iw, ih) = (img.placement.width as i32, img.placement.height as i32);
    let (x0, x1) = (x.max(0), (x + iw).min(w));
    let (y0, y1) = (y.max(0), (y + ih).min(h));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let a = ((c.a * alpha).clamp(0.0, 1.0) * 256.0) as u32;
    let d = pm.data_mut();
    let mask = img.content == SwashContent::Mask;
    for yy in y0..y1 {
        let mut i = ((yy * w + x0) * 4) as usize;
        let mut j = ((yy - y) * iw + (x0 - x)) as usize;
        for _ in x0..x1 {
            let (sr, sg, sb, sa);
            if mask {
                let m = img.data[j] as u32;
                if m == 0 {
                    i += 4;
                    j += 1;
                    continue;
                }
                sa = (m * a) >> 8;
                sr = c.r as u32 * sa / 255;
                sg = c.g as u32 * sa / 255;
                sb = c.b as u32 * sa / 255;
            } else {
                let q = &img.data[j * 4..j * 4 + 4];
                let k = (q[3] as u32 * a) >> 8;
                sr = q[0] as u32 * k / 255;
                sg = q[1] as u32 * k / 255;
                sb = q[2] as u32 * k / 255;
                sa = k;
            }
            let inv = 255 - sa.min(255);
            d[i] = (sr + d[i] as u32 * inv / 255).min(255) as u8;
            d[i + 1] = (sg + d[i + 1] as u32 * inv / 255).min(255) as u8;
            d[i + 2] = (sb + d[i + 2] as u32 * inv / 255).min(255) as u8;
            d[i + 3] = (sa + d[i + 3] as u32 * inv / 255).min(255) as u8;
            i += 4;
            j += 1;
        }
    }
}

/// Decodes an image file's bytes into a premultiplied pixmap no larger than `max`.
pub fn decode(bytes: &[u8], max: u32) -> Option<Pixmap> {
    let rd = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut dec = rd.into_decoder().ok()?;
    let o = image::ImageDecoder::orientation(&mut dec).unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut im = image::DynamicImage::from_decoder(dec).ok()?;
    im.apply_orientation(o);
    if im.width() > max || im.height() > max {
        im = im.resize(max, max, image::imageops::FilterType::Triangle);
    }
    from_image(im)
}

pub fn from_image(im: image::DynamicImage) -> Option<Pixmap> {
    let im = im.into_rgba8();
    let (w, h) = im.dimensions();
    let mut v = im.into_raw();
    for p in v.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            p[0] = (p[0] as u32 * a / 255) as u8;
            p[1] = (p[1] as u32 * a / 255) as u8;
            p[2] = (p[2] as u32 * a / 255) as u8;
        }
    }
    Pixmap::from_vec(v, tiny_skia::IntSize::from_wh(w, h)?)
}
