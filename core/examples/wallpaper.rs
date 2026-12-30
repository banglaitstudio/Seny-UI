//! Paints the wallpapers that come with Seny UI. Every pixel is made here, so
//! they share the license of the code.
//!
//!     cargo run --release -p seny-core --example wallpaper -- wallpapers
//!     cargo run --release -p seny-core --example wallpaper -- aurora | ffmpeg -f rawvideo \
//!         -pix_fmt rgb24 -s 1920x1080 -r 30 -i - -c:v libx264 -crf 21 -pix_fmt yuv420p Aurora.mp4
use seny_core::{gfx::*, icons};
use std::io::Write;
use tiny_skia::Pixmap;

type Rgb = [f32; 3];

fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
    h = (h ^ (h >> 15)).wrapping_mul(0x27d4_eb2d);
    ((h ^ (h >> 14)) & 0xff_ffff) as f32 / 0xff_ffff as f32
}

fn ease(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn mixf(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Smooth value noise, 0 to 1.
fn noise(x: f32, y: f32, z: f32) -> f32 {
    let (xi, yi, zi) = (x.floor(), y.floor(), z.floor());
    let (fx, fy, fz) = (ease(x - xi), ease(y - yi), ease(z - zi));
    let (i, j, k) = (xi as i32, yi as i32, zi as i32);
    let p = |k: i32| {
        mixf(mixf(hash(i, j, k), hash(i + 1, j, k), fx), mixf(hash(i, j + 1, k), hash(i + 1, j + 1, k), fx), fy)
    };
    mixf(p(k), p(k + 1), fz)
}

fn fbm(x: f32, y: f32, z: f32, oct: usize) -> f32 {
    let (mut s, mut a, mut f, mut n) = (0.0, 0.5, 1.0, 0.0);
    for i in 0..oct {
        s += a * noise(x * f + i as f32 * 17.3, y * f + i as f32 * 9.1, z);
        n += a;
        a *= 0.5;
        f *= 2.03;
    }
    s / n
}

fn ramp(stops: &[(f32, Rgb)], t: f32) -> Rgb {
    let t = t.clamp(stops[0].0, stops[stops.len() - 1].0);
    let k = stops.windows(2).position(|s| t <= s[1].0).unwrap_or(stops.len() - 2);
    let f = ((t - stops[k].0) / (stops[k + 1].0 - stops[k].0)).clamp(0.0, 1.0);
    mix3(stops[k].1, stops[k + 1].1, f * f * (3.0 - 2.0 * f) * 0.5 + f * 0.5)
}

fn mix3(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [mixf(a[0], b[0], t), mixf(a[1], b[1], t), mixf(a[2], b[2], t)]
}

fn rgb(h: u32) -> Rgb {
    [(h >> 16) as f32, (h >> 8 & 255) as f32, (h & 255) as f32]
}

/// Calls `f` for every pixel on all cores. Noise under one level hides banding.
fn paint(w: u32, h: u32, f: impl Fn(f32, f32) -> Rgb + Sync) -> Pixmap {
    let mut pm = Pixmap::new(w, h).unwrap();
    let rows = 16;
    std::thread::scope(|s| {
        for (i, part) in pm.data_mut().chunks_mut((w * 4 * rows) as usize).enumerate().collect::<Vec<_>>().chunks_mut(8).map(|c| c.iter_mut().map(|(i, p)| (*i, std::mem::take(p))).collect::<Vec<_>>()).enumerate() {
            let f = &f;
            s.spawn(move || {
                let _ = i;
                for (n, part) in part {
                    for (j, p) in part.chunks_exact_mut(4).enumerate() {
                        let (x, y) = (j as u32 % w, n as u32 * rows + j as u32 / w);
                        let c = f(x as f32 + 0.5, y as f32 + 0.5);
                        let d = hash(x as i32, y as i32, 7);
                        for k in 0..3 {
                            p[k] = (c[k] + d).clamp(0.0, 255.0) as u8;
                        }
                        p[3] = 255;
                    }
                }
            });
        }
    });
    pm
}

/// The logo over the colours of the logo.
fn seny_night(g: &mut Gfx) -> Pixmap {
    let (w, h) = (3840u32, 2160u32);
    let stops = [(0.0, [1.0, 1.0, 1.0]), (0.30, [5.0, 6.0, 10.0]), (0.55, [18.0, 32.0, 47.0]), (0.78, [31.0, 51.0, 75.0]), (1.0, [84.0, 108.0, 136.0])];
    let (dx, dy) = (17f32.to_radians().sin(), 17f32.to_radians().cos());
    let l = (w as f32 * dx + h as f32 * dy) / 2.0;
    let mut pm = paint(w, h, |x, y| ramp(&stops, ((x - w as f32 / 2.0) * dx + (y - h as f32 / 2.0) * dy) / l * 0.5 + 0.5));
    let k = 620.0 / icons::STAR_W;
    Painter::new(&mut pm, g, 1.0).svg(icons::STAR, (w as f32 - 620.0) / 2.0, (h as f32 - icons::STAR_H * k) / 2.0 - 60.0, k, Some(Col::rgb(0xE6F4FF)), None);
    pm
}

/// Height of a mountain line at `x`, both in shares of the picture.
fn ridge(x: f32, i: f32, freq: f32, base: f32, amp: f32) -> f32 {
    let n = fbm(x * freq + i * 31.7, i * 5.3, 0.0, 7);
    // Folding the noise makes crests instead of hills.
    let crest = 1.0 - (2.0 * n - 1.0).abs() * 1.7;
    base - amp * (0.55 * crest + 0.45 * n)
}

/// Ridges in morning haze.
fn first_light(w: u32, h: u32) -> Pixmap {
    let (fw, fh) = (w as f32, h as f32);
    let sky = [(0.0, rgb(0x0A1220)), (0.22, rgb(0x182A40)), (0.42, rgb(0x46658A)), (0.56, rgb(0xA3B7CB)), (0.66, rgb(0xF0C6A2)), (0.75, rgb(0xF7DDBE))];
    let sun = (0.655, 0.60);
    // Back to front: noise frequency, height, size, colour, colour of the haze at its foot.
    let layers = [
        (2.1, 0.705, 0.20, rgb(0x93A6BB), rgb(0xE9CDB4)), (2.6, 0.77, 0.19, rgb(0x6C86A2), rgb(0xC2BFC2)), (3.1, 0.84, 0.18, rgb(0x46617F), rgb(0x8F9FB3)),
        (3.4, 0.915, 0.17, rgb(0x29405A), rgb(0x566F8C)), (3.9, 1.00, 0.17, rgb(0x14243A), rgb(0x2B435E)), (4.4, 1.10, 0.17, rgb(0x070D17), rgb(0x0D1828)),
    ];
    let lines: Vec<Vec<f32>> = layers.iter().enumerate().map(|(i, l)| (0..=w).map(|x| ridge(x as f32 / fw, i as f32 + 2.0, l.0, l.1, l.2) * fh).collect()).collect();
    // Firs along the two nearest lines.
    let mut lines = lines;
    for (li, step, size) in [(4usize, 15.0f32, 36.0f32), (5, 26.0, 78.0)] {
        let src = lines[li].clone();
        let k = fw / 3840.0;
        let mut x = 0.0;
        let mut n = 0;
        while x < fw {
            let r = hash(n, li as i32, 3);
            let grove = fbm(x / fw * 7.0, li as f32 * 3.0, 0.0, 3);
            let s = size * k * (0.45 + 0.8 * r) * ((grove - 0.36) * 4.0).clamp(0.12, 1.0);
            let foot = src[(x as usize).min(w as usize)];
            let half = s * 0.24;
            for px in (x - half).max(0.0) as usize..((x + half) as usize).min(w as usize) {
                let d = (px as f32 - x).abs() / half;
                // Branches: a saw edge that gets wider towards the foot.
                let saw = ((1.0 - d) * 5.0).fract() * 0.16;
                let top = foot - s * (1.0 - d - saw * (1.0 - d)).max(0.0);
                lines[li][px] = lines[li][px].min(top);
            }
            x += step * k * (0.5 + 1.1 * hash(n, li as i32, 9));
            n += 1;
        }
    }
    paint(w, h, |x, y| {
        let (u, v) = (x / fw, y / fh);
        let mut c = ramp(&sky, v);
        let d = ((u - sun.0) * fw / fh).hypot((v - sun.1) * 1.25);
        let glow = (-d * 3.6).exp();
        c = mix3(c, rgb(0xFFE3BE), (glow * 0.75).min(1.0));
        // Thin clouds, lit from below.
        let cl = (fbm(u * 3.2, v * 17.0, 4.0, 5) - 0.52).max(0.0) * 3.0 * (1.0 - ((v - 0.40).abs() / 0.22)).clamp(0.0, 1.0);
        c = mix3(c, mix3(rgb(0x7F97B1), rgb(0xFFD9B4), (glow * 2.6).min(1.0)), cl.min(0.7));
        // A few stars where the night still holds.
        if v < 0.32 {
            let (sx, sy) = ((x / 9.0) as i32, (y / 9.0) as i32);
            if hash(sx, sy, 1) > 0.9965 {
                let (cx, cy) = ((sx as f32 + 0.2 + 0.6 * hash(sx, sy, 2)) * 9.0, (sy as f32 + 0.2 + 0.6 * hash(sx, sy, 3)) * 9.0);
                let b = (1.7 - (x - cx).hypot(y - cy)).clamp(0.0, 1.0) * hash(sx, sy, 4) * (1.0 - v / 0.32);
                c = mix3(c, rgb(0xE6F4FF), b * 0.9);
            }
        }
        let xi = x as usize;
        for (i, l) in layers.iter().enumerate() {
            let top = lines[i][xi];
            let a = (y - top + 0.5).clamp(0.0, 1.0);
            if a > 0.0 {
                let deep = ((y - top) / (fh * 0.17)).clamp(0.0, 1.0);
                let mut m = mix3(l.3, l.4, deep.powf(1.25) * 0.85);
                m = mix3(m, rgb(0xFFDDB8), glow * 0.42 * (1.0 - i as f32 / 5.5).max(0.0));
                c = mix3(c, m, a);
            }
        }
        c
    })
}

/// Folds of sand under a low moon.
fn dune(w: u32, h: u32) -> Pixmap {
    let fh = h as f32;
    let z = |u: f32, v: f32| {
        let a = fbm(u * 0.9 + 3.1, v * 0.9 + 1.7, 0.0, 3);
        let b = fbm(u * 0.7 - 4.0, v * 1.1 + 8.2, 0.0, 3);
        // Stripes bent by slow noise read as folds.
        let s = (u * 0.75 + v * 2.1 + a * 3.4 + b * 1.6) * 1.55;
        let t = s - s.floor();
        // Gentle on the windy side, steep on the other.
        let fold = if t < 0.76 { (t / 0.76).powf(1.5) } else { 1.0 - ease((t - 0.76) / 0.24) };
        fold * (0.35 + 0.65 * a)
    };
    let tones = [(0.0, rgb(0x04060B)), (0.22, rgb(0x0E1A2A)), (0.45, rgb(0x27405C)), (0.68, rgb(0x6885A3)), (0.86, rgb(0xB7CDE2)), (1.0, rgb(0xEAF5FF))];
    paint(w, h, |x, y| {
        let (u, v) = (x / fh, y / fh);
        let e = 0.0016;
        let c = z(u, v);
        let (dx, dy) = ((z(u + e, v) - c) / e, (z(u, v + e) - c) / e);
        let n = (1.0 + dx * dx * 0.09 + dy * dy * 0.09).sqrt();
        let light = (-dx * 0.3 * 0.55 - dy * 0.3 * -0.62 + 0.56) / n;
        let grain = (hash(x as i32, y as i32, 5) - 0.5) * 0.022;
        ramp(&tones, light * 0.62 + c * 0.32 + 0.02 + grain - (v - 0.45) * 0.16)
    })
}

/// Northern lights over a lake. Loops without a seam.
struct Aurora {
    w: usize,
    h: usize,
    still: Vec<Rgb>,
    shore: Vec<f32>,
    water: f32,
}

impl Aurora {
    fn new(w: usize, h: usize) -> Self {
        let (fw, fh) = (w as f32, h as f32);
        let water = 0.755 * fh;
        let line = |i: f32, freq: f32, base: f32, amp: f32| -> Vec<f32> { (0..w).map(|x| (ridge(x as f32 / fw, i, freq, base, amp) * fh).min(water - 2.0)).collect() };
        let far = line(4.0, 2.6, 0.735, 0.17);
        let mut near = line(11.0, 3.3, 0.785, 0.11);
        // Firs on the near shore.
        let foot = near.clone();
        let (mut x, mut n) = (0.0f32, 0);
        while x < fw {
            let s = 26.0 * (0.35 + 0.85 * hash(n, 5, 3)) * ((fbm(x / fw * 8.0, 2.0, 0.0, 3) - 0.40) * 5.0).clamp(0.0, 1.0);
            for px in (x - s * 0.24).max(0.0) as usize..((x + s * 0.24 + 1.0) as usize).min(w) {
                let d = ((px as f32 - x).abs() / (s * 0.24).max(0.5)).min(1.0);
                near[px] = near[px].min(foot[(x as usize).min(w - 1)] - s * (1.0 - d));
            }
            x += 3.0 + 9.0 * hash(n, 5, 9);
            n += 1;
        }
        let sky = [(0.0, rgb(0x03060D)), (0.45, rgb(0x0A1726)), (0.8, rgb(0x1C3448))];
        let mut still = vec![[0.0; 3]; w * h];
        for (i, p) in still.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let mut c = ramp(&sky, y as f32 / fh);
            let r = hash(x as i32, y as i32, 21);
            if r > 0.9993 {
                c = mix3(c, rgb(0xE6F4FF), (r - 0.9993) * 1400.0 * (1.0 - y as f32 / water).max(0.0));
            }
            // Snow catches a little of the light near the top.
            let deep = ((y as f32 - far[x]) / (fh * 0.10)).clamp(0.0, 1.0);
            let snow = fbm(x as f32 / 38.0 + y as f32 / 60.0, y as f32 / 22.0, 2.0, 4);
            let rock = mix3(mix3(rgb(0x163244), rgb(0x3D7480), ((snow - 0.48) * 5.0).clamp(0.0, 1.0) * (1.0 - deep)), rgb(0x1B3A4A), deep);
            c = mix3(c, rock, (y as f32 - far[x] + 0.5).clamp(0.0, 1.0));
            *p = mix3(c, rgb(0x050C14), (y as f32 - near[x] + 0.5).clamp(0.0, 1.0));
        }
        let shore = near;
        // The far mountains hide the light as well.
        let shore = shore.iter().zip(&far).map(|(a, b)| a.min(*b)).collect();
        Self { w, h, still, shore, water }
    }

    /// `t` runs from 0 to 1 over the whole loop.
    fn frame(&self, t: f32) -> Vec<u8> {
        let (w, h) = (self.w, self.h);
        let (fw, fh) = (w as f32, h as f32);
        let (cy, sy) = ((t * std::f32::consts::TAU).cos() * 0.62, (t * std::f32::consts::TAU).sin() * 0.62);
        // Three curtains. Each column needs its foot, its reach and its brightness.
        let col: Vec<[(f32, f32, f32); 3]> = (0..w)
            .map(|x| {
                let u = x as f32 / fw;
                std::array::from_fn(|k| {
                    let k = k as f32;
                    let o = 40.0 * k;
                    let bend = fbm(u * (1.5 + 0.5 * k) + o, cy + 5.0 + o, sy + 5.0, 4);
                    let foot = (0.30 + 0.13 * k + (bend - 0.5) * (0.62 - 0.1 * k)) * fh;
                    let fine = noise(u * 120.0 + bend * 34.0 + o, cy * 1.8 + 9.0, sy * 1.8 + 9.0);
                    let wide = fbm(u * 3.4 + 7.0 + o, cy * 1.2 + 3.0, sy * 1.2 + 3.0, 3);
                    let on = ((wide - 0.40) * 4.2).clamp(0.0, 1.0);
                    (foot, (0.15 + 0.17 * wide + 0.05 * fine) * fh, on * (0.45 + 0.55 * fine) * [1.0, 0.75, 0.42][k as usize])
                })
            })
            .collect();
        let (green, teal, red) = (rgb(0x3BE8A6), rgb(0x2FA7C4), rgb(0xE8506A));
        let sky = |x: usize, y: f32| -> Rgb {
            let mut add = [0.0f32; 3];
            for (foot, reach, on) in col[x] {
                let d = foot - y;
                let a = if d < 0.0 { (d / (fh * 0.018)).exp() } else { (-d / reach).exp() };
                let up = (d / (reach * 2.6)).clamp(0.0, 1.0);
                let tone = if up < 0.45 { mix3(green, teal, up / 0.45) } else { mix3(teal, red, (up - 0.45) / 0.55) };
                for c in 0..3 {
                    add[c] += tone[c] * a * on * 0.78;
                }
            }
            add
        };
        let mut out = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let yy = y as f32;
                let c = if yy < self.water {
                    let b = self.still[y * w + x];
                    let a = (self.shore[x] - yy + 0.5).clamp(0.0, 1.0);
                    let s = if a > 0.0 { sky(x, yy) } else { [0.0; 3] };
                    // Light mist where land meets water.
                    let mist = (-(self.water - yy) / (fh * 0.03)).exp() * 0.32;
                    let c: Rgb = std::array::from_fn(|i| 255.0 - (255.0 - b[i]) * (1.0 - s[i] * a / 255.0).max(0.0));
                    mix3(c, rgb(0x5F8FA0), mist)
                } else {
                    // The lake: the same sky upside down, squeezed and rippled.
                    let deep = (yy - self.water) / (fh - self.water);
                    let wob = (noise(x as f32 / 90.0, yy / (3.0 + 9.0 * deep), 3.0) - 0.5) * (4.0 + 34.0 * deep);
                    let sway = ((t * std::f32::consts::TAU * 2.0 + yy * 0.16).sin() * (0.6 + 3.0 * deep)) as i32;
                    let mx = (x as i32 + wob as i32 + sway).clamp(0, w as i32 - 1) as usize;
                    let my = (self.water - (yy - self.water) * 3.1 - 1.0).max(0.0);
                    let b = self.still[my as usize * w + mx];
                    let a = (self.shore[mx] - my + 0.5).clamp(0.0, 1.0);
                    let s = sky(mx, my);
                    let k = 0.62 - 0.30 * deep;
                    let c: Rgb = std::array::from_fn(|i| (255.0 - (255.0 - b[i]) * (1.0 - s[i] * a / 255.0).max(0.0)) * k + [2.0, 6.0, 11.0][i]);
                    mix3(c, rgb(0x5F8FA0), (-(yy - self.water) / (fh * 0.012)).exp() * 0.22)
                };
                let d = hash(x as i32, y as i32, 31);
                for i in 0..3 {
                    out[(y * w + x) * 3 + i] = (c[i] + d).clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    }
}

/// The album that the previews pretend to play.
fn cover(w: u32) -> Pixmap {
    let f = w as f32;
    let far: Vec<f32> = (0..=w).map(|x| ridge(x as f32 / f, 21.0, 1.3, 0.80, 0.34) * f).collect();
    let near: Vec<f32> = (0..=w).map(|x| ridge(x as f32 / f, 8.0, 1.7, 1.02, 0.30) * f).collect();
    paint(w, w, |x, y| {
        let (u, v) = (x / f, y / f);
        let mut c = ramp(&[(0.0, rgb(0x0B5A4A)), (0.6, rgb(0x0F7A5F)), (1.0, rgb(0x2C9C78))], v);
        let d = (u - 0.56).hypot(v - 0.42) * f;
        c = mix3(c, rgb(0xF2513F), (0.255 * f - d + 0.5).clamp(0.0, 1.0));
        c = mix3(c, rgb(0x0A3B35), (y - far[x as usize] + 0.5).clamp(0.0, 1.0));
        c = mix3(c, rgb(0x061C1E), (y - near[x as usize] + 0.5).clamp(0.0, 1.0));
        let g = (hash(x as i32, y as i32, 12) - 0.5) * 9.0;
        c.map(|v| v + g)
    })
}

fn main() {
    let to = std::env::args().nth(1).unwrap_or("wallpapers".into());
    if to == "aurora" {
        let (n, cores) = (360usize, std::thread::available_parallelism().map_or(2, |n| n.get()));
        let a = Aurora::new(1920, 1080);
        let mut out = std::io::stdout().lock();
        for first in (0..n).step_by(cores) {
            let fs: Vec<_> = std::thread::scope(|s| {
                let hs: Vec<_> = (first..(first + cores).min(n)).map(|i| { let a = &a; s.spawn(move || a.frame(i as f32 / n as f32)) }).collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            });
            for f in fs {
                out.write_all(&f).unwrap();
            }
        }
        return;
    }
    let mut g = Gfx::new(vec![], false);
    let save = |p: Pixmap, n: &str| p.save_png(format!("{to}/{n}.png")).unwrap();
    save(seny_night(&mut g), "Seny Night");
    save(first_light(3840, 2160), "First Light");
    save(dune(3840, 2160), "Dune");
    save(cover(640), "cover");
    let a = Aurora::new(1920, 1080);
    let f = a.frame(0.0);
    let mut p = Pixmap::new(1920, 1080).unwrap();
    for (o, s) in p.data_mut().chunks_exact_mut(4).zip(f.chunks_exact(3)) {
        o.copy_from_slice(&[s[0], s[1], s[2], 255]);
    }
    save(p, "Aurora");
}
