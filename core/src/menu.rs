//! Glass context menu.

use crate::gfx::{Col, Gfx, Painter};
use crate::theme::{self as th, t};
use crate::ui::{id, sub, Ui};

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Title(String),
    Item { icon: &'static str, label: String, act: u32, on: bool },
    Sep,
}

pub fn item(icon: &'static str, label: &str, act: u32) -> Entry {
    Entry::Item { icon, label: label.into(), act, on: false }
}

fn eh(e: &Entry) -> f32 {
    match e {
        Entry::Title(_) => 32.0,
        Entry::Item { .. } => 34.0,
        Entry::Sep => 9.0,
    }
}

pub fn size(g: &mut Gfx, v: &[Entry]) -> (f32, f32) {
    let w = v
        .iter()
        .map(|e| match e {
            Entry::Title(s) => g.measure(s, &t(12.5)).0.min(230.0) + 32.0,
            Entry::Item { label, .. } => g.measure(label, &t(13.5)).0 + 72.0,
            Entry::Sep => 0.0,
        })
        .fold(188.0, f32::max);
    (w.min(300.0).ceil(), v.iter().map(eh).sum::<f32>() + 12.0)
}

pub fn draw(p: &mut Painter, ui: &mut Ui, w: f32, h: f32, v: &[Entry]) -> Option<u32> {
    p.glass_logo(0.0, 0.0, w, h, 14.0, Col::rgba(0x0B121A, 0.84), th::EDGE);
    let mut y = 6.0;
    let mut out = None;
    for (i, e) in v.iter().enumerate() {
        let hh = eh(e);
        match e {
            Entry::Title(s) => {
                p.text(s, 16.0, y + 16.0, &t(12.5).mid().max(w - 32.0), th::MUTED);
            }
            Entry::Sep => p.rect(12.0, y + 4.0, w - 24.0, 1.0, 0.0, th::HAIR),
            Entry::Item { icon, label, act, on } => {
                let a = ui.area(sub(id("menu"), i), (6.0, y, w - 12.0, hh));
                p.rect(6.0, y, w - 12.0, hh, 8.0, th::ICE.fade(0.11 * a.glow));
                p.icon(icon, 16.0, y + hh / 2.0 - 8.0, 16.0, th::TEXT2);
                p.text(label, 42.0, y + hh / 2.0, &t(13.5).mid().max(w - 60.0), th::TEXT);
                if *on {
                    p.icon("check", w - 32.0, y + hh / 2.0 - 8.0, 16.0, th::TEXT);
                }
                if a.clicked {
                    out = Some(*act);
                }
            }
        }
        y += hh;
    }
    out
}
