//! Cells, and the bytes that turn one picture into the next.

use crate::palette::{Colour, DEFAULT, INDEX};
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Cell {
    pub ch: char,
    pub fg: Colour,
    pub bg: Colour,
}

fn sgr(out: &mut Vec<u8>, base: u32, c: Colour) {
    let _ = match c {
        DEFAULT => write!(out, "{}", base + 9),
        c if c >= INDEX + 16 => write!(out, "{};5;{}", base + 8, c - INDEX),
        c if c >= INDEX + 8 => write!(out, "{}", base + 60 + c - INDEX - 8),
        c if c >= INDEX => write!(out, "{}", base + c - INDEX),
        c => write!(out, "{};2;{};{};{}", base + 8, c >> 16, c >> 8 & 255, c & 255),
    };
}

/// Write the cells of `new` that differ from `old`. Both are `width` wide; `left`, `top`
/// is the place of the first cell on the terminal, from 0. Cursor and attributes are
/// saved and restored, nothing is erased or scrolled.
pub(crate) fn diff(out: &mut Vec<u8>, old: &[Cell], new: &[Cell], width: usize, left: u16, top: u16, sync: bool) {
    if old == new {
        return;
    }
    out.extend_from_slice(if sync { b"\x1b[?2026h\x1b7\x1b[m" } else { b"\x1b7\x1b[m" });
    let (mut fg, mut bg) = (DEFAULT, DEFAULT);
    let mut at = None;
    let mut i = 0;
    while i < new.len() {
        if old.get(i) == Some(&new[i]) {
            i += 1;
            continue;
        }
        let (x, y) = (i % width, i / width);
        match at {
            Some(j) if j == i => {}
            Some(j) if j / width == y && j < i => {
                // over a short gap in the present colours it is cheaper to write it again
                let gap = &new[j..i];
                if gap.len() <= 3 && gap.iter().all(|c| c.bg == bg && (c.fg == fg || c.ch == ' ') && c.ch.is_ascii()) {
                    out.extend(gap.iter().map(|c| c.ch as u8));
                } else if gap.len() == 1 {
                    out.extend_from_slice(b"\x1b[C");
                } else {
                    let _ = write!(out, "\x1b[{}C", i - j);
                }
            }
            _ => {
                let _ = write!(out, "\x1b[{};{}H", top as usize + y + 1, left as usize + x + 1);
            }
        }
        let c = new[i];
        let (new_fg, new_bg) = (c.fg != fg && c.ch != ' ', c.bg != bg);
        if new_fg || new_bg {
            out.extend_from_slice(b"\x1b[");
            if new_fg {
                sgr(out, 30, c.fg);
                fg = c.fg;
            }
            if new_bg {
                if new_fg {
                    out.push(b';');
                }
                sgr(out, 40, c.bg);
                bg = c.bg;
            }
            out.push(b'm');
        }
        let _ = write!(out, "{}", c.ch);
        // after the last column the cursor waits at the edge, so do not count on its place
        at = ((i + 1) % width != 0).then_some(i + 1);
        i += 1;
    }
    out.extend_from_slice(if sync { b"\x1b[m\x1b8\x1b[?2026l" } else { b"\x1b[m\x1b8" });
}
