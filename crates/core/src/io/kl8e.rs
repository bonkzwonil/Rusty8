//! KL8-E asynchronous line: keyboard/reader and teleprinter/punch of one terminal.

use super::{Device, IotCtx};
use crate::cpu::Mem;
use crate::{Ticks, NEVER};
use alloc::{collections::VecDeque, vec::Vec};

pub struct Kl8e {
    input: VecDeque<u8>,
    pub out: Vec<u8>,
    /// Time per character; 100 ms = a real ASR-33
    pub char_time: Ticks,
    kbuf: u8,
    kflag: bool,
    tflag: bool,
    ie: bool,
    /// When the next character can arrive / the current one is printed
    kready: Ticks,
    tdone: Ticks,
}

impl Default for Kl8e {
    fn default() -> Self {
        Kl8e {
            input: VecDeque::new(),
            out: Vec::new(),
            char_time: 10_000, // 1 ms: 9600 baud
            kbuf: 0,
            kflag: false,
            tflag: false,
            ie: true,
            kready: 0,
            tdone: NEVER,
        }
    }
}

impl Kl8e {
    pub fn feed(&mut self, bytes: &[u8], now: Ticks) {
        self.input.extend(bytes);
        self.kready = self.kready.max(now);
    }

    /// Characters still waiting to be read by the program.
    pub fn pending(&self) -> usize {
        self.input.len()
    }
}

impl Device for Kl8e {
    /// `dev` 0 = keyboard, 1 = printer
    fn iot(&mut self, dev: u8, f: u8, c: &mut IotCtx) {
        if dev == 0 {
            match f {
                0 => self.kflag = false,           // KCF
                1 => c.skip = self.kflag,          // KSF
                2 => {
                    c.ac = 0; // KCC
                    self.kflag = false;
                }
                4 => c.ac |= self.kbuf as u16,     // KRS
                5 => self.ie = c.ac & 1 != 0,      // KIE
                6 => {
                    c.ac = self.kbuf as u16; // KRB
                    self.kflag = false;
                }
                _ => {}
            }
        } else {
            match f {
                0 => self.tflag = true,            // TFL
                1 => c.skip = self.tflag,          // TSF
                2 => self.tflag = false,           // TCF
                4 | 6 => {
                    // TPC, TLS
                    if f == 6 {
                        self.tflag = false;
                    }
                    self.out.push(c.ac as u8);
                    self.tdone = c.now + self.char_time;
                }
                5 => c.skip = self.irq(),          // TSK
                _ => {}
            }
        }
    }

    fn tick(&mut self, now: Ticks, _mem: &mut Mem) {
        if self.tdone <= now {
            self.tdone = NEVER;
            self.tflag = true;
        }
        if !self.kflag && self.kready <= now {
            if let Some(b) = self.input.pop_front() {
                self.kbuf = b;
                self.kflag = true;
                self.kready = now + self.char_time;
            }
        }
    }

    fn next(&self) -> Ticks {
        let k = if self.kflag || self.input.is_empty() { NEVER } else { self.kready };
        k.min(self.tdone)
    }

    fn irq(&self) -> bool {
        self.ie && (self.kflag || self.tflag)
    }

    fn clear(&mut self, _now: Ticks) {
        self.kflag = false;
        self.tflag = false;
        self.ie = true;
        self.kbuf = 0;
        self.tdone = NEVER;
    }
}
