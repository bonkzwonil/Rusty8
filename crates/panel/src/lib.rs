//! Front panel of the PDP-8/I in a text terminal, with incandescent lamps.
//!
//! Bytes in, bytes out: the library makes no terminal calls and knows no clock, so it
//! works on the local terminal as well as through a network connection.
//!
//! ```
//! use rusty8_panel::{Area, Options, Panel};
//! use std::time::Duration;
//! # let mut m = rusty8_core::Machine::new(rusty8_core::Model::I);
//! let options = Options::detect(|name| std::env::var(name).ok());
//! let mut panel = Panel::new(options, Area { left: 0, top: 0, width: 80, height: 24 });
//! let (_width, _height) = panel.size(); // the console may use what is left
//! // every panel.interval(), after running the machine with lamps:
//! panel.sync(&mut m);
//! panel.update(&m.lamps.take(), Duration::from_millis(33));
//! let mut out = Vec::new();
//! panel.draw(&mut out); // empty if nothing changed
//! // while the panel has the keyboard:
//! for event in panel.input(b"0200l") {
//!     panel.apply(event, &mut m);
//! }
//! assert_eq!(m.cpu.pc, 0o200);
//! ```

mod control;
pub mod filament;
mod input;
mod layout;
mod options;
mod palette;
mod screen;

pub use control::{Event, Switches};
pub use options::{Depth, Glyphs, Options, Size};

use control::{COUNT, INST, KEY, KEYS, STEP};
use input::{Decoder, Token};
use layout::Layout;
use palette::{Ink, DEFAULT};
use rusty8_core::Machine;
use screen::Cell;
use std::time::Duration;

pub const LAMPS: usize = 96;
/// Ask the terminal for mouse reports as `input` and `split_mouse` read them.
pub const MOUSE_ON: &[u8] = b"\x1b[?1000h\x1b[?1006h";
pub const MOUSE_OFF: &[u8] = b"\x1b[?1006l\x1b[?1000l";

/// Part of the terminal the panel may use; `left` and `top` count from 0.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Area {
    pub left: u16,
    pub top: u16,
    pub width: u16,
    pub height: u16,
}

/// How long a pressed key stays down, in seconds
const PRESS: f32 = 0.15;
/// Steps of the light around a lamp. Few, as each one repaints three cells
const HALO: f32 = 6.0;

pub struct Panel {
    options: Options,
    area: Area,
    layout: Option<Layout>,
    /// Picture without lamps and switches
    base: Vec<Cell>,
    /// Picture the terminal shows; empty = unknown
    shown: Vec<Cell>,
    heat: [f32; LAMPS],
    step: [u8; LAMPS],
    halo: [u8; LAMPS],
    /// Something changed since the last `draw`
    dirty: bool,
    switches: Switches,
    pressed: [f32; COUNT],
    cursor: usize,
    focus: bool,
    decoder: Decoder,
}

impl Panel {
    pub fn new(options: Options, area: Area) -> Self {
        let mut p = Panel {
            options,
            area,
            layout: None,
            base: vec![],
            shown: vec![],
            heat: [0.0; LAMPS],
            step: [0; LAMPS],
            halo: [0; LAMPS],
            dirty: true,
            switches: Switches::default(),
            pressed: [0.0; COUNT],
            cursor: KEYS - 12,
            focus: false,
            decoder: Decoder::default(),
        };
        p.resize(area);
        p
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    pub fn set_options(&mut self, options: Options) {
        self.options = options;
        self.step = [0; LAMPS];
        self.halo = [0; LAMPS];
        self.resize(self.area);
        self.update_steps();
    }

    /// Time between two frames after the `fps` option.
    pub fn interval(&self) -> Duration {
        Duration::from_secs(1) / self.options.fps.max(1)
    }

    /// Width and height in use, at the top left of the area. At least 80 x 17 is needed for
    /// the full panel, 80 x 8 for the compact one, 48 x 8 for registers and switches alone.
    /// In less space there is only a line of text.
    pub fn size(&self) -> (u16, u16) {
        match &self.layout {
            Some(l) => (l.w, l.h),
            None => (self.area.width.min(24), self.area.height.min(1)),
        }
    }

    /// New place or size. The caller clears the terminal if the old picture is in the way.
    pub fn resize(&mut self, area: Area) {
        self.area = area;
        self.layout = Layout::choose(self.options.size, area.width, area.height);
        if let Some(l) = &self.layout {
            self.cursor = self.cursor.min(l.switches.len() - 1);
        }
        self.base = self.paint_base();
        self.redraw();
    }

    /// The next `draw` writes everything, for instance after the terminal was cleared.
    pub fn redraw(&mut self) {
        self.shown.clear();
        self.dirty = true;
    }

    /// Advance the filaments by `dt` with the duty cycles of `Lamps::take`.
    pub fn update(&mut self, duty: &[f32; LAMPS], dt: Duration) {
        for (heat, duty) in self.heat.iter_mut().zip(duty) {
            *heat = filament::heat(*heat, *duty, dt, self.options.calm);
        }
        self.update_steps();
        for p in self.pressed.iter_mut().filter(|p| **p > 0.0) {
            *p -= dt.as_secs_f32();
            self.dirty |= *p <= 0.0;
        }
    }

    fn update_steps(&mut self) {
        // A step changes only when the light is clearly past it, so that a lamp between
        // two steps does not send bytes in every frame.
        let turn = |old: &mut u8, light: f32, play: f32| {
            // the ends are always reached
            let change = (light - *old as f32).abs() > play || (light == 0.0 && *old > 0);
            if change {
                *old = light.round() as u8;
            }
            change
        };
        let steps = palette::steps(self.options.depth) as f32;
        let glow = self.glows();
        for i in 0..LAMPS {
            let t = filament::brightness(self.heat[i]);
            self.dirty |= turn(&mut self.step[i], t * steps, 0.7);
            if glow {
                self.dirty |= turn(&mut self.halo[i], t * HALO, 0.9);
            }
        }
    }

    fn glows(&self) -> bool {
        self.options.glow && self.options.depth == Depth::True
    }

    pub fn switches(&self) -> Switches {
        self.switches
    }

    pub fn set_switches(&mut self, s: Switches) {
        self.dirty |= s != self.switches;
        self.switches = s;
    }

    /// Show the cursor on the switch row and the help line, while `input` gets the keys.
    pub fn set_focus(&mut self, on: bool) {
        self.dirty |= on != self.focus;
        self.focus = on;
        self.decoder.flush();
    }

    /// Take over switches that were set elsewhere, and stop a machine that something else
    /// started although SING STEP or SING INST is set.
    pub fn sync(&mut self, m: &mut Machine) {
        if m.running && self.switches.single() {
            m.key(rusty8_core::panel::Key::Stop);
        }
        self.set_switches(Switches { sr: m.sr & 0o7777, df: m.sw_df & 7, ifl: m.sw_if & 7, ..self.switches });
    }

    /// Do to the machine what an event means.
    pub fn apply(&self, event: Event, m: &mut Machine) {
        self.switches.apply(event, m);
    }

    /// Keys and mouse while the panel has the keyboard. Sequences may come in pieces.
    ///
    /// 0-7 octal digit; left, right, space, up, down: cursor and switch under it;
    /// S start, L load add, D dep, E exam, C cont, H stop, T sing step, I sing inst;
    /// q, Esc, Ctrl-C, Ctrl-E leave.
    pub fn input(&mut self, bytes: &[u8]) -> Vec<Event> {
        let tokens = self.decoder.feed(bytes);
        tokens.into_iter().filter_map(|t| self.token(t)).collect()
    }

    /// Call this when nothing came for about 50 ms after `input`: a single Esc is then the
    /// key, not the beginning of a sequence.
    pub fn input_idle(&mut self) -> Vec<Event> {
        if self.decoder.flush() == [0x1b] { vec![Event::Leave] } else { vec![] }
    }

    /// For the time when something else has the keyboard: takes out mouse reports and
    /// passes all other bytes on to `rest`.
    pub fn split_mouse(&mut self, bytes: &[u8], rest: &mut Vec<u8>) -> Vec<Event> {
        let tokens = self.decoder.split(bytes, rest);
        tokens.into_iter().filter_map(|t| self.token(t)).collect()
    }

    /// Call this when nothing came for a moment after `split_mouse`: passes on a single
    /// Esc that was held back.
    pub fn split_idle(&mut self, rest: &mut Vec<u8>) {
        rest.append(&mut self.decoder.flush());
    }

    fn token(&mut self, t: Token) -> Option<Event> {
        let last = self.layout.as_ref().map_or(KEYS, |l| l.switches.len()) - 1;
        match t {
            Token::Left => self.move_to(self.cursor.saturating_sub(1)),
            Token::Right => self.move_to((self.cursor + 1).min(last)),
            Token::Up | Token::Down => {
                let key = (KEYS..STEP).contains(&self.cursor);
                if key || self.switches.get(self.cursor) != (t == Token::Up) {
                    return self.operate(self.cursor);
                }
            }
            Token::Click(x, y) => {
                let id = self.hit(x, y)?;
                self.move_to(id);
                return self.operate(id);
            }
            Token::Char(c) => match c.to_ascii_lowercase() {
                b'0'..=b'7' => {
                    self.switches.digit(self.cursor, c - b'0');
                    self.dirty = true;
                    return Some(Event::Switches(self.switches));
                }
                b' ' | b'\r' => return self.operate(self.cursor),
                b's' => return self.operate(KEYS),
                b'l' => return self.operate(KEYS + 1),
                b'd' => return self.operate(KEYS + 2),
                b'e' => return self.operate(KEYS + 3),
                b'c' => return self.operate(KEYS + 4),
                b'h' => return self.operate(KEYS + 5),
                b't' => return self.operate(STEP),
                b'i' => return self.operate(INST),
                b'q' | 0x1b | 3 | 5 => return Some(Event::Leave),
                _ => {}
            },
        }
        None
    }

    fn move_to(&mut self, id: usize) {
        self.cursor = id;
        self.dirty = true;
    }

    fn operate(&mut self, id: usize) -> Option<Event> {
        self.dirty = true;
        if let Some(k) = KEY.get(id.wrapping_sub(KEYS)) {
            self.pressed[id] = PRESS;
            return Some(Event::Key(*k));
        }
        self.switches.toggle(id);
        Some(Event::Switches(self.switches))
    }

    /// The switch at a place on the terminal
    fn hit(&self, x: u16, y: u16) -> Option<usize> {
        let l = self.layout.as_ref()?;
        let (x, y) = (x.checked_sub(self.area.left)?, y.checked_sub(self.area.top)?);
        if !(l.switch_y..l.switch_y + l.tall).contains(&y) {
            return None;
        }
        l.switches.iter().position(|s| if l.tall > 1 { s.abs_diff(x) <= 1 } else { x == *s || x == s + 1 })
    }

    /// Append the bytes that bring the terminal up to date. Skipped frames do no harm: if
    /// the last output is still on its way, just call `draw` later.
    pub fn draw(&mut self, out: &mut Vec<u8>) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let new = self.paint();
        let width = self.size().0 as usize;
        screen::diff(out, &self.shown, &new, width, self.area.left, self.area.top, self.options.sync);
        self.shown = new;
    }

    fn ink(&self, i: Ink) -> palette::Colour {
        palette::ink(self.options.depth, i)
    }

    fn paint_base(&self) -> Vec<Cell> {
        let (w, h) = self.size();
        let (w, h) = (w as usize, h as usize);
        let mut cells = vec![Cell { ch: ' ', fg: DEFAULT, bg: self.ink(Ink::Glass) }; w * h];
        let mut put = |x: usize, y: usize, text: &str, fg, bg: Option<Ink>| {
            for (c, ch) in cells.iter_mut().skip(y * w + x).zip(text.chars()) {
                *c = Cell { ch: self.plain(ch), fg: self.ink(fg), bg: bg.map_or(c.bg, |b| self.ink(b)) };
            }
        };
        let Some(l) = &self.layout else {
            put(0, 0, &"panel: window too small "[..w.min(24)], Ink::Label, None);
            return cells;
        };
        if l.tall > 1 {
            let title: String = self.options.title.chars().take(30).collect();
            put(0, 0, &format!("  {title:<78}"), Ink::Cream, Some(Ink::Rust));
            put(0, 1, &"▀".repeat(w), Ink::Ochre, None);
        }
        for t in &l.texts {
            put(t.x as usize, t.y as usize, &t.text, t.ink, None);
        }
        for (x, y) in &l.tints {
            let i = *y as usize * w + *x as usize;
            if matches!(self.options.depth, Depth::True | Depth::C256) {
                cells[i..i + 9].iter_mut().for_each(|c| c.bg = self.ink(Ink::Tint));
            } else if self.options.glyphs != Glyphs::Block {
                // a line on each side of the digit; square lamps leave no room for it
                for i in [i - 1, i + 8].into_iter().filter(|i| i % w > 0) {
                    cells[i] = Cell { ch: self.plain('│'), fg: self.ink(Ink::Line), ..cells[i] };
                }
            }
        }
        cells
    }

    /// Replaces drawing characters if the terminal has only ASCII.
    fn plain(&self, ch: char) -> char {
        match ch {
            '─' if self.options.glyphs == Glyphs::Ascii => '-',
            '│' if self.options.glyphs == Glyphs::Ascii => '|',
            '▀' if self.options.glyphs == Glyphs::Ascii => '=',
            c => c,
        }
    }

    fn paint(&self) -> Vec<Cell> {
        let mut cells = self.base.clone();
        if let Some(l) = &self.layout {
            if self.glows() {
                self.paint_halos(l, &mut cells);
            }
            self.paint_lamps(l, &mut cells);
            self.paint_switches(l, &mut cells);
        }
        cells
    }

    fn paint_halos(&self, l: &Layout, cells: &mut [Cell]) {
        let w = l.w as usize;
        let mut light = vec![[0f32; 3]; cells.len()];
        // compact: the side cells get light from two lamps
        let [side, middle] = if l.tall > 1 { [0.42, 0.75] } else { [0.25, 0.6] };
        for lamp in l.lamps.iter().filter(|p| self.halo[p.index] > 0) {
            let c = palette::halo(self.halo[lamp.index] as f32 / HALO);
            for (x, weight) in [(lamp.x - 1, side), (lamp.x, middle), (lamp.x + 1, side)] {
                let at = &mut light[lamp.y as usize * w + x as usize];
                (0..3).for_each(|i| at[i] += c[i] * weight);
            }
        }
        for (cell, light) in cells.iter_mut().zip(light).filter(|(_, l)| l[0] > 0.0) {
            cell.bg = palette::add(cell.bg, light);
        }
    }

    fn paint_lamps(&self, l: &Layout, cells: &mut [Cell]) {
        let (depth, glyphs) = (self.options.depth, self.options.glyphs);
        for p in &l.lamps {
            let step = self.step[p.index];
            let i = p.y as usize * l.w as usize + p.x as usize;
            let fg = palette::lamp(depth, step);
            let part = step as usize * 4 / palette::steps(depth) as usize;
            let ch = match glyphs {
                _ if depth == Depth::Mono || glyphs == Glyphs::Ascii => ['.', ':', 'o', 'O', '@'][if step > 0 { part.max(1) } else { 0 }],
                Glyphs::Block if l.tall > 1 => '█',
                Glyphs::Block => '■',
                _ if depth == Depth::C16 && step < 2 => ['·', '•'][step as usize],
                _ => '●',
            };
            (cells[i].ch, cells[i].fg) = (ch, fg);
            if ch == '█' {
                (cells[i - 1].ch, cells[i - 1].fg) = ('▐', fg);
                (cells[i + 1].ch, cells[i + 1].fg) = ('▌', fg);
            }
        }
    }

    fn paint_switches(&self, l: &Layout, cells: &mut [Cell]) {
        let w = l.w as usize;
        let ascii = self.options.glyphs == Glyphs::Ascii;
        for (id, x) in l.switches.iter().enumerate() {
            let up = self.switches.get(id) || self.pressed[id] > 0.0;
            let rust = match id {
                0..KEYS => id / 3 % 2 == 0,
                _ => id == KEYS || id >= STEP,
            };
            let (face, slot) = if rust { (Ink::Rust, Ink::RustSlot) } else { (Ink::Cream, Ink::CreamSlot) };
            let (face, slot) = (self.ink(face), self.ink(slot));
            let i = l.switch_y as usize * w + *x as usize;
            let set = |cells: &mut [Cell], i: usize, ch, fg| cells[i] = Cell { ch, fg, ..cells[i] };
            let letter = "SLDECHTI".chars().nth(id.wrapping_sub(KEYS));
            if l.tall > 1 {
                for (line, on) in [(0, up), (1, !up)] {
                    let i = i + line * w;
                    let c = if on { face } else { slot };
                    if ascii {
                        set(cells, i, if on { letter.unwrap_or('#') } else { '.' }, c);
                        continue;
                    }
                    set(cells, i - 1, '▐', c);
                    set(cells, i, '█', c);
                    set(cells, i + 1, '▌', c);
                    if let (Some(ch), true) = (letter, on) {
                        cells[i] = Cell { ch, fg: self.ink(Ink::Black), bg: face };
                    }
                }
            } else {
                set(cells, i, if ascii { ['.', '#'][up as usize] } else { ['▄', '▀'][up as usize] }, face);
                if let Some(k) = letter {
                    set(cells, i + 1, k.to_ascii_lowercase(), self.ink(Ink::Label));
                }
            }
            // below: the octal digits, and the cursor
            let foot = i + l.tall as usize * w;
            if id < KEYS && id % 3 == 1 {
                let v = (0..3).fold(0, |n, k| n << 1 | self.switches.get(id - 1 + k) as u8);
                (cells[foot].ch, cells[foot].fg) = ((b'0' + v) as char, self.ink(Ink::Label));
            }
        }
        if self.focus {
            let i = (l.switch_y + l.tall) as usize * w + l.switches[self.cursor] as usize;
            let reach = (l.tall > 1) as usize;
            for c in &mut cells[i - reach..=i + reach] {
                if self.options.depth == Depth::Mono {
                    c.ch = if c.ch == ' ' { '^' } else { c.ch };
                } else {
                    (c.fg, c.bg) = (self.ink(Ink::Black), self.ink(Ink::Cursor));
                }
            }
            if l.tall > 1 {
                let help = "0-7 digit  arrows+space switch  letters keys  q leave ";
                for (c, ch) in cells[w - help.len()..w].iter_mut().zip(help.chars()) {
                    c.ch = ch;
                }
            }
        }
    }
}
