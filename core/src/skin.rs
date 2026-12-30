//! Loads and draws skins. A skin is a folder with a `skin.toml`; see docs/MAKING-SKINS.md.

use crate::data::{self, Data, BANDS};
use crate::expr::{self, Env, Expr, Part, Val};
use crate::gfx::{self, Align, Col, Painter, Ts, VAlign};
use chrono::{Datelike, Timelike};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use tiny_skia::Pixmap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptVal {
    B(bool),
    N(f64),
    S(String),
}

impl OptVal {
    pub fn val(&self) -> Val {
        match self {
            OptVal::B(b) => Val::N(*b as u8 as f64),
            OptVal::N(n) => Val::N(*n),
            OptVal::S(s) => Val::S(s.clone()),
        }
    }
}

pub type Opts = BTreeMap<String, OptVal>;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptKind {
    Color,
    Font,
    Toggle,
    Number,
    Text,
    Choice,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OptDef {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: OptKind,
    pub default: OptVal,
    #[serde(default)]
    pub min: f64,
    #[serde(default = "one")]
    pub max: f64,
    #[serde(default)]
    pub step: f64,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub choices: Vec<String>,
}

fn one() -> f64 {
    1.0
}

#[derive(Deserialize)]
struct Meta {
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    about: String,
    #[serde(default)]
    group: String,
    width: toml::Value,
    height: toml::Value,
    #[serde(default)]
    fps: Option<toml::Value>,
    #[serde(default)]
    scroll: String,
}

#[derive(Deserialize)]
struct File {
    skin: Meta,
    #[serde(default)]
    option: Vec<OptDef>,
    #[serde(default)]
    layer: Vec<toml::Table>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Text,
    Rect,
    Circle,
    Arc,
    Line,
    Ray,
    Bar,
    Image,
    Path,
    Icon,
    Lyrics,
    Spectrum,
    Graph,
    Glass,
    Hit,
}

#[derive(Clone, Debug)]
enum Prop {
    E(Expr),
    T(Vec<Part>),
    A(Vec<Expr>),
}

struct Layer {
    kind: Kind,
    id: Option<String>,
    p: HashMap<String, Prop>,
}

pub struct Skin {
    /// Folder name, used as the id.
    pub id: String,
    pub dir: PathBuf,
    pub name: String,
    pub author: String,
    pub about: String,
    pub group: String,
    pub options: Vec<OptDef>,
    pub scroll: String,
    pub errors: Vec<String>,
    width: Expr,
    height: Expr,
    fps: Expr,
    layers: Vec<Layer>,
    images: HashMap<String, Pixmap>,
    pub uses_audio: bool,
    pub uses_glass: bool,
}

/// A clickable area, in skin units.
#[derive(Clone, Debug)]
pub struct Hit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: String,
}

impl Hit {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

const TEXT_KEYS: &[&str] = &[
    "text", "color", "fill", "fill2", "track", "stroke_color", "font", "align", "valign", "src", "name", "d",
    "glow_color", "action", "style", "dim", "edge", "empty", "source",
];

const NUM_KEYS: &[&str] = &[
    "x", "y", "w", "h", "x1", "y1", "x2", "y2", "cx", "cy", "r", "r1", "r2", "size", "weight", "spacing", "glow",
    "glow_size", "stroke", "opacity", "rotate", "pivot_x", "pivot_y", "radius", "angle", "start", "sweep", "width",
    "value", "scale", "show", "repeat", "lines", "line_height", "before", "after", "gap", "bars", "round", "italic",
    "fit", "min", "shade",
];

fn num_expr(v: &toml::Value, what: &str) -> Result<Expr, String> {
    match v {
        toml::Value::Integer(i) => Ok(Expr::Lit(Val::N(*i as f64))),
        toml::Value::Float(f) => Ok(Expr::Lit(Val::N(*f))),
        toml::Value::Boolean(b) => Ok(Expr::Lit(Val::N(*b as u8 as f64))),
        toml::Value::String(s) => expr::parse(s).map_err(|e| format!("{what}: {e}")),
        _ => Err(format!("{what}: expected a number or an expression")),
    }
}

impl Skin {
    pub fn load(dir: &Path) -> Result<Skin, String> {
        let text = std::fs::read_to_string(dir.join("skin.toml")).map_err(|e| format!("skin.toml: {e}"))?;
        let id = dir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut s = Self::parse(&id, &text)?;
        s.dir = dir.to_path_buf();
        // Pictures must live inside the skin's own folder.
        let mut want = vec![];
        for l in &s.layers {
            if let Some(Prop::T(p)) = l.p.get("src") {
                if let [Part::Lit(n)] = p.as_slice() {
                    if n != "cover" {
                        want.push(n.clone());
                    }
                }
            }
        }
        for n in want {
            let rel = Path::new(&n);
            let ok = rel.components().all(|c| matches!(c, std::path::Component::Normal(_)));
            match ok.then(|| std::fs::read(dir.join(rel)).ok()).flatten().and_then(|b| gfx::decode(&b, 2048)) {
                Some(pm) => {
                    s.images.insert(n, pm);
                }
                None => s.errors.push(format!("picture '{n}' could not be loaded")),
            }
        }
        Ok(s)
    }

    pub fn parse(id: &str, text: &str) -> Result<Skin, String> {
        let f: File = toml::from_str(text).map_err(|e| e.message().to_string())?;
        let mut errors = vec![];
        let mut layers = vec![];
        let mut names: Vec<String> = vec![];
        for (n, t) in f.layer.iter().enumerate() {
            let at = |m: String| format!("layer {}: {m}", n + 1);
            let kind = match t.get("type").and_then(|v| v.as_str()) {
                Some("text") => Kind::Text,
                Some("rect") => Kind::Rect,
                Some("circle") => Kind::Circle,
                Some("arc") => Kind::Arc,
                Some("line") => Kind::Line,
                Some("ray") => Kind::Ray,
                Some("bar") => Kind::Bar,
                Some("image") => Kind::Image,
                Some("path") => Kind::Path,
                Some("icon") => Kind::Icon,
                Some("lyrics") => Kind::Lyrics,
                Some("spectrum") => Kind::Spectrum,
                Some("graph") => Kind::Graph,
                Some("glass") => Kind::Glass,
                Some("hit") => Kind::Hit,
                o => {
                    errors.push(at(format!("unknown type '{}'", o.unwrap_or("none"))));
                    continue;
                }
            };
            let mut p = HashMap::new();
            let mut lid = None;
            for (k, v) in t {
                let r = match k.as_str() {
                    "type" => continue,
                    "id" => {
                        lid = v.as_str().map(String::from);
                        continue;
                    }
                    "clip" => match v.as_array() {
                        Some(a) if a.len() == 4 => {
                            a.iter().map(|v| num_expr(v, "clip")).collect::<Result<Vec<_>, _>>().map(Prop::A)
                        }
                        _ => Err("clip needs four values".into()),
                    },
                    k if TEXT_KEYS.contains(&k) => match v.as_str() {
                        Some(s) => match s.strip_prefix('=') {
                            Some(e) => expr::parse(e).map(Prop::E),
                            None => expr::template(s).map(Prop::T),
                        }
                        .map_err(|e| format!("{k}: {e}")),
                        None => Err(format!("{k}: expected text")),
                    },
                    k if NUM_KEYS.contains(&k) => num_expr(v, k).map(Prop::E),
                    k => Err(format!("unknown property '{k}'")),
                };
                match r {
                    Ok(pr) => {
                        p.insert(k.clone(), pr);
                    }
                    Err(e) => errors.push(at(e)),
                }
            }
            for pr in p.values() {
                let mut f = |s: &str| names.push(s.into());
                match pr {
                    Prop::E(e) => e.names(&mut f),
                    Prop::A(v) => v.iter().for_each(|e| e.names(&mut f)),
                    Prop::T(v) => v.iter().for_each(|q| {
                        if let Part::Ex(e) = q {
                            e.names(&mut f)
                        }
                    }),
                }
            }
            layers.push(Layer { kind, id: lid, p });
        }
        let audio = layers.iter().any(|l| l.kind == Kind::Spectrum) || names.iter().any(|n| matches!(n.as_str(), "band" | "level" | "bass"));
        let glass = layers.iter().any(|l| l.kind == Kind::Glass);
        Ok(Skin {
            id: id.into(),
            dir: PathBuf::new(),
            name: f.skin.name,
            author: f.skin.author,
            about: f.skin.about,
            group: f.skin.group,
            options: f.option,
            scroll: f.skin.scroll,
            errors,
            width: num_expr(&f.skin.width, "width")?,
            height: num_expr(&f.skin.height, "height")?,
            fps: match &f.skin.fps {
                Some(v) => num_expr(v, "fps")?,
                None => Expr::Lit(Val::N(1.0)),
            },
            layers,
            images: HashMap::new(),
            uses_audio: audio,
            uses_glass: glass,
        })
    }

    pub fn defaults(&self) -> Opts {
        self.options.iter().map(|o| (o.id.clone(), o.default.clone())).collect()
    }

    fn env<'a>(&'a self, d: &'a Data, o: &'a Opts, hover: f32) -> SkinEnv<'a> {
        SkinEnv { d, o, skin: self, vars: RefCell::new(HashMap::new()), w: 0.0, h: 0.0, hover }
    }

    pub fn size(&self, d: &Data, o: &Opts) -> (f32, f32) {
        let e = self.env(d, o, 0.0);
        let f = |x: &Expr| (x.eval(&e).num() as f32).clamp(8.0, 3000.0);
        (f(&self.width), f(&self.height))
    }

    pub fn fps(&self, d: &Data, o: &Opts) -> f32 {
        (self.fps.eval(&self.env(d, o, 0.0)).num() as f32).clamp(0.2, 60.0)
    }

    pub fn render(&self, p: &mut Painter, d: &Data, o: &Opts, hover: f32) -> Vec<Hit> {
        let mut env = self.env(d, o, hover);
        let (w, h) = self.size(d, o);
        env.w = w;
        env.h = h;
        let mut hits = vec![];
        for l in &self.layers {
            let n = match l.p.get("repeat") {
                Some(Prop::E(e)) => (e.eval(&env).num().max(0.0) as usize).min(1000),
                _ => 1,
            };
            for i in 0..n {
                env.vars.borrow_mut().insert("i".into(), Val::N(i as f64));
                let c = Ctx { l, e: &env };
                if let Some(Prop::E(e)) = l.p.get("show") {
                    if !e.eval(&env).truthy() {
                        continue;
                    }
                }
                // Fully faded controls are not clickable either.
                let op = c.num("opacity", 1.0);
                if op <= 0.004 {
                    continue;
                }
                let old = p.alpha;
                p.alpha *= op.min(1.0);
                let clip = match l.p.get("clip") {
                    Some(Prop::A(a)) => {
                        let v: Vec<f32> = a.iter().map(|x| x.eval(&env).num() as f32).collect();
                        Some((v[0], v[1], v[2].max(0.0), v[3].max(0.0)))
                    }
                    _ => None,
                };
                let mut rect = None;
                if let Some(r) = clip {
                    p.layer(r, 1.0, |p| rect = self.draw(p, &c));
                } else {
                    rect = self.draw(p, &c);
                }
                p.alpha = old;
                if let Some((x, y, rw, rh)) = rect {
                    let a = c.text("action", "");
                    if !a.is_empty() {
                        hits.push(Hit { x, y, w: rw, h: rh, action: a });
                    }
                    if let Some(id) = &l.id {
                        let mut v = env.vars.borrow_mut();
                        for (k, q) in [("x", x), ("y", y), ("w", rw), ("h", rh), ("x2", x + rw), ("y2", y + rh)] {
                            v.insert(format!("{id}.{k}"), Val::N(q as f64));
                        }
                    }
                }
            }
        }
        hits
    }

    fn draw(&self, p: &mut Painter, c: &Ctx) -> Option<(f32, f32, f32, f32)> {
        let rot = c.num("rotate", 0.0);
        if rot.abs() > 0.01 {
            // Turn around the middle of the box unless a pivot is given.
            let (x, y, w, h) = match c.l.kind {
                Kind::Circle | Kind::Arc => {
                    let r = c.num("r", 0.0) + c.num("width", 0.0);
                    (c.num("cx", 0.0) - r, c.num("cy", 0.0) - r, r * 2.0, r * 2.0)
                }
                _ => (c.num("x", 0.0), c.num("y", 0.0), c.num("w", c.e.w), c.num("h", c.e.h)),
            };
            let pv = (c.num("pivot_x", x + w / 2.0), c.num("pivot_y", y + h / 2.0));
            let mut out = None;
            // Room around the box keeps the turned edge antialiased.
            p.rotated((x - 2.0, y - 2.0, w + 4.0, h + 4.0), pv, rot, |p| out = self.draw_flat(p, c));
            return out;
        }
        self.draw_flat(p, c)
    }

    fn draw_flat(&self, p: &mut Painter, c: &Ctx) -> Option<(f32, f32, f32, f32)> {
        let white = Col::rgb(0xE6F4FF);
        let (x, y) = (c.num("x", 0.0), c.num("y", 0.0));
        let (w, h) = (c.num("w", 0.0), c.num("h", 0.0));
        match c.l.kind {
            Kind::Hit => Some((x, y, w, h)),
            Kind::Rect => {
                let r = c.num("radius", 0.0);
                let f = c.col("fill", white);
                match c.l.p.contains_key("fill2") {
                    true => p.rect_grad(x, y, w, h, r, f, c.col("fill2", f), c.num("angle", 0.0)),
                    false => p.rect(x, y, w, h, r, f),
                }
                let sw = c.num("stroke", 0.0);
                if sw > 0.0 {
                    p.border(x, y, w, h, r, sw, c.col("stroke_color", white));
                }
                Some((x, y, w, h))
            }
            Kind::Glass => {
                let tint = c.col("fill", Col::rgba(0x0B121A, 0.55));
                p.glass(x, y, w, h, c.num("radius", 20.0), tint, c.col("edge", Col::rgba(0xE6F4FF, 0.22)));
                Some((x, y, w, h))
            }
            Kind::Circle => {
                let (cx, cy, r) = (c.num("cx", 0.0), c.num("cy", 0.0), c.num("r", 0.0));
                if c.l.p.contains_key("fill") || !c.l.p.contains_key("stroke") {
                    p.circle(cx, cy, r, c.col("fill", white));
                }
                let sw = c.num("stroke", 0.0);
                if sw > 0.0 {
                    p.arc(cx, cy, r, 0.0, 360.0, sw, c.col("stroke_color", white), false);
                }
                Some((cx - r, cy - r, r * 2.0, r * 2.0))
            }
            Kind::Arc => {
                let (cx, cy, r, wd) = (c.num("cx", 0.0), c.num("cy", 0.0), c.num("r", 10.0), c.num("width", 2.0));
                let (st, sw) = (c.num("start", 0.0), c.num("sweep", 360.0));
                let round = c.num("round", 0.0) > 0.0;
                if c.l.p.contains_key("track") {
                    p.arc(cx, cy, r, st, sw, wd, c.col("track", white), round);
                }
                p.arc(cx, cy, r, st, sw * c.num("value", 1.0).clamp(0.0, 1.0), wd, c.col("color", white), round);
                Some((cx - r, cy - r, r * 2.0, r * 2.0))
            }
            Kind::Line => {
                let (x1, y1, x2, y2) = (c.num("x1", 0.0), c.num("y1", 0.0), c.num("x2", 0.0), c.num("y2", 0.0));
                p.line(x1, y1, x2, y2, c.num("width", 1.0), c.col("color", white), c.num("round", 0.0) > 0.0);
                Some((x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs()))
            }
            Kind::Ray => {
                let (cx, cy) = (c.num("cx", 0.0), c.num("cy", 0.0));
                let a = (c.num("angle", 0.0) - 90.0).to_radians();
                let (r1, r2) = (c.num("r1", 0.0), c.num("r2", 10.0));
                p.line(
                    cx + a.cos() * r1, cy + a.sin() * r1, cx + a.cos() * r2, cy + a.sin() * r2,
                    c.num("width", 1.0), c.col("color", white), c.num("round", 0.0) > 0.0,
                );
                None
            }
            Kind::Bar => {
                let v = c.num("value", 0.0).clamp(0.0, 1.0);
                let r = c.num("radius", h.min(w) / 2.0);
                p.rect(x, y, w, h, r, c.col("track", white.fade(0.16)));
                let col = c.col("color", white);
                if h > w {
                    let fh = h * v;
                    p.rect(x, y + h - fh, w, fh, r, col);
                } else if v > 0.0 {
                    p.rect(x, y, (w * v).max(h.min(w)), h, r, col);
                }
                let grow = (18.0 - h).max(0.0) / 2.0;
                Some((x, y - grow, w, h + grow * 2.0))
            }
            Kind::Image => {
                let src = c.text("src", "");
                let r = c.num("radius", 0.0);
                let pm = if src == "cover" { c.e.d.media.cover.as_deref() } else { self.images.get(&src) };
                match pm {
                    Some(pm) => p.image(pm.as_ref(), x, y, w, h, r, 1.0),
                    None if src == "cover" => {
                        p.rect_grad(x, y, w, h, r, Col::rgb(0x1E324A), Col::rgb(0x0B121A), 30.0);
                        let s = w.min(h) * 0.42;
                        p.icon("star", x + (w - s) / 2.0, y + (h - s) / 2.0, s, white.fade(0.5));
                    }
                    None => {}
                }
                Some((x, y, w, h))
            }
            Kind::Path => {
                let fill = c.l.p.contains_key("fill").then(|| c.col("fill", white));
                let sw = c.num("stroke", 0.0);
                let st = (sw > 0.0).then(|| (sw, c.col("stroke_color", white)));
                p.svg(&c.text("d", ""), x, y, c.num("scale", 1.0), fill, st);
                Some((x, y, w, h))
            }
            Kind::Icon => {
                let s = c.num("size", 24.0);
                let n = c.text("name", "star");
                let col = c.col("color", white);
                if c.text("style", "") == "solid" {
                    p.icon_solid(&n, x, y, s, col);
                } else {
                    p.icon_w(&n, x, y, s, c.num("stroke", 1.5), col);
                }
                let g = (28.0 - s).max(0.0) / 2.0;
                Some((x - g, y - g, s + g * 2.0, s + g * 2.0))
            }
            Kind::Text => {
                let t = c.text("text", "");
                let mut ts = c.ts(20.0);
                let col = c.col("color", white);
                if c.num("fit", 0.0) > 0.0 {
                    if let Some(mw) = ts.max_w.take() {
                        let tw = p.g.measure(&t, &ts).0;
                        if tw > mw {
                            ts.size *= (mw / tw).max(c.num("min", 0.5));
                        }
                        // The space behind the last letter counts as text width too.
                        ts.max_w = Some(mw + 1.0 + ts.spacing.max(0.0) * ts.size);
                    }
                }
                shade(p, &t, x, y, &ts, c.num("shade", 0.0));
                let g = c.num("glow", 0.0);
                if g > 0.0 {
                    p.glow(&t, x, y, &ts, c.col("glow_color", col), c.num("glow_size", ts.size * 0.6), g);
                }
                let sw = c.num("stroke", 0.0);
                let (tw, th) = if sw > 0.0 { p.text_outline(&t, x, y, &ts, sw, col) } else { p.text(&t, x, y, &ts, col) };
                let bx = match ts.align {
                    Align::Left => x,
                    Align::Center => x - tw / 2.0,
                    Align::Right => x - tw,
                };
                let by = match ts.valign {
                    VAlign::Top => y,
                    VAlign::Middle => y - th / 2.0,
                    VAlign::Bottom => y - th,
                };
                Some((bx, by, tw, th))
            }
            Kind::Lyrics => {
                self.lyrics(p, c, x, y, w);
                Some((x, y, w, h))
            }
            Kind::Spectrum => {
                let n = (c.num("bars", 32.0) as usize).clamp(2, 128);
                let col = c.col("color", white);
                let gap = c.num("gap", 3.0);
                let b = &c.e.d.bands;
                let at = |i: usize| {
                    let f = i as f32 / n as f32 * (BANDS as f32 * 0.9);
                    let k = f as usize;
                    let t = f - k as f32;
                    b[k.min(BANDS - 1)] * (1.0 - t) + b[(k + 1).min(BANDS - 1)] * t
                };
                match c.text("style", "bars").as_str() {
                    "wave" => {
                        let mid = y + h / 2.0;
                        let mut pts = vec![(x, mid)];
                        for i in 0..n {
                            // Loud in the middle, still at the ends.
                            let f = (i as f32 + 0.5) / n as f32;
                            let env = (std::f32::consts::PI * f).sin();
                            let k = ((f - 0.5).abs() * 2.0 * n as f32) as usize;
                            let s = if i % 2 == 0 { -1.0 } else { 1.0 };
                            pts.push((x + f * w, mid + s * at(k.min(n - 1)) * env * h / 2.0));
                        }
                        pts.push((x + w, mid));
                        p.curve(&pts, c.num("width", 2.0), col, None);
                    }
                    "radial" => {
                        let (cx, cy, r) = (x + w / 2.0, y + h / 2.0, c.num("r", w * 0.3));
                        for i in 0..n {
                            let k = if i * 2 < n { i } else { n - i };
                            let a = i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                            let l = at(k * 2 % n) * (w / 2.0 - r);
                            p.line(
                                cx + a.cos() * r, cy + a.sin() * r, cx + a.cos() * (r + l + 1.0), cy + a.sin() * (r + l + 1.0),
                                c.num("width", 2.0), col, true,
                            );
                        }
                    }
                    s => {
                        let bw = ((w - gap * (n - 1) as f32) / n as f32).max(0.5);
                        for i in 0..n {
                            let v = (at(i) * h).max(bw.min(h));
                            let bx = x + i as f32 * (bw + gap);
                            let by = match s {
                                "mirror" => y + (h - v) / 2.0,
                                "hang" => y,
                                _ => y + h - v,
                            };
                            p.rect(bx, by, bw, v, c.num("radius", bw / 2.0), col);
                        }
                    }
                }
                Some((x, y, w, h))
            }
            Kind::Graph => {
                let hist = if c.text("source", "cpu") == "down" { &c.e.d.hist_down } else { &c.e.d.hist_cpu };
                let n = hist.len();
                if n > 1 {
                    let pts: Vec<(f32, f32)> = hist
                        .iter()
                        .enumerate()
                        .map(|(i, v)| (x + w * i as f32 / (n - 1) as f32, y + h - v.clamp(0.0, 1.0) * h))
                        .collect();
                    let col = c.col("color", white);
                    let fill = c.l.p.contains_key("fill").then(|| (y + h, c.col("fill", col.fade(0.2))));
                    p.curve(&pts, c.num("width", 1.5), col, fill);
                }
                Some((x, y, w, h))
            }
        }
    }

    fn lyrics(&self, p: &mut Painter, c: &Ctx, x: f32, y: f32, w: f32) {
        let m = &c.e.d.media;
        let mut ts = c.ts(18.0);
        ts.max_w = None;
        ts.valign = VAlign::Middle;
        let ax = match ts.align {
            Align::Left => x,
            Align::Center => x + w / 2.0,
            Align::Right => x + w,
        };
        let size = ts.size;
        let step = size * c.num("line_height", 1.7);
        let col = c.col("color", Col::rgb(0xE6F4FF));
        let dim = c.col("dim", col.fade(0.6));
        let before = c.num("before", 1.0).max(0.0) as i64;
        let after = c.num("after", 1.0).max(0.0) as i64;
        let y0 = y + before as f32 * step + step / 2.0;
        if m.lyrics.is_empty() {
            let t = c.text("empty", "");
            if !t.is_empty() {
                p.text(&t, ax, y0, &ts.max(w), dim);
            }
            return;
        }
        let t = c.e.d.lyric_time();
        let cur = m.line(t).map_or(-1, |i| i as i64);
        let since = if cur >= 0 { t - m.lyrics[cur as usize].at } else { 9.0 };
        let e = 1.0 - (1.0 - (since / 0.45).clamp(0.0, 1.0)).powi(3); // ease out
        let e = e as f32;
        for j in -(before + 1)..=(after + 1) {
            let i = cur + j;
            if i < 0 || i as usize >= m.lyrics.len() {
                continue;
            }
            // Everything slides up one row while a new line arrives.
            let pos = j as f32 + (1.0 - e);
            let far = if pos < 0.0 { -pos / (before as f32 + 1.0) } else { pos / (after as f32 + 1.0) };
            let vis = (1.0 - far).clamp(0.0, 1.0);
            if vis <= 0.01 {
                continue;
            }
            let on = (1.0 - pos.abs()).clamp(0.0, 1.0);
            let raw = &m.lyrics[i as usize].text;
            let text = if raw.trim().is_empty() { "· · ·" } else { raw.trim() };
            let mut s = ts.clone();
            let tw = p.g.measure(text, &s).0;
            if tw > w {
                s.size = size * (w / tw).max(0.62);
                s.max_w = Some(w);
            }
            let yy = y0 + pos * step;
            shade(p, text, ax, yy, &s, c.num("shade", 0.0) * vis);
            let g = c.num("glow", 0.0) * on;
            if g > 0.01 {
                p.glow(text, ax, yy, &s, c.col("glow_color", col), c.num("glow_size", size * 0.8), g);
            }
            let old = p.alpha;
            p.alpha *= (vis * 1.6).min(1.0);
            p.text(text, ax, yy, &s, dim.mix(col, on));
            p.alpha = old;
        }
    }
}

/// A soft dark halo that keeps light text readable on bright wallpaper.
fn shade(p: &mut Painter, t: &str, x: f32, y: f32, ts: &Ts, k: f32) {
    if k > 0.01 {
        p.glow(t, x, y, ts, Col::rgb(0x060A10), (ts.size * 0.34).clamp(9.0, 28.0), k * 1.1);
    }
}

struct Ctx<'a> {
    l: &'a Layer,
    e: &'a SkinEnv<'a>,
}

impl Ctx<'_> {
    fn num(&self, k: &str, d: f32) -> f32 {
        match self.l.p.get(k) {
            Some(Prop::E(e)) => {
                let v = e.eval(self.e).num() as f32;
                if v.is_finite() { v.clamp(-1e5, 1e5) } else { d }
            }
            _ => d,
        }
    }
    fn text(&self, k: &str, d: &str) -> String {
        match self.l.p.get(k) {
            Some(Prop::E(e)) => e.eval(self.e).text(),
            Some(Prop::T(t)) => {
                let mut o = String::new();
                for q in t {
                    match q {
                        Part::Lit(s) => o += s,
                        Part::Ex(e) => o += &e.eval(self.e).text(),
                        Part::Time(f) => {
                            use std::fmt::Write;
                            let _ = write!(o, "{}", self.e.d.now.format(f));
                        }
                    }
                }
                o
            }
            _ => d.into(),
        }
    }
    fn col(&self, k: &str, d: Col) -> Col {
        if self.l.p.contains_key(k) { Col::parse(&self.text(k, "")).unwrap_or(d) } else { d }
    }
    fn ts(&self, size: f32) -> Ts {
        let mut t = Ts::new(&self.text("font", "Geist"), self.num("size", size).clamp(1.0, 800.0));
        t.weight = self.num("weight", 400.0).clamp(100.0, 900.0) as u16;
        t.italic = self.num("italic", 0.0) > 0.0;
        t.spacing = self.num("spacing", 0.0);
        t.line_height = self.num("line_height", 1.3);
        let w = self.num("w", 0.0);
        if w > 0.0 {
            t.max_w = Some(w);
        }
        t.max_lines = self.num("lines", 1.0).max(1.0) as usize;
        t.align = match self.text("align", "left").as_str() {
            "center" => Align::Center,
            "right" => Align::Right,
            _ => Align::Left,
        };
        t.valign = match self.text("valign", "top").as_str() {
            "middle" => VAlign::Middle,
            "bottom" => VAlign::Bottom,
            _ => VAlign::Top,
        };
        t
    }
}

struct SkinEnv<'a> {
    d: &'a Data,
    o: &'a Opts,
    skin: &'a Skin,
    vars: RefCell<HashMap<String, Val>>,
    w: f32,
    h: f32,
    hover: f32,
}

impl Env for SkinEnv<'_> {
    fn get(&self, n: &str) -> Option<Val> {
        if let Some(v) = self.vars.borrow().get(n) {
            return Some(v.clone());
        }
        if let Some(v) = self.o.get(n) {
            return Some(v.val());
        }
        if let Some(o) = self.skin.options.iter().find(|o| o.id == n) {
            return Some(o.default.val());
        }
        let d = self.d;
        let t = d.now;
        let m = &d.media;
        let w = &d.weather;
        let num = |v: f64| Some(Val::N(v));
        let txt = |s: &str| Some(Val::S(s.into()));
        let pos = || m.pos(d.clock);
        let line = |o: i64| {
            let i = m.line(d.lyric_time()).map_or(-1, |i| i as i64) + o;
            Some(Val::S(if i >= 0 { m.lyrics.get(i as usize).map(|l| l.text.clone()).unwrap_or_default() } else { String::new() }))
        };
        match n {
            "w" => num(self.w as f64),
            "h" => num(self.h as f64),
            "hover" => num(self.hover as f64),
            "clock" => num(d.clock),
            "h24" => num(d.h24 as u8 as f64),
            "hour" => num(if d.h24 { t.hour() } else { t.hour12().1 } as f64),
            "hour24" => num(t.hour() as f64),
            "hour12" => num(t.hour12().1 as f64),
            "hh" => Some(Val::S(d.hour_text())),
            "minute" => num(t.minute() as f64),
            "mm" => Some(Val::S(format!("{:02}", t.minute()))),
            "second" => num(t.second() as f64),
            "ss" => Some(Val::S(format!("{:02}", t.second()))),
            "seconds" => num(t.second() as f64 + t.nanosecond() as f64 / 1e9),
            "ampm" => txt(if d.h24 { "" } else if t.hour() < 12 { "AM" } else { "PM" }),
            "weekday" => Some(Val::S(t.format("%A").to_string())),
            "weekday_short" => Some(Val::S(t.format("%a").to_string())),
            "weekday_index" => num(t.weekday().num_days_from_sunday() as f64),
            "day" => num(t.day() as f64),
            "month" => num(t.month() as f64),
            "month_name" => Some(Val::S(t.format("%B").to_string())),
            "month_short" => Some(Val::S(t.format("%b").to_string())),
            "month_days" => num(data::month_days(t.year(), t.month()) as f64),
            "month_start" => num(t.date().with_day(1).map_or(0, |x| x.weekday().num_days_from_sunday()) as f64),
            "year" => num(t.year() as f64),
            "year_day" => num(t.ordinal() as f64),
            "year_days" => num(if t.date().leap_year() { 366.0 } else { 365.0 }),
            "week" => num(t.iso_week().week() as f64),
            "day_fraction" => num(d.day_fraction()),
            "time_words" => Some(Val::S(data::time_words(t.hour(), t.minute()))),
            "cpu" => num(d.cpu),
            "ram" => num(d.ram),
            "ram_used" => num(d.ram_used),
            "ram_total" => num(d.ram_total),
            "disk" => num(d.disk),
            "disk_free" => num(d.disk_free),
            "net_down" => num(d.down),
            "net_up" => num(d.up),
            "net_down_text" => Some(Val::S(data::rate(d.down))),
            "net_up_text" => Some(Val::S(data::rate(d.up))),
            "uptime" => num(d.uptime),
            "uptime_text" => Some(Val::S(format!("{}h {:02}m", (d.uptime / 3600.0) as u64, (d.uptime / 60.0) as u64 % 60))),
            "has_battery" => num((d.battery >= 0.0) as u8 as f64),
            "battery" => num(d.battery.max(0.0)),
            "charging" => num(d.charging as u8 as f64),
            "volume" => num(d.volume),
            "muted" => num(d.muted as u8 as f64),
            "user" => txt(&d.user),
            "has_weather" => num(w.ok as u8 as f64),
            "city" => txt(&w.city),
            "temp" => num(d.temp(w.temp).round()),
            "feels" => num(d.temp(w.feels).round()),
            "temp_hi" => num(d.temp(w.hi).round()),
            "temp_lo" => num(d.temp(w.lo).round()),
            "humidity" => num(w.humidity),
            "wind" => num(w.wind.round()),
            "weather" => txt(if w.ok { w.text() } else { "" }),
            "weather_icon" => txt(if w.ok { w.icon() } else { "cloud" }),
            "sunrise" => num(w.sunrise),
            "sunset" => num(w.sunset),
            "sunrise_text" | "sunset_text" => {
                let v = if n == "sunrise_text" { w.sunrise } else { w.sunset } as u32;
                let (h, mi) = (v / 60 % 24, v % 60);
                Some(Val::S(if d.h24 { format!("{h:02}:{mi:02}") } else {
                    format!("{}:{mi:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
                }))
            }
            "minute_of_day" => num((t.hour() * 60 + t.minute()) as f64),
            "has_media" => num(m.present as u8 as f64),
            "playing" => num((m.present && m.playing) as u8 as f64),
            "title" => txt(if m.present { &m.title } else { "Nothing playing" }),
            "artist" => txt(if m.present { &m.artist } else { "Press play in Spotify" }),
            "album" => txt(&m.album),
            "player" => txt(&m.app),
            "position" => num(pos()),
            "duration" => num(m.duration),
            "progress" => num(if m.duration > 0.0 { pos() / m.duration } else { 0.0 }),
            "position_text" => Some(Val::S(data::mmss(pos()))),
            "duration_text" => Some(Val::S(data::mmss(m.duration))),
            "remaining_text" => Some(Val::S(format!("-{}", data::mmss(m.duration - pos())))),
            "shuffle" => num(m.shuffle as u8 as f64),
            "repeat_mode" => num(m.repeat as f64),
            "has_lyrics" => num(!m.lyrics.is_empty() as u8 as f64),
            "lyric" => line(0),
            "lyric_next" => line(1),
            "lyric_prev" => line(-1),
            "level" => num(d.level as f64),
            "bass" => num(d.bands[..6].iter().sum::<f32>() as f64 / 6.0),
            _ => None,
        }
    }

    fn call(&self, n: &str, a: &[Val]) -> Option<Val> {
        match n {
            "band" => {
                let (i, c) = (a.first()?.num(), a.get(1).map_or(BANDS as f64, Val::num).max(1.0));
                let k = ((i / c) * BANDS as f64) as usize;
                Some(Val::N(self.d.bands[k.min(BANDS - 1)] as f64))
            }
            "day_kanji" => Some(Val::S(["日", "月", "火", "水", "木", "金", "土"][self.d.now.weekday().num_days_from_sunday() as usize].into())),
            _ => None,
        }
    }
}

/// Loads every skin below `dirs`. Later folders win, so people can override a bundled skin.
pub fn load_all(dirs: &[PathBuf]) -> Vec<Skin> {
    let mut map: BTreeMap<String, Skin> = BTreeMap::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.join("skin.toml").is_file() {
                continue;
            }
            let id = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let s = Skin::load(&p).unwrap_or_else(|e| {
                let mut s = Skin::parse(&id, BROKEN).expect("built in");
                s.name = id.clone();
                s.dir = p.clone();
                s.errors = vec![e];
                s
            });
            map.insert(id, s);
        }
    }
    let mut v: Vec<Skin> = map.into_values().collect();
    let rank = |s: &Skin| ["Clock", "Music", "Calendar", "System", "Weather"].iter().position(|g| *g == s.group).unwrap_or(9);
    v.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.name.cmp(&b.name)));
    v
}

const BROKEN: &str = r##"
[skin]
name = "Broken skin"
width = 260
height = 72
[[layer]]
type = "rect"
w = "w"
h = "h"
radius = 12
fill = "#0B121ACC"
[[layer]]
type = "text"
x = 20
y = 36
valign = "middle"
size = 13
text = "This skin has a mistake in skin.toml"
"##;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_mistakes_with_a_place() {
        let s = Skin::parse("t", "[skin]\nname='t'\nwidth=10\nheight='w('\n");
        assert!(s.is_err());
        let s = Skin::parse("t", "[skin]\nname='t'\nwidth=10\nheight=10\n[[layer]]\ntype='text'\nsizee=3\n[[layer]]\ntype='blob'").unwrap();
        assert_eq!(s.errors, ["layer 1: unknown property 'sizee'", "layer 2: unknown type 'blob'"]);
    }
    #[test]
    fn broken_placeholder_is_valid() {
        assert!(Skin::parse("x", BROKEN).unwrap().errors.is_empty());
    }
}
