//! Where everything is. All arrangements have the switches below their lamps.

use crate::control::KEYS;
use crate::options::Size;
use crate::palette::Ink;

pub(crate) struct Lamp {
    /// Place in the lamp array of the core: row * 12 + column
    pub index: usize,
    pub x: u16,
    pub y: u16,
}

pub(crate) struct Text {
    pub x: u16,
    pub y: u16,
    pub text: String,
    pub ink: Ink,
}

pub(crate) struct Layout {
    pub w: u16,
    pub h: u16,
    pub lamps: Vec<Lamp>,
    pub texts: Vec<Text>,
    /// Lines a switch takes
    pub tall: u16,
    pub switch_y: u16,
    /// Octal digits of lamps that get a lighter ground: first column, line
    pub tints: Vec<(u16, u16)>,
    /// Middle column of each switch, by its number
    pub switches: Vec<u16>,
}

const REGISTERS: [(&str, &str); 5] = [
    ("PC", "PROGRAM COUNTER"), ("MA", "MEMORY ADDRESS"), ("MB", "MEMORY BUFFER"),
    ("AC", "ACCUMULATOR"), ("MQ", "MULTIPLIER QUOTIENT"),
];
const INSTRUCTIONS: [&str; 8] = ["AND", "TAD", "ISZ", "DCA", "JMS", "JMP", "IOT", "OPR"];
const STATES: [&str; 6] = ["FETCH", "EXECUTE", "DEFER", "WORD CT", "CUR ADR", "BREAK"];
const STATUS: [&str; 3] = ["ION", "PAUSE", "RUN"];
const KEY_NAMES: [&str; 8] = ["START", "LOAD", "DEP", "EXAM", "CONT", "STOP", "STEP", "INST"];

const DF: usize = 7 * 12;
const LINK: usize = 7 * 12 + 6;
const SC: usize = 6 * 12 + 5;
const INST: usize = 5 * 12;
const STATE: usize = 5 * 12 + 8;
const ION: usize = 6 * 12 + 2;

impl Layout {
    /// The best arrangement for the space, or none if even the smallest does not fit.
    pub fn choose(size: Size, w: u16, h: u16) -> Option<Self> {
        if h < 8 || w < 48 {
            None
        } else if w < 80 {
            Some(Self::compact(48))
        } else if h < 17 || size == Size::Compact {
            Some(Self::compact(80))
        } else {
            Some(Self::full())
        }
    }

    fn empty(w: u16, h: u16) -> Self {
        Layout { w, h, lamps: vec![], texts: vec![], tints: vec![], tall: 1, switch_y: 0, switches: vec![] }
    }

    fn text(&mut self, x: u16, y: u16, text: &str, ink: Ink) {
        self.texts.push(Text { x, y, text: text.into(), ink });
    }

    fn lamp(&mut self, index: usize, x: u16, y: u16) {
        self.lamps.push(Lamp { index, x, y });
    }

    fn column(&mut self, x: u16, y: u16, first: usize, names: &[&str]) {
        for (i, name) in names.iter().enumerate() {
            self.lamp(first + i, x, y + i as u16);
            self.text(x + 2, y + i as u16, name, Ink::Label);
        }
    }

    /// 18 columns of three cells as on the machine: DF and IF, LINK and SC on the left of
    /// the registers.
    fn full() -> Self {
        let mut l = Self::empty(80, 17);
        let x = |col: usize| 2 + 3 * col as u16;
        for (r, (_, name)) in REGISTERS.iter().enumerate() {
            let y = 2 + 2 * r as u16;
            l.heading(x(6), y, 12, name);
            (0..12).for_each(|i| l.lamp(r * 12 + i, x(6 + i), y + 1));
            l.tints.extend([(x(6) - 1, y + 1), (x(12) - 1, y + 1)]);
        }
        for (f, name) in ["DATA FLD", "INST FLD"].iter().enumerate() {
            l.heading(x(f * 3), 2, 3, name);
            l.heading(x(f * 3), 13, 3, name);
        }
        (0..6).for_each(|i| l.lamp(DF + i, x(i), 3));
        l.tints.push((x(0) - 1, 3));
        l.heading(x(5), 8, 1, "LINK");
        l.lamp(LINK, x(5), 9);
        l.heading(x(1), 10, 5, "STEP COUNTER");
        (0..5).for_each(|i| l.lamp(SC + i, x(1 + i), 11));
        l.column(57, 3, INST, &INSTRUCTIONS);
        l.column(63, 3, STATE, &STATES);
        l.column(73, 3, ION, &STATUS);
        l.heading(x(6), 13, 12, "SWITCH REGISTER");
        l.switches = (0..KEYS).map(x).chain((0..8).map(|i| 57 + 3 * i)).collect();
        l.switch_y = 14;
        l.tall = 2;
        // key names take turns above and below, there are only three cells for each
        for (i, name) in KEY_NAMES.iter().enumerate() {
            l.text(57 + 3 * i as u16 - name.len() as u16 / 2, if i % 2 == 0 { 13 } else { 16 }, name, Ink::Label);
        }
        l
    }

    /// Name over a row of lamps, with a line over the outer octal digits. `x`: first lamp
    fn heading(&mut self, x: u16, y: u16, lamps: u16, name: &str) {
        let (x, w) = (x - 1, lamps * 3);
        if lamps % 3 == 0 {
            // the names of the long rows cover the middle
            let ends = if lamps > 3 { vec![0, lamps / 3 - 1] } else { vec![] };
            ends.into_iter().for_each(|g| self.text(x + 9 * g + 1, y, "───────", Ink::Line));
        }
        let padded = if lamps > 3 { format!(" {name} ") } else { name.to_string() };
        let n = padded.len() as u16;
        self.text((x + w / 2).saturating_sub(n / 2), y, &padded, Ink::Label);
    }

    /// Lamps two cells apart, one line for each register.
    fn compact(w: u16) -> Self {
        let mut l = Self::empty(w, 8);
        let left = |i: usize| 4 + 2 * i as u16 + (i / 3) as u16;
        let right = |i: usize| 21 + 2 * i as u16 + (i / 3) as u16;
        for (r, (name, _)) in REGISTERS.iter().enumerate() {
            l.text(18, r as u16, name, Ink::Label);
            (0..12).for_each(|i| l.lamp(r * 12 + i, right(i), r as u16));
        }
        l.text(0, 0, "FLD", Ink::Label);
        l.text(left(0), 5, "DATA", Ink::Label);
        l.text(left(3), 5, "INST", Ink::Label);
        (0..6).for_each(|i| l.lamp(DF + i, left(i), 0));
        l.text(1, 3, "LINK", Ink::Label);
        l.lamp(LINK, left(5), 3);
        l.text(1, 4, "SC", Ink::Label);
        (0..5).for_each(|i| l.lamp(SC + i, left(1 + i), 4));
        l.text(1, 6, "SW", Ink::Label);
        l.text(18, 6, "SR", Ink::Label);
        l.switch_y = 6;
        l.switches = (0..6).map(left).chain((0..12).map(right)).collect();
        if w >= 80 {
            l.column(49, 0, INST, &INSTRUCTIONS[..4]);
            l.column(55, 0, INST + 4, &INSTRUCTIONS[4..]);
            l.column(61, 0, STATE, &STATES[..3]);
            l.column(71, 0, STATE + 3, &STATES[3..]);
            (0..3).for_each(|i| {
                let x = 61 + [0, 6, 14][i as usize];
                l.lamp(ION + i, x, 4);
                l.text(x + 2, 4, STATUS[i], Ink::Label);
            });
            for (i, name) in KEY_NAMES.iter().enumerate() {
                let x = 48 + 4 * i as u16;
                l.switches.push(x + 1);
                l.text(x, if i % 2 == 0 { 5 } else { 7 }, name, Ink::Label);
            }
        }
        l
    }
}
