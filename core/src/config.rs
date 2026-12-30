//! Everything the settings panel can change. Saved as `config.toml`.

use crate::skin::Opts;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! choice {
    ($n:ident { $($v:ident = $l:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        pub enum $n { $($v),+ }
        impl $n {
            pub const ALL: &'static [$n] = &[$($n::$v),+];
            pub const LABELS: &'static [&'static str] = &[$($l),+];
            pub fn index(self) -> usize { Self::ALL.iter().position(|x| *x == self).unwrap_or(0) }
        }
    };
}

choice!(Fit { Fill = "Fill", Fit = "Fit", Stretch = "Stretch", Center = "Centre" });
choice!(BarMode { Seny = "Seny bar", Windows = "Windows taskbar" });
choice!(Edge { Bottom = "Bottom", Top = "Top", Left = "Left", Right = "Right" });
choice!(Align { Start = "Start", Center = "Centre", End = "End" });
choice!(Shape { Full = "Edge to edge", Floating = "Floating", Compact = "Compact", Mini = "Mini" });
choice!(Backing { Bar = "Bar", Bubbles = "Bubbles", None = "Invisible" });
choice!(Reveal { Bubble = "Bubble", Slide = "Slide", Fade = "Fade" });
choice!(Indicator { Dot = "Dot", Line = "Line", Fill = "Fill" });

impl Bar {
    /// Only as long as what it holds.
    pub fn hugs(&self) -> bool {
        matches!(self.shape, Shape::Compact | Shape::Mini)
    }
    /// Shows the clock, the player and the Wi-Fi and sound button.
    pub fn has_tail(&self) -> bool {
        self.shape != Shape::Mini || self.mini_tail
    }
    /// Going to or from the mini bar brings sizes that suit it, as long as
    /// nobody has picked their own.
    pub fn set_shape(&mut self, s: Shape) {
        let (d, now) = (Bar::default(), (self.size, self.radius, self.icon));
        let mini = (46.0, 40.0, 24.0);
        if s == Shape::Mini && self.shape != Shape::Mini {
            (self.size, self.radius, self.icon) = mini;
        } else if s != Shape::Mini && self.shape == Shape::Mini && now == mini {
            (self.size, self.radius, self.icon) = (d.size, if self.back == Backing::Bubbles { 28.0 } else { d.radius }, d.icon);
        }
        self.shape = s;
    }
    /// The colour on top of the blurred wallpaper: tint, then darker or brighter.
    pub fn colour(&self) -> crate::gfx::Col {
        use crate::gfx::Col;
        let t = Col { a: self.opacity, ..Col::parse(&self.tint).unwrap_or(crate::theme::NIGHT) };
        let o = self.bright.abs() * 0.85;
        let a = 1.0 - (1.0 - t.a) * (1.0 - o);
        let to = if self.bright > 0.0 { Col::rgb(0xFFFFFF) } else { Col::rgb(0) };
        Col { a, ..t.mix(to, if a > 0.0 { o / a } else { 0.0 }) }
    }
    pub fn is_light(&self) -> bool {
        crate::gfx::Col::parse(&self.tint).is_some_and(|c| c.luma() > 0.6)
    }
    pub fn set_light(&mut self, on: bool) {
        let d = Bar::default();
        self.bright = 0.0;
        (self.tint, self.opacity) = if on { ("#E3EAF6".into(), 0.86) } else { (d.tint, d.opacity) };
    }
}

impl Edge {
    pub fn vertical(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Wall {
    pub enabled: bool,
    /// File name inside a wallpapers folder, or a full path.
    pub current: String,
    pub per_display: BTreeMap<String, String>,
    pub fit: Fit,
    pub dim: f32,
    pub volume: f32,
    pub speed: f32,
    pub pause_covered: bool,
    pub pause_battery: bool,
    pub shuffle_minutes: u32,
    /// How the picture gets behind the icons. 0 finds out by itself.
    pub layer: u8,
}

/// Comes with the app, so it can stand in when a chosen file is gone.
pub const DEFAULT_WALLPAPER: &str = "Aurora.mp4";

impl Default for Wall {
    fn default() -> Self {
        Self {
            enabled: true,
            current: DEFAULT_WALLPAPER.into(),
            per_display: BTreeMap::new(),
            fit: Fit::Fill,
            dim: 0.0,
            volume: 0.0,
            speed: 1.0,
            pause_covered: true,
            pause_battery: false,
            shuffle_minutes: 0,
            layer: 0,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub mode: BarMode,
    pub edge: Edge,
    pub align: Align,
    pub shape: Shape,
    pub size: f32,
    pub radius: f32,
    pub margin: f32,
    pub icon: f32,
    pub gap: f32,
    pub tint: String,
    pub opacity: f32,
    pub blur: bool,
    /// 0 to 1.
    pub blur_amount: f32,
    /// -1 black, 0 the tint as it is, 1 white.
    pub bright: f32,
    pub border: f32,
    pub accent: String,
    pub indicator: Indicator,
    /// One bar behind everything, a bubble behind each thing, or nothing at all.
    pub back: Backing,
    /// Things grow a little under the pointer.
    pub swell: bool,
    /// Stay invisible until the pointer comes to the edge.
    pub autohide: bool,
    pub reveal: Reveal,
    /// How close to the edge counts as pointing at it.
    pub zone: f32,
    /// Seconds before it goes away again.
    pub linger: f32,
    /// Maximised windows stop at the bar.
    pub keep_clear: bool,
    pub every_display: bool,
    pub start: bool,
    pub search: bool,
    /// A search box in place of the icon.
    pub search_wide: bool,
    pub tasks: bool,
    pub apps: bool,
    pub media: bool,
    pub quick: bool,
    /// The mini bar holds icons only, unless this is on.
    pub mini_tail: bool,
    pub clock: bool,
    pub seconds: bool,
    pub date: bool,
    pub pins: Vec<String>,
    pub pins_read: bool,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            mode: BarMode::Seny,
            edge: Edge::Bottom,
            align: Align::Center,
            shape: Shape::Floating,
            size: 52.0,
            radius: 18.0,
            margin: 8.0,
            icon: 26.0,
            gap: 4.0,
            tint: "#101C29".into(),
            opacity: 0.62,
            blur: true,
            blur_amount: 0.5,
            bright: 0.0,
            border: 0.22,
            accent: "#E6F4FF".into(),
            indicator: Indicator::Line,
            back: Backing::Bar,
            swell: true,
            autohide: false,
            reveal: Reveal::Bubble,
            zone: 4.0,
            linger: 0.6,
            keep_clear: true,
            every_display: true,
            start: true,
            search: true,
            search_wide: false,
            tasks: false,
            apps: true,
            media: true,
            quick: true,
            mini_tail: false,
            clock: true,
            seconds: false,
            date: true,
            pins: vec![],
            pins_read: false,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Music {
    pub spotify_only: bool,
    pub lyrics: bool,
    /// Seconds. Positive shows lines earlier.
    pub offset: f32,
}

impl Default for Music {
    fn default() -> Self {
        Self { spotify_only: false, lyrics: true, offset: 0.25 }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub h24: bool,
    pub fahrenheit: bool,
    pub city: String,
    pub lat: f64,
    pub lon: f64,
    pub tint: String,
    pub panel_opacity: f32,
    pub startup: bool,
    pub widgets: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            h24: false,
            fahrenheit: false,
            city: String::new(),
            lat: 0.0,
            lon: 0.0,
            tint: "#0B121A".into(),
            panel_opacity: 0.86,
            startup: !crate::MAC,
            widgets: true,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Widget {
    pub id: u32,
    pub skin: String,
    pub display: usize,
    /// Share of the free space to the left and above, 0 to 1.
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub opacity: f32,
    pub hidden: bool,
    pub locked: bool,
    pub on_top: bool,
    pub click_through: bool,
    pub options: Opts,
}

impl Default for Widget {
    fn default() -> Self {
        Self {
            id: 0,
            skin: String::new(),
            display: 0,
            x: 0.5,
            y: 0.5,
            scale: 1.0,
            opacity: 1.0,
            hidden: false,
            locked: false,
            on_top: false,
            click_through: false,
            options: Opts::new(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub wallpaper: Wall,
    pub bar: Bar,
    pub music: Music,
    pub general: General,
    #[serde(rename = "widget")]
    pub widgets: Vec<Widget>,
}

impl Default for Config {
    fn default() -> Self {
        let w = |id, skin: &str, x, y| Widget { id, skin: skin.into(), x, y, ..Default::default() };
        Self {
            wallpaper: Wall::default(),
            bar: Bar::default(),
            music: Music::default(),
            general: General::default(),
            widgets: vec![w(1, "daybreak", 0.5, 0.06), w(2, "nocturne", 0.03, 0.94), w(3, "almanac", 0.975, 0.06)],
        }
    }
}

impl Config {
    pub fn load(text: &str) -> Result<Self, String> {
        let mut c: Config = toml::from_str(text).map_err(|e| e.message().to_string())?;
        c.tidy();
        Ok(c)
    }
    pub fn text(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }
    /// Hand-edited files may hold anything; keep every number usable.
    pub fn tidy(&mut self) {
        let f = |v: &mut f32, lo: f32, hi: f32, d: f32| *v = if v.is_finite() { v.clamp(lo, hi) } else { d };
        let b = &mut self.bar;
        f(&mut b.size, 36.0, 80.0, 52.0);
        f(&mut b.radius, 0.0, 40.0, 18.0);
        f(&mut b.margin, 0.0, 32.0, 8.0);
        f(&mut b.icon, 16.0, 48.0, 26.0);
        f(&mut b.gap, 0.0, 20.0, 4.0);
        f(&mut b.opacity, 0.0, 1.0, 0.62);
        f(&mut b.border, 0.0, 1.0, 0.22);
        f(&mut b.blur_amount, 0.0, 1.0, 0.5);
        f(&mut b.bright, -1.0, 1.0, 0.0);
        f(&mut b.zone, 1.0, 100.0, 4.0);
        f(&mut b.linger, 0.1, 5.0, 0.6);
        let w = &mut self.wallpaper;
        f(&mut w.dim, 0.0, 0.9, 0.0);
        f(&mut w.volume, 0.0, 1.0, 0.0);
        f(&mut w.speed, 0.25, 2.0, 1.0);
        f(&mut self.general.panel_opacity, 0.3, 1.0, 0.86);
        f(&mut self.music.offset, -5.0, 5.0, 0.25);
        let mut seen = vec![];
        for w in &mut self.widgets {
            f(&mut w.x, 0.0, 1.0, 0.5);
            f(&mut w.y, 0.0, 1.0, 0.5);
            f(&mut w.scale, 0.3, 4.0, 1.0);
            f(&mut w.opacity, 0.05, 1.0, 1.0);
            if w.id == 0 || seen.contains(&w.id) {
                w.id = (1..).find(|i| !seen.contains(i)).unwrap_or(1);
            }
            seen.push(w.id);
        }
    }
    pub fn next_id(&self) -> u32 {
        self.widgets.iter().map(|w| w.id).max().unwrap_or(0) + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_and_repair() {
        let c = Config::default();
        assert_eq!(Config::load(&c.text()).unwrap(), c);
        let c = Config::load("[bar]\nsize = 9000\n[[widget]]\nskin='a'\nscale=nan\n[[widget]]\nskin='b'").unwrap();
        assert_eq!(c.bar.size, 80.0);
        assert_eq!(c.widgets[0].scale, 1.0);
        assert_ne!(c.widgets[0].id, c.widgets[1].id);
        assert!(Config::load("bar = 3").is_err());
        // Settings from 1.0 know nothing about bubbles.
        let c = Config::load("[bar]\nsearch = false\nautohide = true\nedge = \"left\"").unwrap();
        let mut b = Bar { opacity: 0.0, ..Bar::default() };
        assert_eq!(b.colour().a, 0.0);
        b.bright = -0.5;
        assert!((b.colour().r, b.colour().g, b.colour().b) == (0, 0, 0) && b.colour().a > 0.4);
        b.bright = 1.0;
        assert!(b.colour().luma() > 0.99);
        assert!(!c.bar.search && c.bar.autohide && c.bar.back == Backing::Bar && c.bar.quick);
    }
}
