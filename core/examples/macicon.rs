//! Draws the Mac app icon from the logo: cargo run --example macicon -- <out.png>
use seny_core::gfx::*;
fn main() {
    let mut pm = tiny_skia::Pixmap::new(1024, 1024).unwrap();
    let mut g = Gfx::new(vec![], false);
    let mut p = Painter::new(&mut pm, &mut g, 1.0);
    // Apple's grid: a shape of 824 on a canvas of 1024, with a soft shadow.
    p.shadow(100.0, 112.0, 824.0, 824.0, 186.0, 24.0, Col::rgba(0x000000, 0.3));
    p.rect_grad(100.0, 100.0, 824.0, 824.0, 186.0, Col::rgb(0x05060A), Col::rgb(0x2D435B), 17.0);
    p.icon("star", 230.0, 230.0, 564.0, Col::rgb(0xE6F4FF));
    pm.save_png(std::env::args().nth(1).unwrap()).unwrap();
}
