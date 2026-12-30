//! Renders the panel, quick panel and taskbar in every state.
//! cargo run --release --example screens -- <wallpaper> <out dir> [scale]
use seny_core::{bar, config::*, data::Data, gfx::*, menu, panel::*, quick, skin, ui};
use std::{path::PathBuf, sync::Arc};
use tiny_skia::Pixmap;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let s: f32 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let out = PathBuf::from(&a[2]);
    std::fs::create_dir_all(&out).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let fonts = std::fs::read_dir(root.join("assets/fonts")).unwrap().flatten().map(|e| std::fs::read(e.path()).unwrap()).collect();
    let mut g = Gfx::new(fonts, true);
    let wall = decode(&std::fs::read(&a[1]).unwrap(), 4000).unwrap();
    let cover = Arc::new(decode(&std::fs::read(root.join("assets/demo-cover.png")).unwrap(), 400).unwrap());
    let mut d = Data::demo(Some(cover));
    d.now = chrono::NaiveDate::from_ymd_opt(2026, 12, 28).unwrap().and_hms_opt(15, 21, 37).unwrap();
    let skins = skin::load_all(&[root.join("skins")]);
    let (sw, sh) = ((1280.0 * s) as u32, (720.0 * s) as u32);
    let mut desk = Pixmap::new(sw, sh).unwrap();
    Painter::new(&mut desk, &mut g, s).image(wall.as_ref(), 0.0, 0.0, 1280.0, 720.0, 0.0, 1.0);
    let bd = Backdrop::new(desk.as_ref(), (0.0, 0.0), (sw as f32, sh as f32), 44.0 * s).unwrap();
    let mut cfg = Config::default();
    let th = |f: &str| decode(&std::fs::read(f).unwrap(), 480).map(Arc::new);
    let mut walls = vec![WallItem { key: "Aurora.mp4".into(), name: "Aurora".into(), video: true, thumb: th(&a[1]), own: false }];
    for (i, f) in a[4..].iter().enumerate() {
        walls.push(WallItem { key: format!("w{i}"), name: ["First Light", "Dune", "Seny Night"][i % 3].into(), video: false, thumb: th(f), own: i == 1 });
    }
    let tint = Col { a: cfg.general.panel_opacity, ..Col::parse(&cfg.general.tint).unwrap() };

    let mut shots: Vec<(&str, Page, Option<u32>, f32)> = vec![
        ("wallpaper", Page::Wallpaper, None, 0.0), ("wallpaper2", Page::Wallpaper, None, 9.0), ("widgets", Page::Widgets, None, 0.0), ("widgets2", Page::Widgets, None, 5.0),
        ("edit", Page::Widgets, Some(2), 0.0), ("edit2", Page::Widgets, Some(2), 7.0), ("edit3", Page::Widgets, Some(2), 30.0), ("taskbar", Page::Taskbar, None, 0.0), ("taskbar2", Page::Taskbar, None, 5.0), ("taskbar3", Page::Taskbar, None, 30.0),
        ("music", Page::Music, None, 0.0), ("general", Page::General, None, 0.0), ("about", Page::About, None, 0.0),
    ];
    if let Ok(o) = std::env::var("ONLY") {
        shots.retain(|x| o.split(',').any(|y| y == x.0));
    }
    for (name, page, ed, wheel) in shots {
        let mut pn = Panel::default();
        let mut u = ui::Ui::default();
        pn.show(page, ed, &mut u);
        let (pw, ph) = ((W * s) as u32, (H * s) as u32);
        let mut back = Pixmap::new(pw, ph).unwrap();
        Panel::back(&mut Painter::new(&mut back, &mut g, s).with_backdrop(Some(&bd), (200.0 * s, 48.0 * s)), tint);
        let mut pm = back.clone();
        let mut worst = 0f32;
        for f in 0..40 {
            pm.data_mut().copy_from_slice(back.data());
            u.begin(0.05);
            u.inp.inside = true;
            u.inp.x = 600.0;
            u.inp.y = 300.0;
            u.inp.wheel = if f == 3 { -wheel } else { 0.0 };
            if name == "edit2" && f == 30 { u.inp.pressed = true; u.inp.down = true; u.inp.x = 760.0; }
            if name == "edit2" && f == 31 { u.inp.released = true; u.inp.x = 760.0; }
            let t = std::time::Instant::now();
            let mut m = Model { cfg: &mut cfg, data: &d, demo: &d, skins: &skins, walls: &walls, displays: &["Display 1".into()], city_note: "", wall_note: "" };
            pn.draw(&mut Painter::new(&mut pm, &mut g, s), &mut u, &mut m);
            if f > 5 { worst = worst.max(t.elapsed().as_secs_f32() * 1e3); }
        }
        println!("{name:10} slowest frame {worst:.1} ms");
        let mut o = desk.clone();
        o.draw_pixmap((200.0 * s) as i32, (48.0 * s) as i32, pm.as_ref(), &Default::default(), Default::default(), None);
        o.save_png(out.join(format!("{name}.png"))).unwrap();
    }

    let icon = |c: u32, l: &str, g: &mut Gfx| {
        let mut p = Pixmap::new(96, 96).unwrap();
        let mut q = Painter::new(&mut p, g, 1.0);
        q.rect(6.0, 6.0, 84.0, 84.0, 20.0, Col::rgb(c));
        q.text(l, 48.0, 48.0, &Ts::new("Geist", 44.0).w(600).mid().center(), Col::rgb(0xffffff));
        Some(Arc::new(p))
    };
    let items: Vec<bar::Item> = [("Files", 0xE2B04A, 1), ("Browser", 0x3F7FD9, 3), ("Code", 0x2B8FC4, 1), ("Chat", 0x6B73D6, 0), ("Music", 0x2FA35B, 1), ("Notes", 0x8C97A3, 0)]
        .iter().enumerate().map(|(i, (n, c, w))| bar::Item { key: n.to_string(), title: n.to_string(), icon: icon(*c, &n[..1], &mut g), windows: *w, active: i == 1, alert: false }).collect();
    let st = bar::Status { wifi_on: true, signal: 80, wired: false, online: true };
    let q = quick::Quick {
        st: st.clone(), has_wifi: true, ssid: "Kite House 5G".into(), bluetooth: Some(true), speaker: "Headphones (WH-1000XM4)".into(), brightness: Some(0.7),
        nets: [("Kite House 5G", 88, true), ("Kite House", 70, true), ("Corner Cafe", 45, false), ("TP-Link_2F40", 28, false)].iter().enumerate()
            .map(|(i, n)| quick::Net { ssid: n.0.into(), signal: n.1, secure: i != 2, known: n.2, connected: i == 0 }).collect(),
        apps: vec![quick::AppVol { id: "a".into(), name: "Spotify".into(), icon: icon(0x2FA35B, "M", &mut g), volume: 0.8 }, quick::AppVol { id: "b".into(), name: "Browser".into(), icon: icon(0x3F7FD9, "B", &mut g), volume: 0.45 }],
        procs: [("Discord", 412.0, 0x6B73D6), ("Steam", 236.0, 0x2D435B), ("OneDrive", 88.0, 0x3F7FD9), ("ShareX", 64.0, 0xC4574A)].iter().enumerate()
            .map(|(i, x)| quick::Proc { pid: i as u32 + 1, name: x.0.into(), exe: String::new(), icon: icon(x.2, &x.0[..1], &mut g), mb: x.1 }).collect(),
    };
    let mut variants: Vec<(&str, Bar)> = vec![("bar-default", Bar::default())];
    variants.push(("bar-left", Bar { edge: Edge::Left, shape: Shape::Compact, radius: 24.0, ..Bar::default() }));
    variants.push(("bar-top", Bar { edge: Edge::Top, shape: Shape::Full, align: seny_core::config::Align::Start, size: 44.0, icon: 22.0, opacity: 0.0, border: 0.0, blur: false, indicator: Indicator::Dot, ..Bar::default() }));
    variants.push(("bar-compact", Bar { shape: Shape::Compact, size: 60.0, icon: 32.0, radius: 30.0, margin: 14.0, tint: "#E6F4FF".into(), opacity: 0.75, indicator: Indicator::Fill, seconds: true, ..Bar::default() }));
    variants.push(("bar-right", Bar { edge: Edge::Right, align: seny_core::config::Align::End, ..Bar::default() }));
    let bub = Bar { back: Backing::Bubbles, radius: 28.0, search_wide: true, ..Bar::default() };
    variants.push(("bar-bubbles", bub.clone()));
    variants.push(("bar-none", Bar { back: Backing::None, ..Bar::default() }));
    variants.push(("bar-bubbles-left", Bar { edge: Edge::Left, shape: Shape::Compact, ..bub.clone() }));
    let mut mini = Bar::default();
    mini.set_shape(Shape::Mini);
    variants.push(("bar-mini", mini.clone()));
    mini.set_light(true);
    variants.push(("bar-mini-light", mini.clone()));
    variants.push(("bar-mini-bubbles", Bar { back: Backing::Bubbles, ..mini.clone() }));
    for (name, b) in variants {
        let mut u = ui::Ui::default();
        let l = bar::layout(&b, &d, &items, 1280.0, 720.0, &mut g);
        let (w, h) = (l.rect.2, l.rect.3);
        let (px, py) = ((l.rect.0 * s).round(), (l.rect.1 * s).round());
        let mut pm = Pixmap::new((w * s).ceil() as u32, (h * s).ceil() as u32).unwrap();
        for _ in 0..12 {
            pm.fill(tiny_skia::Color::TRANSPARENT);
            u.begin(0.1);
            let mut p = Painter::new(&mut pm, &mut g, s).with_backdrop(Some(&bd), (px, py));
            bar::draw(&mut p, &mut u, &b, &d, &st, &items, &l, name == "bar-default", &bar::Pop::FULL);
            u.end(&mut p, w, h);
        }
        let mut o = desk.clone();
        o.draw_pixmap(px as i32, py as i32, pm.as_ref(), &Default::default(), Default::default(), None);
        if name == "bar-default" {
            let mut x = 620.0;
            for v in [quick::View::Main, quick::View::Wifi, quick::View::Sound] {
                let h = quick::height(v, &q);
                let mut pm = Pixmap::new((quick::W * s) as u32, (h * s) as u32).unwrap();
                let mut vv = v;
                let mut u = ui::Ui::default();
                let at = (x * s, (720.0 - 72.0 - h) * s);
                for _ in 0..3 {
                    pm.fill(tiny_skia::Color::TRANSPARENT);
                    u.begin(0.1);
                    let mut p = Painter::new(&mut pm, &mut g, s).with_backdrop(Some(&bd), at);
                    quick::draw(&mut p, &mut u, h, &q, &d, &mut vv, tint);
                    u.end(&mut p, quick::W, h);
                }
                if v == quick::View::Main { x = 1280.0 - 12.0 - quick::W; }
                let ox = if v == quick::View::Main { 1280.0 - 12.0 - quick::W } else if v == quick::View::Wifi { 1280.0 - 24.0 - 2.0 * quick::W } else { 1280.0 - 36.0 - 3.0 * quick::W };
                o.draw_pixmap((ox * s) as i32, at.1 as i32, pm.as_ref(), &Default::default(), Default::default(), None);
            }
        }
        if name == "bar-left" {
            let e = vec![menu::Entry::Title("Browser".into()), menu::item("plus", "New window", 1), menu::item("pin-off", "Unpin from bar", 2), menu::Entry::Sep, menu::item("x", "Close 3 windows", 3)];
            let (w, h) = menu::size(&mut g, &e);
            let mut pm = Pixmap::new((w * s) as u32, (h * s) as u32).unwrap();
            let mut u = ui::Ui::default();
            u.begin(0.1);
            menu::draw(&mut Painter::new(&mut pm, &mut g, s).with_backdrop(Some(&bd), (90.0 * s, 300.0 * s)), &mut u, w, h, &e);
            o.draw_pixmap((76.0 * s) as i32, (300.0 * s) as i32, pm.as_ref(), &Default::default(), Default::default(), None);
        }
        o.save_png(out.join(format!("{name}.png"))).unwrap();
    }
}
