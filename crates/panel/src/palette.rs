//! Colours for every depth.

use crate::filament::{self, Rgb};
use crate::options::Depth;

/// A colour as the terminal gets it: 0xRRGGBB, `INDEX` + number, or the default colour.
pub(crate) type Colour = u32;
pub(crate) const INDEX: Colour = 1 << 24;
pub(crate) const DEFAULT: Colour = u32::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Ink {
    Glass,
    /// Ground of every other octal digit
    Tint,
    Label,
    Line,
    Rust,
    RustSlot,
    Cream,
    CreamSlot,
    Ochre,
    Black,
    Cursor,
}

const GLASS: Rgb = [15.0, 12.0, 10.0];
const LENS: Rgb = [48.0, 36.0, 28.0];

pub(crate) fn ink(depth: Depth, i: Ink) -> Colour {
    let (rgb, c256, c16) = match i {
        Ink::Glass => (rgb(GLASS), 233, -1),
        Ink::Tint => (0x211a14, 235, -1),
        Ink::Label => (0xcfc4ac, 187, 7),
        Ink::Line => (0x5a4a3a, 240, 8),
        Ink::Rust => (0xb85c2c, 130, 1),
        Ink::RustSlot => (0x43200f, 52, 8),
        Ink::Cream => (0xe6ddc8, 253, 7),
        Ink::CreamSlot => (0x4c473d, 238, 8),
        Ink::Ochre => (0xd8932a, 172, 3),
        Ink::Black => (0x1a120c, 233, 0),
        Ink::Cursor => (0xffcf6b, 221, 11),
    };
    match depth {
        Depth::True => rgb,
        Depth::C256 => INDEX + c256,
        Depth::C16 if c16 >= 0 => INDEX + c16 as u32,
        _ => DEFAULT,
    }
}

fn rgb(c: Rgb) -> Colour {
    c.iter().fold(0, |n, v| n << 8 | v.round().clamp(0.0, 255.0) as u32)
}

const TRUE_STEPS: u8 = 24;
const RAMP256: [u32; 12] = [238, 52, 88, 130, 166, 172, 208, 214, 215, 221, 222, 229];
const RAMP16: [u32; 5] = [8, 1, 1, 3, 11];

/// Number of the brightest step of a lamp.
pub(crate) fn steps(depth: Depth) -> u8 {
    match depth {
        Depth::True => TRUE_STEPS,
        Depth::C256 => RAMP256.len() as u8 - 1,
        Depth::C16 | Depth::Mono => 4,
    }
}

pub(crate) fn lamp(depth: Depth, step: u8) -> Colour {
    match depth {
        Depth::True => rgb(filament::lens(LENS, step as f32 / TRUE_STEPS as f32)),
        Depth::C256 => INDEX + RAMP256[step as usize],
        Depth::C16 => INDEX + RAMP16[step as usize],
        Depth::Mono => DEFAULT,
    }
}

/// Light around a lamp, to be added to the glass.
pub(crate) fn halo(t: f32) -> Rgb {
    filament::colour(t).map(|v| v * 0.6 * t.powf(1.6))
}

/// Add light to a true colour.
pub(crate) fn add(ground: Colour, light: Rgb) -> Colour {
    rgb([0, 1, 2].map(|i| (ground >> (16 - 8 * i) & 255) as f32 + light[i]))
}
