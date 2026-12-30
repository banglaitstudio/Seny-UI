//! Draws the app icon sizes from the logo: cargo run --example appicon -- <out dir>
use seny_core::gfx::*;
fn main() {
    let out = std::env::args().nth(1).unwrap();
    for s in [16u32, 20, 24, 32, 40, 48, 64, 128, 256] {
        let mut pm = tiny_skia::Pixmap::new(s, s).unwrap();
        let mut g = Gfx::new(vec![], false);
        let mut p = Painter::new(&mut pm, &mut g, s as f32 / 256.0);
        p.rect_grad(8.0, 8.0, 240.0, 240.0, 54.0, Col::rgb(0x05060A), Col::rgb(0x2D435B), 17.0);
        // Small sizes need a bigger star to stay recognisable.
        let k = if s <= 32 { 196.0 } else { 164.0 };
        p.icon("star", 128.0 - k / 2.0, 128.0 - k / 2.0, k, Col::rgb(0xE6F4FF));
        pm.save_png(format!("{out}/{s:03}.png")).unwrap();
    }
}
