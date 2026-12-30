//! What the background threads and the main loop exchange.

use crate::win::Wake;
use seny_core::data::{Media, Weather, BANDS};
use seny_core::quick::Quick;
use seny_core::tiny_skia::Pixmap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Seconds since start; every thread uses the same clock.
pub fn clock() -> f64 {
    static T: OnceLock<Instant> = OnceLock::new();
    T.get_or_init(Instant::now).elapsed().as_secs_f64()
}

#[derive(Default, Clone)]
pub struct Stats {
    pub cpu: f64,
    pub ram: f64,
    pub ram_used: f64,
    pub ram_total: f64,
    pub disk: f64,
    pub disk_free: f64,
    pub down: f64,
    pub up: f64,
    pub uptime: f64,
    pub battery: f64,
    pub charging: bool,
}

pub struct Live {
    pub stats: Stats,
    pub stats_gen: u64,
    pub volume: f64,
    pub muted: bool,
    pub media: Media,
    pub weather: Weather,
    pub quick: Quick,
    /// Bumped when anything the interface shows has changed.
    pub gen: u64,
    pub bands: [f32; BANDS],
    pub level: f32,
}

pub enum Msg {
    /// An app's name and icon are ready.
    App(String, String, Option<Pixmap>),
    Thumb(String, Pixmap),
    /// Small copy of what a display's wallpaper shows.
    Poster(usize, Pixmap),
    City(String, f64, f64),
    NoCity(String),
    /// Why the wallpaper is not what was asked for.
    WallNote(String),
    Picked(Pick, Vec<PathBuf>),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Wall,
    Skin,
    Font,
}

/// What the interface asks of the music player.
#[derive(Debug, Clone)]
pub enum Player {
    PlayPause,
    Next,
    Prev,
    Seek(f64),
    Shuffle,
    Repeat,
    /// Spotify only, look for lyrics
    Setup(bool, bool),
}

#[derive(Debug, Clone)]
pub enum Vol {
    Set(f32),
    Nudge(f32),
    Mute,
    App(String, f32),
}

#[derive(Debug, Clone)]
pub enum Ctl {
    Brightness(f32),
    Wifi(bool),
    Bluetooth(bool),
    Connect(String),
    Refresh,
    End(u32),
}

pub struct Shared {
    pub live: Mutex<Live>,
    pub wake: Wake,
    /// A visible widget draws the spectrum.
    pub audio: AtomicBool,
    pub quick_open: AtomicBool,
    pub quit: AtomicBool,
    tx: Mutex<Sender<Msg>>,
}

impl Shared {
    pub fn new(tx: Sender<Msg>) -> Self {
        Self {
            live: Mutex::new(Live {
                stats: Stats { battery: -1.0, ..Default::default() },
                stats_gen: 0,
                volume: 0.0,
                muted: false,
                media: Media::default(),
                weather: Weather::default(),
                quick: Quick::default(),
                gen: 0,
                bands: [0.0; BANDS],
                level: 0.0,
            }),
            wake: Wake::new(),
            audio: AtomicBool::new(false),
            quick_open: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            tx: Mutex::new(tx),
        }
    }
    pub fn send(&self, m: Msg) {
        if let Ok(t) = self.tx.lock() {
            let _ = t.send(m);
        }
        self.wake.set();
    }
    /// Changes shared state and wakes the interface.
    pub fn edit(&self, f: impl FnOnce(&mut Live)) {
        let mut l = self.live.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut l);
        l.gen += 1;
        drop(l);
        self.wake.set();
    }
}
