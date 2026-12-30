//! Front panel: lamps and keys.
//!
//! The lamps keep the time each one was lit, so a frontend gets true duty cycles.
//! Rows and columns are those of the PiDP-8/I panel, bit 11 = leftmost lamp:
//!
//! | row | lamps |
//! |---|---|
//! | 0-4 | PC, MA, MB, AC, MQ |
//! | 5 | AND TAD ISZ DCA JMS JMP IOT OPR FETCH EXECUTE DEFER WORD-COUNT |
//! | 6 | CURRENT-ADDRESS BREAK ION PAUSE RUN SC0-SC4 (two unused) |
//! | 7 | DF0-2 IF0-2 LINK (five unused) |

use crate::cpu::{Cpu, Machine, MASK};

pub const ROWS: usize = 8;
pub const COLS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    Fetch,
    Defer,
    Execute,
    /// IOT pause of the 8/I
    Pause,
    WordCount,
    CurrentAddress,
    Break,
    /// No cycle since a panel key was used
    #[default]
    Rest,
}

pub struct Lamps {
    /// How long each row showed each value, separately for its left and right six lamps.
    /// So a memory cycle costs two additions per row; `take` finds the single lamps.
    shown: [[[u32; 64]; 2]; ROWS],
    total: u32,
}

impl Default for Lamps {
    fn default() -> Self {
        Self::new()
    }
}

impl Lamps {
    pub fn new() -> Self {
        Lamps { shown: [[[0; 64]; 2]; ROWS], total: 0 }
    }

    /// The eight lamp rows for a processor state.
    pub fn rows(c: &Cpu, st: State, run: bool) -> [u16; ROWS] {
        let major = match st {
            State::Fetch => 0o10,
            State::Execute => 0o4,
            State::Defer => 0o2,
            State::WordCount => 0o1,
            _ => 0,
        };
        let r6 = ((st == State::CurrentAddress) as u16) << 11
            | ((st == State::Break) as u16) << 10
            | (c.ion as u16) << 9
            | ((st == State::Pause) as u16) << 8
            | (run as u16) << 7
            | (c.sc as u16 & 0o37) << 2;
        [
            c.pc,
            c.ma & MASK,
            c.mb,
            c.lac & MASK,
            c.mq,
            0o4000 >> (c.ir >> 9) | major,
            r6,
            (c.df as u16) << 9 | (c.ifl as u16) << 6 | (c.lac >> 12) << 5,
        ]
    }

    #[inline]
    pub fn add(&mut self, c: &Cpu, st: State, run: bool, dt: u32) {
        for (half, w) in self.shown.iter_mut().zip(Self::rows(c, st, run)) {
            half[0][w as usize >> 6 & 63] += dt;
            half[1][w as usize & 63] += dt;
        }
        self.total += dt;
    }

    /// Duty cycles 0.0-1.0 since the last call, 96 values row by row.
    pub fn take(&mut self) -> [f32; ROWS * COLS] {
        let mut out = [0.0; ROWS * COLS];
        if self.total > 0 {
            for (six, times) in out.chunks_mut(6).zip(self.shown.iter().flatten()) {
                for (i, lamp) in six.iter_mut().enumerate() {
                    let on: u32 = (0..64).filter(|v| v >> (5 - i) & 1 != 0).map(|v: usize| times[v]).sum();
                    *lamp = on as f32 / self.total as f32;
                }
            }
        }
        *self = Self::new();
        out
    }
}

/// Front panel keys. All but `Stop` are ignored while the machine runs, as on the real one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Key {
    Start = 0,
    LoadAdd = 1,
    Dep = 2,
    Exam = 3,
    Cont = 4,
    Stop = 5,
    /// Continue for one instruction (CONT with SING INST set)
    SingInst = 6,
    /// Continue for one memory cycle (CONT with SING STEP set)
    SingStep = 7,
}

impl Machine {
    pub fn key(&mut self, k: Key) {
        if k == Key::Stop {
            self.running = false;
            return;
        }
        if self.running {
            return;
        }
        if !matches!(k, Key::Cont | Key::SingInst | Key::SingStep) {
            // the address registers change, so an instruction half done cannot go on
            self.cpu.pending = None;
            self.cpu.state = State::Rest;
        }
        match k {
            Key::Start => {
                // AC, link and all flags are cleared, the address registers stay
                let c = &mut self.cpu;
                c.lac = 0;
                c.ion = false;
                c.ii = false;
                c.uint = false;
                c.gt = false;
                c.mode_b = false;
                self.io.clear(self.now);
                self.running = true;
            }
            Key::LoadAdd => {
                let c = &mut self.cpu;
                c.pc = self.sr & MASK;
                c.df = self.sw_df & 7;
                c.ifl = self.sw_if & 7;
                c.ib = c.ifl;
                c.uf = false;
                c.ub = false;
            }
            Key::Dep | Key::Exam => {
                let a = self.pc15();
                if k == Key::Dep {
                    self.write(a, self.sr);
                }
                self.cpu.ma = a;
                self.cpu.mb = self.read(a);
                self.cpu.pc = (self.cpu.pc + 1) & MASK;
            }
            Key::Cont => self.running = true,
            Key::SingInst => {
                self.running = true;
                self.step();
                self.running = false;
            }
            Key::SingStep => {
                self.running = true;
                self.single_cycle();
                self.running = false;
            }
            Key::Stop => unreachable!(),
        }
    }
}
