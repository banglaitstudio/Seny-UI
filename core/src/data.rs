//! Everything widgets can show, gathered in one snapshot.

use chrono::{Datelike, NaiveDateTime, Timelike};
use std::collections::VecDeque;
use std::sync::Arc;
use tiny_skia::Pixmap;

pub const BANDS: usize = 64;

#[derive(Clone, Default)]
pub struct Lyric {
    pub at: f64,
    pub text: String,
}

#[derive(Clone, Default)]
pub struct Media {
    pub present: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    /// Position in seconds at `stamp`.
    pub position: f64,
    /// Clock reading (seconds) when `position` was true.
    pub stamp: f64,
    pub shuffle: bool,
    pub repeat: u8,
    pub cover: Option<Arc<Pixmap>>,
    pub lyrics: Arc<Vec<Lyric>>,
    /// "", "loading", "synced", "none"
    pub lyrics_state: &'static str,
    pub app: String,
}

impl Media {
    pub fn pos(&self, clock: f64) -> f64 {
        let p = if self.playing { self.position + (clock - self.stamp).max(0.0) } else { self.position };
        if self.duration > 0.0 { p.clamp(0.0, self.duration) } else { p.max(0.0) }
    }
    /// Index of the line being sung, or `None` before the first one.
    pub fn line(&self, t: f64) -> Option<usize> {
        self.lyrics.partition_point(|l| l.at <= t).checked_sub(1)
    }
}

#[derive(Clone, Default, Debug)]
pub struct Weather {
    pub ok: bool,
    pub city: String,
    pub temp: f64,
    pub feels: f64,
    pub hi: f64,
    pub lo: f64,
    pub humidity: f64,
    pub wind: f64,
    pub code: i32,
    pub day: bool,
    /// Minutes after midnight.
    pub sunrise: f64,
    pub sunset: f64,
}

impl Weather {
    pub fn text(&self) -> &'static str {
        match self.code {
            0 => "Clear",
            1 => "Mostly clear",
            2 => "Partly cloudy",
            3 => "Overcast",
            45 | 48 => "Fog",
            51..=57 => "Drizzle",
            61..=67 => "Rain",
            71..=77 => "Snow",
            80..=82 => "Showers",
            85 | 86 => "Snow showers",
            95..=99 => "Thunderstorm",
            _ => "Cloudy",
        }
    }
    pub fn icon(&self) -> &'static str {
        match (self.code, self.day) {
            (0 | 1, true) => "sun",
            (0 | 1, false) => "moon",
            (2, true) => "cloud-sun",
            (2, false) => "cloud-moon",
            (45 | 48, _) => "cloud-fog",
            (51..=57, _) => "cloud-drizzle",
            (61..=67 | 80..=82, _) => "cloud-rain",
            (71..=77 | 85 | 86, _) => "cloud-snow",
            (95..=99, _) => "cloud-lightning",
            _ => "cloud",
        }
    }
}

#[derive(Clone)]
pub struct Data {
    pub now: NaiveDateTime,
    /// Seconds since the app started, for smooth motion.
    pub clock: f64,
    pub h24: bool,
    pub fahrenheit: bool,
    pub cpu: f64,
    pub ram: f64,
    pub ram_used: f64,
    pub ram_total: f64,
    pub disk: f64,
    pub disk_free: f64,
    pub down: f64,
    pub up: f64,
    pub uptime: f64,
    /// 0 to 1, or -1 without a battery.
    pub battery: f64,
    pub charging: bool,
    pub volume: f64,
    pub muted: bool,
    pub user: String,
    pub media: Media,
    pub lyric_offset: f64,
    pub weather: Weather,
    pub bands: [f32; BANDS],
    pub level: f32,
    pub hist_cpu: VecDeque<f32>,
    pub hist_down: VecDeque<f32>,
}

impl Default for Data {
    fn default() -> Self {
        Self {
            now: chrono::Local::now().naive_local(),
            clock: 0.0,
            h24: false,
            fahrenheit: false,
            cpu: 0.0,
            ram: 0.0,
            ram_used: 0.0,
            ram_total: 0.0,
            disk: 0.0,
            disk_free: 0.0,
            down: 0.0,
            up: 0.0,
            uptime: 0.0,
            battery: -1.0,
            charging: false,
            volume: 0.0,
            muted: false,
            user: String::new(),
            media: Media::default(),
            lyric_offset: 0.0,
            weather: Weather::default(),
            bands: [0.0; BANDS],
            level: 0.0,
            hist_cpu: VecDeque::new(),
            hist_down: VecDeque::new(),
        }
    }
}

pub fn mmss(t: f64) -> String {
    let t = t.max(0.0) as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}

pub fn rate(b: f64) -> String {
    if b >= 1e6 {
        format!("{:.1} MB/s", b / 1e6)
    } else {
        format!("{:.0} KB/s", b / 1e3)
    }
}

pub fn month_days(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    chrono::NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt()).map_or(30, |d| d.day())
}

/// "twenty past nine", "quarter to four"
pub fn time_words(h: u32, m: u32) -> String {
    const N: [&str; 30] = [
        "", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
        "thirteen", "fourteen", "quarter", "sixteen", "seventeen", "eighteen", "nineteen", "twenty", "twenty one",
        "twenty two", "twenty three", "twenty four", "twenty five", "twenty six", "twenty seven", "twenty eight",
        "twenty nine",
    ];
    let name = |h: u32| match h % 24 {
        0 => "midnight",
        12 => "noon",
        h => N[(h % 12) as usize],
    };
    match m {
        0 if h % 12 == 0 => name(h).to_string(),
        0 => format!("{} o'clock", name(h)),
        30 => format!("half past {}", name(h)),
        1..=29 => format!("{} past {}", N[m as usize], name(h)),
        _ => format!("{} to {}", N[(60 - m) as usize], name(h + 1)),
    }
}

impl Data {
    pub fn temp(&self, c: f64) -> f64 {
        if self.fahrenheit { c * 9.0 / 5.0 + 32.0 } else { c }
    }
    pub fn hour_text(&self) -> String {
        if self.h24 { format!("{:02}", self.now.hour()) } else { format!("{}", self.now.hour12().1) }
    }
    pub fn day_fraction(&self) -> f64 {
        self.now.num_seconds_from_midnight() as f64 / 86400.0
    }
    pub fn lyric_time(&self) -> f64 {
        self.media.pos(self.clock) + self.lyric_offset
    }

    /// A filled-in snapshot for the gallery previews.
    pub fn demo(cover: Option<Arc<Pixmap>>) -> Self {
        let mut d = Data::default();
        // The words are ours, written for the preview.
        let words = [
            (14.0, "Headlights drift along the ridge"),
            (19.0, "The mountain keeps the last of the sun"),
            (24.0, "We left the radio talking to itself"),
            (29.5, "And the whole road hummed along"),
            (35.0, "Nobody asked how far to go"),
        ];
        d.media = Media {
            present: true,
            playing: true,
            title: "Slow Ridge".into(),
            artist: "Kite Harbor".into(),
            album: "Prefecture Roads".into(),
            duration: 214.0,
            position: 26.2,
            stamp: 0.0,
            cover,
            lyrics: Arc::new(words.iter().map(|w| Lyric { at: w.0, text: w.1.into() }).collect()),
            lyrics_state: "synced",
            app: "Spotify".into(),
            ..Default::default()
        };
        d.weather = Weather {
            ok: true, city: "Dhaka".into(), temp: 21.0, feels: 21.0, hi: 26.0, lo: 14.0, humidity: 58.0, wind: 9.0,
            code: 1, day: true, sunrise: 399.0, sunset: 1041.0,
        };
        d.cpu = 0.34;
        d.ram = 0.61;
        d.ram_used = 9.8;
        d.ram_total = 16.0;
        d.disk = 0.47;
        d.disk_free = 252.0;
        d.down = 2.4e6;
        d.up = 3.1e5;
        d.battery = 0.82;
        d.volume = 0.6;
        d.uptime = 15840.0;
        for i in 0..BANDS {
            let x = i as f64 / BANDS as f64;
            let v = (1.0 - x).powf(0.8) * (0.35 + 0.65 * crate::expr::rnd(i as f64 * 1.7)) + 0.06;
            d.bands[i] = v as f32;
        }
        d.level = 0.45;
        for i in 0..60 {
            d.hist_cpu.push_back((0.2 + 0.35 * crate::expr::rnd(i as f64)) as f32);
            d.hist_down.push_back((0.1 + 0.7 * crate::expr::rnd(i as f64 + 9.0)) as f32);
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words() {
        assert_eq!(time_words(15, 15), "quarter past three");
        assert_eq!(time_words(23, 40), "twenty to midnight");
        assert_eq!(time_words(11, 30), "half past eleven");
        assert_eq!(time_words(0, 0), "midnight");
        assert_eq!(time_words(12, 59), "one to one");
        assert_eq!(time_words(9, 0), "nine o'clock");
    }
    #[test]
    fn lyric_lookup() {
        let d = Data::demo(None);
        assert_eq!(d.media.line(0.0), None);
        assert_eq!(d.media.line(19.0), Some(1));
        assert_eq!(d.media.line(999.0), Some(4));
    }
    #[test]
    fn months() {
        assert_eq!(month_days(2028, 2), 29);
        assert_eq!(month_days(2026, 12), 31);
    }
}
