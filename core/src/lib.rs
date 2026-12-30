//! The portable half of Seny UI: drawing, skins, and the interface itself.
//! Nothing in here touches Windows, so every screen can be rendered in tests.

pub mod bar;
pub mod config;
pub mod data;
pub mod expr;
pub mod gfx;
pub mod icons;
pub mod menu;
pub mod panel;
pub mod quick;
pub mod skin;
pub mod theme;
pub mod ui;

pub use tiny_skia;

/// Built for a Mac. Only wording and a few options depend on it.
pub const MAC: bool = cfg!(target_os = "macos");
