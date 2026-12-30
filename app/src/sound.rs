//! Turns sound samples into the bars that widgets draw.

use crate::shared::Shared;
use seny_core::data::BANDS;

const N: usize = 2048;

/// Keeps the last moment of sound and measures it.
pub struct Analyser {
    ring: Vec<f32>,
    out: [f32; BANDS],
    win: Vec<f32>,
    hz: f32,
}

impl Analyser {
    pub fn new(hz: f32) -> Self {
        Self { ring: vec![0.0; N], out: [0.0; BANDS], win: (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect(), hz }
    }

    /// Adds mono samples, newest last.
    pub fn push(&mut self, s: impl ExactSizeIterator<Item = f32>) {
        let n = s.len();
        let take = n.min(N);
        self.ring.drain(..take);
        self.ring.extend(s.skip(n - take));
    }

    #[cfg(windows)]
    pub fn silence(&mut self) {
        self.ring.iter_mut().for_each(|v| *v = 0.0);
    }

    /// Measures what was pushed and hands it to the widgets.
    pub fn publish(&mut self, sh: &Shared) {
        let edge = |k: usize| 45.0 * (15_000.0f32 / 45.0).powf(k as f32 / BANDS as f32);
        let mut re: Vec<f32> = self.ring.iter().zip(&self.win).map(|(a, b)| a * b).collect();
        let mut im = vec![0f32; N];
        fft(&mut re, &mut im);
        for (k, o) in self.out.iter_mut().enumerate() {
            let (a, b) = ((edge(k) / self.hz * N as f32) as usize, (edge(k + 1) / self.hz * N as f32).ceil() as usize);
            let (a, b) = (a.clamp(1, N / 2 - 1), b.clamp(2, N / 2));
            let m = (a..b.max(a + 1)).map(|i| (re[i] * re[i] + im[i] * im[i]).sqrt()).fold(0f32, f32::max) / (N as f32 / 4.0);
            // Treble carries less energy; lift it so the right side moves too.
            let db = 20.0 * (m * (1.0 + k as f32 / BANDS as f32 * 3.0) + 1e-7).log10();
            let v = ((db + 58.0) / 52.0).clamp(0.0, 1.0);
            *o += (v - *o) * if v > *o { 0.6 } else { 0.16 };
            if *o < 0.002 {
                *o = 0.0;
            }
        }
        let lv = (self.ring.iter().map(|v| v * v).sum::<f32>() / N as f32).sqrt();
        let mut l = sh.live.lock().unwrap_or_else(|e| e.into_inner());
        l.bands = self.out;
        l.level = (l.level * 0.7 + lv * 0.9).min(1.0);
    }
}

/// In-place radix 2 transform.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut b = n >> 1;
        while j & b != 0 {
            j ^= b;
            b >>= 1;
        }
        j |= b;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (a.cos(), a.sin());
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1f32, 0f32);
            for k in 0..len / 2 {
                let (i, j) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[j] * cr - im[j] * ci, re[j] * ci + im[j] * cr);
                (re[j], im[j]) = (re[i] - tr, im[i] - ti);
                re[i] += tr;
                im[i] += ti;
                (cr, ci) = (cr * wr - ci * wi, cr * wi + ci * wr);
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tone_lands_in_its_band() {
        let sh = Shared::new(std::sync::mpsc::channel().0);
        let mut a = Analyser::new(48_000.0);
        a.push((0..4096).map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin() * 0.5));
        a.publish(&sh);
        let b = sh.live.lock().unwrap().bands;
        let top = b.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).unwrap().0;
        let want = ((1000.0f32 / 45.0).ln() / (15_000.0f32 / 45.0).ln() * BANDS as f32) as usize;
        assert!(top.abs_diff(want) <= 1, "{top} instead of {want}");
    }
}
