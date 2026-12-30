//! Renders the pictures in README.md, so they always match the code.
//! See tools/readme-images.sh
//!
//!     cargo run --release -p seny-core --example readme -- <out dir>
use seny_core::{bar, config::*, data::Data, gfx::*, icons, skin, ui};
use std::{path::PathBuf, sync::Arc};
use tiny_skia::Pixmap;

const ICE: u32 = 0xE6F4FF;

struct Kit {
    g: Gfx,
    d: Data,
    skins: Vec<skin::Skin>,
    items: Vec<bar::Item>,
    out: PathBuf,
}

/// A picture under construction: the desktop so far and its blurred copy.
struct Desk {
    pm: Pixmap,
    bd: Backdrop,
    w: f32,
    h: f32,
    s: f32,
}

impl Desk {
    /// A piece of a screen that is `full` high, cut from its bottom edge.
    fn new(k: &mut Kit, wall: &Pixmap, w: f32, h: f32, full: f32, s: f32) -> Self {
        let mut pm = Pixmap::new((w * s) as u32, (h * s) as u32).unwrap();
        let ww = full * wall.width() as f32 / wall.height() as f32;
        let (ww, wh) = if ww < w { (w, w * wall.height() as f32 / wall.width() as f32) } else { (ww, full) };
        Painter::new(&mut pm, &mut k.g, s).image(wall.as_ref(), (w - ww) / 2.0, h - full - (wh - full) / 2.0, ww, wh, 0.0, 1.0);
        let bd = Backdrop::new(pm.as_ref(), (0.0, 0.0), (w * s, h * s), 44.0 * s).unwrap();
        Self { pm, bd, w, h, s }
    }

    fn widget(&mut self, k: &mut Kit, id: &str, x: f32, y: f32, zoom: f32) {
        let sk = k.skins.iter().find(|s| s.id == id).unwrap();
        self.skin(&mut k.g, &k.d, sk, x, y, zoom);
    }

    fn skin(&mut self, g: &mut Gfx, d: &Data, sk: &skin::Skin, x: f32, y: f32, zoom: f32) {
        let mut p = Painter::new(&mut self.pm, g, self.s * zoom).with_backdrop(Some(&self.bd), (0.0, 0.0));
        (p.tx, p.ty) = (x * self.s, y * self.s);
        sk.render(&mut p, d, &sk.defaults(), 1.0);
    }

    fn bar(&mut self, k: &mut Kit, b: &Bar, pop: &bar::Pop, mouse: Option<(f32, f32)>, u: &mut ui::Ui, dt: f32) {
        let l = bar::layout(b, &k.d, &k.items, self.w, self.h, &mut k.g);
        let (x, y, w, h) = l.rect;
        let (px, py) = ((x * self.s).round(), (y * self.s).round());
        let mut pm = Pixmap::new((w * self.s).ceil() as u32, (h * self.s).ceil() as u32).unwrap();
        u.begin(dt);
        if let Some((mx, my)) = mouse {
            u.inp.inside = my >= y;
            (u.inp.x, u.inp.y) = (mx - x, my - y);
        }
        let st = bar::Status { wifi_on: true, signal: 80, wired: false, online: true };
        let mut p = Painter::new(&mut pm, &mut k.g, self.s).with_backdrop(Some(&self.bd), (px, py));
        bar::draw(&mut p, u, b, &k.d, &st, &k.items, &l, false, pop);
        u.end(&mut p, w, h);
        self.pm.draw_pixmap(px as i32, py as i32, pm.as_ref(), &Default::default(), Default::default(), None);
    }

    fn save(&self, k: &Kit, n: &str) {
        self.pm.save_png(k.out.join(format!("{n}.png"))).unwrap();
    }
}

/// Cuts round corners, so the picture sits well on light and dark pages.
fn rounded(pm: &mut Pixmap, r: f32) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let mut m = tiny_skia::Mask::new(pm.width(), pm.height()).unwrap();
    m.fill_path(&rrect(0.0, 0.0, w, h, r).unwrap(), tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
    pm.apply_mask(&m);
}

fn star(p: &mut Painter, x: f32, y: f32, w: f32) {
    p.svg(icons::STAR, x, y, w / icons::STAR_W, Some(Col::rgb(ICE)), None);
}

/// The name in the dark band between the lights and the mountains.
fn title(k: &mut Kit, wall: &Pixmap, w: f32, h: f32, big: f32, credit: bool) -> Pixmap {
    let s = 2.0;
    let mut pm = Pixmap::new((w * s) as u32, (h * s) as u32).unwrap();
    let mut p = Painter::new(&mut pm, &mut k.g, s);
    let (up, cy) = if credit { (46.0, h * 0.505) } else { (142.0, h * 0.56) };
    p.image(wall.as_ref(), 0.0, -up, w, w * 9.0 / 16.0, 0.0, 1.0);
    p.rect(0.0, 0.0, w, h, 0.0, Col::rgba(0x03070D, 0.10));
    let t = Ts::new("Geist", big).w(500).mid();
    let tw = p.g.measure("Seny UI", &t).0;
    let (sw, gap) = (big * 1.55, big * 0.36);
    let sh = icons::STAR_H * sw / icons::STAR_W;
    let x = (w - sw - gap - tw) / 2.0;
    p.shadow(x - big, cy - big * 0.5, sw + gap + tw + 2.0 * big, big * 2.0, big, big * 0.9, Col::rgba(0x03070D, 0.62));
    star(&mut p, x, cy - sh / 2.0, sw);
    p.text("Seny UI", x + sw + gap, cy, &t, Col::rgb(ICE));
    let sub = Ts::new("Geist", big * 0.235).mid().center();
    p.text("Wallpaper, widgets and a taskbar for Windows 10 and 11", w / 2.0, cy + big * 1.05, &sub, Col::rgba(ICE, 0.88));
    if credit {
        p.text("BanglaIT Studio", w / 2.0, h - 56.0, &Ts::new("Geist", 20.0).w(500).mid().center(), Col::rgba(ICE, 0.88));
    }
    pm
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let out = PathBuf::from(std::env::args().nth(1).expect("an output folder"));
    std::fs::create_dir_all(out.join("film")).unwrap();
    let fonts = std::fs::read_dir(root.join("assets/fonts")).unwrap().flatten().map(|e| std::fs::read(e.path()).unwrap()).collect();
    let mut g = Gfx::new(fonts, true);
    let load = |f: &str| decode(&std::fs::read(root.join(f)).unwrap(), 4000).unwrap();
    let mut d = Data::demo(Some(Arc::new(load("assets/demo-cover.png"))));
    d.now = chrono::NaiveDate::from_ymd_opt(2026, 12, 28).unwrap().and_hms_opt(15, 21, 37).unwrap();
    let mut icon = |c: u32, l: &str| {
        let mut p = Pixmap::new(96, 96).unwrap();
        let mut q = Painter::new(&mut p, &mut g, 1.0);
        q.rect(6.0, 6.0, 84.0, 84.0, 20.0, Col::rgb(c));
        q.icon_w(l, 22.0, 22.0, 52.0, 2.6, Col::rgb(0xffffff));
        Some(Arc::new(p))
    };
    let items = [("Files", 0xE2A336, 1, "folder-open"), ("Browser", 0x3F7FD9, 3, "app-window"), ("Pictures", 0xD9534F, 1, "image"), ("Chat", 0x6B73D6, 0, "mic-vocal"), ("Music", 0x2FA35B, 1, "music-2"), ("Settings", 0x7D8A97, 0, "settings")]
        .iter().enumerate().map(|(i, (n, c, w, l))| bar::Item { key: n.to_string(), title: n.to_string(), icon: icon(*c, l), windows: *w, active: i == 1, alert: false }).collect();
    let mut k = Kit { g, d, skins: skin::load_all(&[root.join("skins")]), items, out };
    let (aurora, light, dune) = (load("wallpapers/.thumbs/Aurora.mp4.jpg"), load("wallpapers/First Light.jpg"), load("wallpapers/Dune.jpg"));
    // The still next to the video is small. A sharp one can be handed over.
    let aurora = std::env::var("AURORA").ok().and_then(|f| decode(&std::fs::read(f).ok()?, 4000)).unwrap_or(aurora);

    let mut b = title(&mut k, &aurora, 1280.0, 400.0, 92.0, false);
    rounded(&mut b, 48.0);
    b.save_png(k.out.join("banner.png")).unwrap();
    title(&mut k, &aurora, 1280.0, 640.0, 112.0, true).save_png(k.out.join("social.png")).unwrap();

    let mut mini = Bar::default();
    mini.set_shape(Shape::Mini);
    let mut mini_light = mini.clone();
    mini_light.set_light(true);

    // The desktop
    let mut u = ui::Ui::default();
    let mut h = Desk::new(&mut k, &aurora, 1400.0, 788.0, 788.0, 1.6);
    h.widget(&mut k, "duality", 44.0, 44.0, 0.86);
    h.widget(&mut k, "daybreak", 384.0, 52.0, 0.83);
    h.widget(&mut k, "almanac", 1072.0, 44.0, 0.91);
    h.widget(&mut k, "nocturne", 44.0, 432.0, 0.98);
    h.widget(&mut k, "redline", 950.0, 462.0, 0.96);
    h.bar(&mut k, &mini, &bar::Pop::FULL, None, &mut u, 0.1);
    h.save(&k, "desktop");

    // All widgets in an even grid
    let order = ["duality", "daybreak", "horizon", "nocturne", "redline", "side-a", "departures", "verse", "mixtape", "almanac", "tide", "orrery", "in-words", "yearfield", "tategaki"];
    let (cw, ch, edge) = (440.0, 272.0, 32.0);
    let (w, h) = (3.0 * cw + 2.0 * edge, (order.len() as f32 / 3.0).ceil() * ch + 2.0 * edge);
    let mut m = Desk::new(&mut k, &light, w, h, h, 1.5);
    Painter::new(&mut m.pm, &mut k.g, m.s).rect(0.0, 0.0, w, h, 0.0, Col::rgba(0x050B14, 0.42));
    m.bd = Backdrop::new(m.pm.as_ref(), (0.0, 0.0), (w * m.s, h * m.s), 44.0 * m.s).unwrap();
    for (i, id) in order.iter().enumerate() {
        let (x, y) = (edge + (i % 3) as f32 * cw, edge + (i / 3) as f32 * ch);
        let (ww, wh, name) = {
            let sk = k.skins.iter().find(|s| s.id == *id).unwrap();
            let (a, b) = sk.size(&k.d, &sk.defaults());
            (a, b, sk.name.clone())
        };
        let z = ((cw - 36.0) / ww).min((ch - 58.0) / wh).min(1.0);
        m.widget(&mut k, id, x + (cw - ww * z) / 2.0, y + (ch - 48.0 - wh * z) / 2.0 + 4.0, z);
        Painter::new(&mut m.pm, &mut k.g, m.s).text(&name, x + cw / 2.0, y + ch - 28.0, &Ts::new("Geist", 15.0).w(500).mid().center(), Col::rgba(ICE, 0.78));
    }
    m.save(&k, "widgets");

    // The five taskbars, still and moving
    let looks = [
        ("bar", Bar::default(), &light),
        ("bubbles", Bar { back: Backing::Bubbles, radius: 28.0, search_wide: true, ..Bar::default() }, &aurora),
        ("invisible", Bar { back: Backing::None, ..Bar::default() }, &light),
        ("mini-dark", mini, &dune),
        ("mini-light", mini_light, &aurora),
    ];
    let mut n = 0;
    for (name, b, wall) in &looks {
        let mut st = Desk::new(&mut k, wall, 1100.0, 150.0, 660.0, 2.0);
        st.bar(&mut k, b, &bar::Pop::FULL, None, &mut ui::Ui::default(), 0.1);
        st.save(&k, &format!("style-{name}"));

        let base = Desk::new(&mut k, wall, 1100.0, 210.0, 660.0, 1.0);
        let l = bar::layout(b, &k.d, &k.items, 1100.0, 210.0, &mut k.g);
        let (len, dt) = (l.rect.2, 1.0 / 30.0);
        let mut u = ui::Ui::default();
        let mut pop = bar::Pop { phase: 0.0, showing: true, origin: len * 0.36 };
        for f in 0..80 {
            let t = f as f32 * dt;
            pop.showing = t < 2.15;
            if t > 0.3 {
                pop.phase = (pop.phase + if pop.showing { dt / 0.62 } else { -dt / 0.34 }).clamp(0.0, 1.0);
            }
            let q = ((t - 1.0) / 1.0).clamp(0.0, 1.0);
            let mx = l.rect.0 + len * (0.36 + 0.24 * q * q * (3.0 - 2.0 * q));
            let my = if t < 0.3 { 209.0 - (0.3 - t) * 300.0 } else if t < 2.0 { 209.0 - ((t - 0.3) * 160.0).min(l.rect.3 / 2.0 + 7.0) } else { 176.0 - (t - 2.0) * 420.0 };
            let mut fr = Desk { pm: base.pm.clone(), bd: Backdrop::new(base.pm.as_ref(), (0.0, 0.0), (1100.0, 210.0), 44.0).unwrap(), w: 1100.0, h: 210.0, s: 1.0 };
            fr.bar(&mut k, b, &pop, Some((mx, my)), &mut u, dt);
            let mut p = Painter::new(&mut fr.pm, &mut k.g, 1.0);
            p.svg("M0 0L0 17L4.2 13.2L7 19.4L9.8 18.2L7.1 12.2L12.6 12Z", mx, my, 1.0, Some(Col::rgb(0xffffff)), Some((1.0, Col::rgb(0x101010))));
            rounded(&mut fr.pm, 18.0);
            // Starts with a bar in view, for places that only show the first frame.
            let at = (n + 80 * looks.len() - 48) % (80 * looks.len());
            fr.pm.save_png(k.out.join(format!("film/{at:04}.png"))).unwrap();
            n += 1;
        }
    }

    // The skin from the README, straight out of the file
    let guide = std::fs::read_to_string(root.join("README.md")).unwrap_or_default();
    if let Some(t) = guide.split("```toml\n").nth(1).and_then(|t| t.split("```").next()) {
        let sk = skin::Skin::parse("hello", t).unwrap();
        assert!(sk.errors.is_empty(), "{:?}", sk.errors);
        let (sw, sh) = sk.size(&k.d, &sk.defaults());
        let (w, h) = (sw + 96.0, sh + 96.0);
        let mut e = Desk::new(&mut k, &aurora, w, h, h, 2.0);
        e.skin(&mut k.g, &k.d, &sk, 48.0, 48.0, 1.0);
        rounded(&mut e.pm, 40.0);
        e.save(&k, "hello-clock");
    }
}
