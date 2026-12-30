//! Renders every skin over a wallpaper: cargo run --release --example skins -- <wallpaper> <out dir> [scale]
use seny_core::{data::Data, gfx::*, skin};
use std::{path::PathBuf, sync::Arc};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let s: f32 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let fonts = std::fs::read_dir(root.join("assets/fonts")).unwrap().flatten().map(|e| std::fs::read(e.path()).unwrap()).collect();
    let mut g = Gfx::new(fonts, true);
    let wall = decode(&std::fs::read(&a[1]).unwrap(), 4000).unwrap();
    let cover = decode(&std::fs::read(root.join("assets/demo-cover.png")).unwrap(), 400).unwrap();
    let mut d = Data::demo(Some(Arc::new(cover)));
    d.now = chrono::NaiveDate::from_ymd_opt(2026, 12, 28).unwrap().and_hms_opt(15, 21, 37).unwrap();
    std::fs::create_dir_all(&a[2]).unwrap();
    for sk in skin::load_all(&[root.join("skins")]) {
        let o = sk.defaults();
        let (w, h) = sk.size(&d, &o);
        let pad = 24.0;
        let (pw, ph) = (((w + pad * 2.0) * s) as u32, ((h + pad * 2.0) * s) as u32);
        let mut pm = tiny_skia::Pixmap::new(pw, ph).unwrap();
        let bd;
        {
            let mut p = Painter::new(&mut pm, &mut g, s);
            p.image(wall.as_ref(), 0.0, 0.0, w + pad * 2.0, h + pad * 2.0, 0.0, 1.0);
        }
        bd = Backdrop::new(pm.as_ref(), (0.0, 0.0), (pw as f32, ph as f32), 40.0);
        let t = std::time::Instant::now();
        let mut p = Painter::new(&mut pm, &mut g, s).with_backdrop(bd.as_ref(), (0.0, 0.0));
        p.tx = pad * s;
        p.ty = pad * s;
        let hits = sk.render(&mut p, &d, &o, 1.0);
        let t1 = t.elapsed();
        g.end_frame();
        let mut scratch = tiny_skia::Pixmap::new(pw, ph).unwrap();
        let t = std::time::Instant::now();
        let mut p = Painter::new(&mut scratch, &mut g, s);
        sk.render(&mut p, &d, &o, 1.0);
        println!("{:12} {:4}x{:<4} first {:5.1} ms, then {:5.2} ms, {} actions {:?}", sk.id, w, h, t1.as_secs_f32() * 1e3, t.elapsed().as_secs_f32() * 1e3, hits.len(), sk.errors);
        pm.save_png(format!("{}/{}.png", a[2], sk.id)).unwrap();
    }
}
