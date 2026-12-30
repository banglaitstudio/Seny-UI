//! Colours sampled from the Seny logo: black into deep navy and slate, with the
//! star's ice white as the only bright value.

use crate::gfx::{Col, Ts};

pub const NIGHT: Col = Col::rgb(0x0B121A);
pub const DEEP: Col = Col::rgb(0x07111B);
pub const NAVY: Col = Col::rgb(0x192B3F);
pub const SLATE: Col = Col::rgb(0x2D435B);
pub const STEEL: Col = Col::rgb(0x546C88);
pub const ICE: Col = Col::rgb(0xE6F4FF);

pub const TEXT: Col = ICE;
pub const TEXT2: Col = Col::rgb(0xB1C1D1);
pub const MUTED: Col = Col::rgb(0x93A5B7);
pub const BAD: Col = Col::rgb(0xF07A6E);

/// Surface steps on top of the glass.
pub const CARD: Col = Col::rgba(0xE6F4FF, 0.05);
pub const RAISED: Col = Col::rgba(0xE6F4FF, 0.10);
pub const HAIR: Col = Col::rgba(0xE6F4FF, 0.09);
pub const EDGE: Col = Col::rgba(0xE6F4FF, 0.26);

pub const UI: &str = "Geist";
pub const MONO: &str = "Geist Mono";

pub fn t(size: f32) -> Ts {
    Ts::new(UI, size)
}
