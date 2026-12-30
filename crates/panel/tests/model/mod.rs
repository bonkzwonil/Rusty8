//! Enough of a terminal to check what the panel sends.

pub const DEFAULT: u32 = u32::MAX;
/// Added to the numbers of the 256 colours; true colours are 0xRRGGBB
pub const INDEX: u32 = 1 << 24;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub ch: char,
    pub fg: u32,
    pub bg: u32,
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
    /// Cells written to since the beginning
    pub touched: Vec<bool>,
    /// Column, row, foreground, background
    pub state: (usize, usize, u32, u32),
    saved: (usize, usize, u32, u32),
}

impl Screen {
    pub fn new(w: usize, h: usize) -> Self {
        let blank = Cell { ch: ' ', fg: DEFAULT, bg: DEFAULT };
        let state = (0, 0, DEFAULT, DEFAULT);
        Screen { w, h, cells: vec![blank; w * h], touched: vec![false; w * h], state, saved: state }
    }

    /// Panics at anything the panel must not send.
    pub fn write(&mut self, bytes: &[u8]) {
        let text = std::str::from_utf8(bytes).expect("UTF-8");
        let mut it = text.chars();
        while let Some(c) = it.next() {
            if c != '\x1b' {
                assert!(!c.is_control(), "control character {c:?}");
                let (x, y, fg, bg) = self.state;
                assert!(x < self.w && y < self.h, "{c:?} at {x},{y} outside {}x{}", self.w, self.h);
                // the foreground of a blank cannot be seen
                let fg = if c == ' ' { DEFAULT } else { fg };
                self.cells[y * self.w + x] = Cell { ch: c, fg, bg };
                self.touched[y * self.w + x] = true;
                self.state.0 += 1;
                continue;
            }
            match it.next().unwrap() {
                '7' => self.saved = self.state,
                '8' => self.state = self.saved,
                '[' => {
                    let mut par = String::new();
                    let end = loop {
                        match it.next().unwrap() {
                            c if c.is_ascii_alphabetic() => break c,
                            c => par.push(c),
                        }
                    };
                    self.sequence(&par, end);
                }
                c => panic!("ESC {c}"),
            }
        }
    }

    fn sequence(&mut self, par: &str, end: char) {
        let n: Vec<u32> = par.split(';').map(|p| p.parse().unwrap_or(0)).collect();
        match end {
            'H' => (self.state.0, self.state.1) = (n[1] as usize - 1, n[0] as usize - 1),
            'C' => self.state.0 += n[0].max(1) as usize,
            'h' | 'l' if par == "?2026" => {}
            'm' => {
                let mut n = n.into_iter();
                while let Some(p) = n.next() {
                    let mut wide = || match n.next() {
                        Some(5) => INDEX + n.next().unwrap(),
                        Some(2) => (0..3).fold(0, |c, _| c << 8 | n.next().unwrap()),
                        x => panic!("colour {x:?}"),
                    };
                    match p {
                        0 => (self.state.2, self.state.3) = (DEFAULT, DEFAULT),
                        30..=37 => self.state.2 = INDEX + p - 30,
                        90..=97 => self.state.2 = INDEX + p - 82,
                        38 => self.state.2 = wide(),
                        39 => self.state.2 = DEFAULT,
                        40..=47 => self.state.3 = INDEX + p - 40,
                        100..=107 => self.state.3 = INDEX + p - 92,
                        48 => self.state.3 = wide(),
                        49 => self.state.3 = DEFAULT,
                        _ => panic!("SGR {p}"),
                    }
                }
            }
            _ => panic!("ESC [ {par} {end}"),
        }
    }
}
