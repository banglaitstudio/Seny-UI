//! Films the taskbar popping up: cargo run --release --example pop -- <wallpaper> <out dir>
use seny_core::{bar, config::*, data::Data, gfx::*, ui};
use std::sync::Arc;
use tiny_skia::Pixmap;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let fonts = std::fs::read_dir(root.join("assets/fonts")).unwrap().flatten().map(|e| std::fs::read(e.path()).unwrap()).collect();
    let mut g = Gfx::new(fonts, true);
    let wall = decode(&std::fs::read(&a[1]).unwrap(), 4000).unwrap();
    let cover = Arc::new(decode(&std::fs::read(root.join("assets/demo-cover.png")).unwrap(), 400).unwrap());
    let mut d = Data::demo(Some(cover));
    d.now = chrono::NaiveDate::from_ymd_opt(2026, 12, 28).unwrap().and_hms_opt(15, 21, 37).unwrap();
    let (w, h, s) = (1280.0f32, 260.0f32, 1.0f32);
    let mut desk = Pixmap::new(1280, 260).unwrap();
    // The lower part of a full screen.
    Painter::new(&mut desk, &mut g, s).image(wall.as_ref(), 0.0, -460.0, 1280.0, 720.0, 0.0, 1.0);
    let bd = Backdrop::new(desk.as_ref(), (0.0, 0.0), (w, h), 44.0).unwrap();
    let mut icon = |c: u32, l: &str| {
        let mut p = Pixmap::new(96, 96).unwrap();
        let mut q = Painter::new(&mut p, &mut g, 1.0);
        q.rect(6.0, 6.0, 84.0, 84.0, 20.0, Col::rgb(c));
        q.text(l, 48.0, 48.0, &Ts::new("Geist", 44.0).w(600).mid().center(), Col::rgb(0xffffff));
        Some(Arc::new(p))
    };
    let items: Vec<bar::Item> = [("Files", 0xE2B04A, 1), ("Browser", 0x3F7FD9, 3), ("Code", 0x2B8FC4, 1), ("Chat", 0x6B73D6, 0), ("Music", 0x2FA35B, 1), ("Notes", 0x8C97A3, 0)]
        .iter().enumerate().map(|(i, (n, c, w))| bar::Item { key: n.to_string(), title: n.to_string(), icon: icon(*c, &n[..1]), windows: *w, active: i == 1, alert: false }).collect();
    let st = bar::Status { wifi_on: true, signal: 80, wired: false, online: true };
    let mut mini = Bar::default();
    mini.set_shape(Shape::Mini);
    let looks = [Bar { back: Backing::Bubbles, radius: 28.0, search_wide: true, ..Bar::default() }, Bar { back: Backing::None, ..Bar::default() }, mini.clone(), { mini.set_light(true); mini }];
    let mut n = 0;
    let dt = 1.0 / 60.0;
    for b in &looks {
        let l = bar::layout(b, &d, &items, w, h, &mut g);
        let len = l.rect.2;
        let mut u = ui::Ui::default();
        let mut pop = bar::Pop { phase: 0.0, showing: true, origin: len * 0.36 };
        // wait, up, look around, down
        for f in 0..168 {
            let t = f as f32 * dt;
            pop.showing = t < 2.2;
            if t > 0.3 {
                pop.phase = (pop.phase + if pop.showing { dt / 0.62 } else { -dt / 0.34 }).clamp(0.0, 1.0);
            }
            let k = ((t - 1.0) / 1.0).clamp(0.0, 1.0);
            let mx = l.rect.0 + len * (0.36 + 0.24 * k * k * (3.0 - 2.0 * k));
            let my = if t < 0.3 { h - 1.0 - (0.3 - t) * 300.0 } else if t < 2.0 { h - 1.0 - ((t - 0.3) * 160.0).min(l.rect.3 / 2.0 + 7.0) } else { h - 34.0 - (t - 2.0) * 420.0 };
            let mut pm = Pixmap::new(l.rect.2.ceil() as u32, l.rect.3.ceil() as u32).unwrap();
            u.begin(dt);
            u.inp.inside = my >= l.rect.1;
            (u.inp.x, u.inp.y) = (mx - l.rect.0, my - l.rect.1);
            let mut p = Painter::new(&mut pm, &mut g, s).with_backdrop(Some(&bd), (l.rect.0, l.rect.1));
            bar::draw(&mut p, &mut u, b, &d, &st, &items, &l, false, &pop);
            u.end(&mut p, l.rect.2, l.rect.3);
            let mut o = desk.clone();
            o.draw_pixmap(l.rect.0 as i32, l.rect.1 as i32, pm.as_ref(), &Default::default(), Default::default(), None);
            let mut p = Painter::new(&mut o, &mut g, s);
            p.svg("M0 0L0 17L4.2 13.2L7 19.4L9.8 18.2L7.1 12.2L12.6 12Z", mx, my, 1.0, Some(Col::rgb(0xffffff)), Some((1.0, Col::rgb(0x101010))));
            o.save_png(format!("{}/{n:04}.png", a[2])).unwrap();
            n += 1;
        }
    }
}
