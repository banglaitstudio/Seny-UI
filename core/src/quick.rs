//! The panel behind the combined Wi-Fi, sound and battery button.

use crate::bar::{battery_icon, volume_icon, wifi_icon, Status};
use crate::data::Data;
use crate::gfx::{Col, Painter};
use crate::theme::{self as th, t};
use crate::ui::{id, sub, Ui};
use std::sync::Arc;
use tiny_skia::Pixmap;

pub const W: f32 = 372.0;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Net {
    pub ssid: String,
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
}

#[derive(Clone, Default)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub exe: String,
    pub icon: Option<Arc<Pixmap>>,
    pub mb: f32,
}

#[derive(Clone, Default)]
pub struct AppVol {
    pub id: String,
    pub name: String,
    pub icon: Option<Arc<Pixmap>>,
    pub volume: f32,
}

#[derive(Clone, Default)]
pub struct Quick {
    pub st: Status,
    pub has_wifi: bool,
    pub ssid: String,
    pub nets: Vec<Net>,
    pub bluetooth: Option<bool>,
    pub speaker: String,
    pub brightness: Option<f32>,
    pub apps: Vec<AppVol>,
    pub procs: Vec<Proc>,
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum View {
    #[default]
    Main,
    Wifi,
    Sound,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Wifi(bool),
    Bluetooth(bool),
    Connect(String),
    WifiSettings,
    Volume(f32),
    Mute,
    AppVolume(String, f32),
    Brightness(f32),
    OpenProc(String),
    EndProc(u32),
    Open(&'static str),
    PeekTaskbar,
    Refresh,
}

fn list_rows(q: &Quick) -> usize {
    q.procs.len().clamp(1, 5)
}

pub fn height(v: View, q: &Quick) -> f32 {
    match v {
        View::Main => 300.0 + list_rows(q) as f32 * 40.0,
        View::Wifi => 124.0 + q.nets.len().clamp(2, 7) as f32 * 44.0,
        View::Sound => 204.0 + q.apps.len().clamp(1, 5) as f32 * 56.0,
    }
}

pub fn draw(p: &mut Painter, ui: &mut Ui, h: f32, q: &Quick, d: &Data, v: &mut View, tint: Col) -> Vec<Act> {
    let mut out = vec![];
    p.glass_logo(0.0, 0.0, W, h, 20.0, tint, th::EDGE);
    match *v {
        View::Main => main(p, ui, h, q, d, v, &mut out),
        View::Wifi => {
            head(p, ui, v, "Wi-Fi");
            let mut on = q.st.wifi_on;
            if q.has_wifi && ui.toggle(p, id("wifi-t"), W - 56.0, 26.0, &mut on) {
                out.push(Act::Wifi(on));
            }
            let r = (12.0, 64.0, W - 24.0, h - 124.0);
            let off = ui.scroll(id("nets"), r);
            let mut y = r.1 - off;
            let y0 = y;
            p.layer(r, 1.0, |p| {
                for (i, n) in q.nets.iter().enumerate() {
                    let a = ui.area(sub(id("net"), i), (12.0, y, W - 24.0, 44.0));
                    p.rect(12.0, y + 1.0, W - 24.0, 42.0, 10.0, th::ICE.fade(if n.connected { 0.1 } else { 0.0 } + 0.07 * a.glow));
                    let s = Status { wifi_on: true, online: true, signal: n.signal, wired: false };
                    p.icon(wifi_icon(&s), 24.0, y + 14.0, 16.0, th::TEXT);
                    let sub_ = if n.connected { "Connected" } else if n.known { "Saved" } else if n.secure { "Secured" } else { "Open" };
                    p.text(&n.ssid, 52.0, y + 22.0, &t(13.5).mid().max(200.0), th::TEXT);
                    p.text(sub_, W - 26.0, y + 22.0, &t(12.5).mid().right(), th::MUTED);
                    if a.clicked && !n.connected {
                        out.push(if n.known { Act::Connect(n.ssid.clone()) } else { Act::WifiSettings });
                    }
                    y += 44.0;
                }
                if q.nets.is_empty() {
                    let s = if !q.has_wifi { "No Wi-Fi adapter found" } else if q.st.wifi_on && crate::MAC { "Pick a network in System Settings" } else if q.st.wifi_on { "Looking for networks" } else { "Wi-Fi is off" };
                    p.text(s, W / 2.0, y + 44.0, &t(13.5).mid().center(), th::MUTED);
                }
            });
            ui.end_scroll(p, id("nets"), r, y - y0);
            if ui.button(p, id("wifi-set"), (16.0, h - 48.0, W - 32.0, 34.0), "Network settings", "", false) {
                out.push(Act::Open("ms-settings:network-wifi"));
            }
        }
        View::Sound => {
            head(p, ui, v, "Sound");
            p.text(&q.speaker, 28.0, 76.0, &t(12.5).max(W - 56.0), th::MUTED);
            volume(p, ui, 104.0, d, &mut out);
            p.rect(20.0, 128.0, W - 40.0, 1.0, 0.0, th::HAIR);
            let mut y = 136.0;
            for (i, a) in q.apps.iter().take(5).enumerate() {
                match &a.icon {
                    Some(i) => p.image((**i).as_ref(), 26.0, y + 16.0, 24.0, 24.0, 0.0, 1.0),
                    None => p.icon("volume-1", 30.0, y + 20.0, 16.0, th::TEXT2),
                }
                p.text(&a.name, 64.0, y + 14.0, &t(12.5).mid().max(200.0), th::TEXT2);
                let mut vv = a.volume;
                if ui.slider(p, sub(id("appvol"), i), 64.0, y + 36.0, W - 64.0 - 70.0, &mut vv, 0.0, 1.0, 0.01) {
                    out.push(Act::AppVolume(a.id.clone(), vv));
                }
                p.text(&format!("{}", (a.volume * 100.0).round()), W - 28.0, y + 36.0, &t(12.5).mid().right(), th::MUTED);
                y += 56.0;
            }
            if q.apps.is_empty() {
                p.text(if crate::MAC { "macOS keeps one volume for all apps" } else { "No app is playing sound" }, W / 2.0, y + 28.0, &t(13.5).mid().center(), th::MUTED);
            }
            if ui.button(p, id("snd-set"), (16.0, h - 48.0, W - 32.0, 34.0), "Sound settings", "", false) {
                out.push(Act::Open("ms-settings:sound"));
            }
        }
    }
    out
}

fn head(p: &mut Painter, ui: &mut Ui, v: &mut View, title: &str) {
    if ui.icon_button(p, id("back"), 14.0, 20.0, 32.0, "chevron-left", false) {
        *v = View::Main;
    }
    p.text(title, 54.0, 36.0, &t(16.0).w(500).mid(), th::TEXT);
}

fn volume(p: &mut Painter, ui: &mut Ui, y: f32, d: &Data, out: &mut Vec<Act>) {
    if ui.icon_button(p, id("mute"), 18.0, y - 16.0, 32.0, volume_icon(d), false) {
        out.push(Act::Mute);
    }
    let mut v = d.volume as f32;
    if ui.slider(p, id("vol"), 64.0, y, W - 64.0 - 78.0, &mut v, 0.0, 1.0, 0.01) {
        out.push(Act::Volume(v));
    }
    p.text(&format!("{}", (d.volume * 100.0).round()), W - 46.0, y, &t(12.5).mid().right(), th::TEXT2);
}

fn tile(p: &mut Painter, ui: &mut Ui, key: &str, x: f32, w: f32, icon: &str, title: &str, sub_: &str, on: bool, more: bool) -> (bool, bool) {
    let i = id(key);
    let split = if more { 38.0 } else { 0.0 };
    let a = ui.area(i, (x, 16.0, w - split, 64.0));
    let k = ui.anim(sub(i, 1), on as u8 as f32, 180.0);
    p.rect(x, 16.0, w, 64.0, 14.0, th::ICE.fade(0.07 + 0.05 * a.glow));
    p.circle(x + 30.0, 48.0, 17.0, th::ICE.fade(0.12).mix(th::ICE, k));
    p.icon(icon, x + 21.5, 39.5, 17.0, th::TEXT.mix(th::NIGHT, k));
    let tw = w - 58.0 - split - if more { 0.0 } else { 10.0 };
    p.text(title, x + 57.0, 40.0, &t(13.0).w(500).mid().max(tw), th::TEXT);
    p.text(sub_, x + 57.0, 58.0, &t(12.0).mid().max(tw), th::MUTED);
    let mut m = false;
    if more {
        m = ui.icon_button(p, sub(i, 2), x + w - 34.0, 34.0, 28.0, "chevron-right", false);
    }
    (a.clicked, m)
}

fn main(p: &mut Painter, ui: &mut Ui, h: f32, q: &Quick, d: &Data, v: &mut View, out: &mut Vec<Act>) {
    let (title, s) = if q.st.wired {
        ("Ethernet", "Connected".to_string())
    } else if !q.has_wifi {
        ("Wi-Fi", "No adapter".into())
    } else if !q.st.wifi_on {
        ("Wi-Fi", "Off".into())
    } else if q.ssid.is_empty() {
        ("Wi-Fi", "Not connected".into())
    } else {
        ("Wi-Fi", q.ssid.clone())
    };
    let bt = q.bluetooth.is_some();
    let w1 = if bt { 190.0 } else { W - 32.0 };
    let (c, m) = tile(p, ui, "wifi", 16.0, w1, wifi_icon(&q.st), title, &s, q.st.wired || q.st.wifi_on, true);
    if c {
        if q.has_wifi && !q.st.wired {
            out.push(Act::Wifi(!q.st.wifi_on));
        } else {
            out.push(Act::Open("ms-settings:network"));
        }
    }
    if m {
        *v = View::Wifi;
        out.push(Act::Refresh);
    }
    if let Some(on) = q.bluetooth {
        let ic = if on { "bluetooth" } else { "bluetooth-off" };
        if tile(p, ui, "bt", 214.0, W - 230.0, ic, "Bluetooth", if on { "On" } else { "Off" }, on, false).0 {
            out.push(Act::Bluetooth(!on));
        }
    }
    volume(p, ui, 112.0, d, out);
    if ui.icon_button(p, id("to-sound"), W - 44.0, 98.0, 28.0, "chevron-right", false) {
        *v = View::Sound;
        out.push(Act::Refresh);
    }
    let y = 152.0;
    let mut b = q.brightness.unwrap_or(0.0);
    p.icon("sun", 26.0, y - 8.0, 16.0, th::MUTED);
    if q.brightness.is_some() {
        if ui.slider(p, id("bright"), 64.0, y, W - 64.0 - 78.0, &mut b, 0.0, 1.0, 0.01) {
            out.push(Act::Brightness(b));
        }
        p.text(&format!("{}", (b * 100.0).round()), W - 46.0, y, &t(12.5).mid().right(), th::TEXT2);
    } else {
        p.text("This display does not allow software brightness", 64.0, y, &t(12.5).mid(), th::MUTED);
    }
    p.rect(20.0, 180.0, W - 40.0, 1.0, 0.0, th::HAIR);
    p.text("Running in the background", 28.0, 204.0, &t(13.0).w(500).mid(), th::TEXT2);
    p.text(&format!("{}", q.procs.len()), W - 28.0, 204.0, &t(12.5).mid().right(), th::MUTED);
    let r = (12.0, 220.0, W - 24.0, list_rows(q) as f32 * 40.0);
    let off = ui.scroll(id("procs"), r);
    p.layer(r, 1.0, |p| {
        for (i, pr) in q.procs.iter().enumerate() {
            let y = r.1 - off + i as f32 * 40.0;
            if y < r.1 - 40.0 || y > r.1 + r.3 {
                continue;
            }
            let k = sub(id("proc"), pr.pid as usize);
            let close = (W - 48.0, y + 6.0, 28.0, 28.0);
            let over_x = ui.inp.x >= close.0;
            let a = ui.area(k, (12.0, y, W - 24.0, 40.0));
            p.rect(12.0, y + 1.0, W - 24.0, 38.0, 10.0, th::ICE.fade(0.08 * a.glow));
            match &pr.icon {
                Some(i) => p.image((**i).as_ref(), 26.0, y + 10.0, 20.0, 20.0, 0.0, 1.0),
                None => p.icon("app-window", 28.0, y + 12.0, 16.0, th::TEXT2),
            }
            p.text(&pr.name, 58.0, y + 20.0, &t(13.5).mid().max(196.0), th::TEXT);
            if a.hover {
                p.rect(close.0, close.1, 28.0, 28.0, 7.0, th::ICE.fade(if over_x { 0.16 } else { 0.0 }));
                p.icon("x", close.0 + 6.0, close.1 + 6.0, 16.0, if over_x { th::BAD } else { th::MUTED });
            } else {
                p.text(&format!("{:.0} MB", pr.mb), W - 28.0, y + 20.0, &t(12.5).mid().right(), th::MUTED);
            }
            if a.clicked {
                out.push(if over_x { Act::EndProc(pr.pid) } else { Act::OpenProc(pr.exe.clone()) });
            }
        }
        if q.procs.is_empty() {
            p.text("Nothing in the background", W / 2.0, r.1 + 20.0, &t(13.5).mid().center(), th::MUTED);
        }
    });
    ui.end_scroll(p, id("procs"), r, q.procs.len() as f32 * 40.0);
    let fy = h - 72.0;
    p.rect(20.0, fy + 8.0, W - 40.0, 1.0, 0.0, th::HAIR);
    let y = fy + 40.0;
    // The three buttons name themselves on the left while pointed at.
    let names = if crate::MAC { ["Activity Monitor", "Show the Dock", "System Settings"] } else { ["Task Manager", "Show the Windows taskbar", "Windows settings"] };
    let hint = [(names[0], W - 120.0), (names[1], W - 84.0), (names[2], W - 48.0)]
        .into_iter()
        .find(|b| ui.inp.inside && ui.inp.x >= b.1 && ui.inp.x < b.1 + 32.0 && (ui.inp.y - y).abs() < 16.0);
    if let Some((s, _)) = hint {
        p.text(s, 28.0, y, &t(13.0).mid(), th::TEXT2);
    } else if d.battery >= 0.0 {
        p.icon(battery_icon(d), 26.0, y - 9.0, 18.0, th::TEXT2);
        let s = format!("{}%{}", (d.battery * 100.0).round(), if d.charging { ", charging" } else { "" });
        p.text(&s, 54.0, y, &t(13.0).mid(), th::TEXT2);
    } else {
        p.text(&d.now.format("%A %-d %B").to_string(), 28.0, y, &t(13.0).mid(), th::TEXT2);
    }
    if ui.icon_button(p, id("win-set"), W - 48.0, y - 16.0, 32.0, "settings", false) {
        out.push(Act::Open("ms-settings:"));
    }
    if ui.icon_button(p, id("peek"), W - 84.0, y - 16.0, 32.0, "panel-bottom", false) {
        out.push(Act::PeekTaskbar);
    }
    if ui.icon_button(p, id("tm"), W - 120.0, y - 16.0, 32.0, "cpu", false) {
        out.push(Act::Open("taskmgr"));
    }
}
