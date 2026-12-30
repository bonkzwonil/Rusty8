//! Group 3 with the extended arithmetic element: KE8-I and KE8-E mode A, KE8-E mode B.
//!
//! Every operation begins with the common part of group 3 (CLA, then MQA and MQL at the
//! same time). In mode A the operand is the word after the instruction; in mode B that
//! word is the address of the operand in the data field, except for the shifts.

use crate::cpu::{Machine, Model, LAC, LINK, MASK};
use crate::panel::State;
use crate::Ticks;

/// Time per shift, multiply or divide step (about 0.3 us on both elements)
const STEP: Ticks = 3;

impl Machine {
    #[inline(never)]
    pub(crate) fn eae_op<const L: bool>(&mut self, ir: u16) {
        let c = &mut self.cpu;
        if ir & 0o200 != 0 {
            c.lac &= LINK;
        }
        let mq = c.mq;
        if ir & 0o020 != 0 {
            c.mq = c.lac & MASK;
            c.lac &= LINK;
        }
        if ir & 0o100 != 0 {
            c.lac |= mq;
        }
        if self.model == Model::E {
            // the mode switches are decoded as whole words
            match ir {
                0o7431 => {
                    c.mode_b = true; // SWAB
                    return;
                }
                0o7447 => {
                    c.mode_b = false; // SWBA
                    c.gt = false;
                    return;
                }
                _ => {}
            }
        }
        let code = ir >> 1 & 0o27;
        if c.mode_b {
            self.mode_b::<L>(code);
            return;
        }
        c.gt = false;
        if code & 0o20 != 0 {
            c.lac |= c.sc as u16; // SCA
        }
        match code & 7 {
            0 => {}
            1 => {
                let op = self.operand::<L>();
                self.cpu.sc = !op as u8 & 0o37; // SCL
            }
            2 => {
                let op = self.operand::<L>();
                self.multiply(op);
            }
            3 => {
                let op = self.operand::<L>();
                self.divide(op);
            }
            4 => self.normalize(),
            n => {
                // mode A shifts one place further than the operand says
                let op = self.operand::<L>();
                self.shift(n, (op as u32 & 0o37) + 1);
                self.cpu.sc = 0;
            }
        }
    }

    fn mode_b<const L: bool>(&mut self, code: u16) {
        match code {
            0o20 => self.cpu.lac |= self.cpu.sc as u16, // SCA
            0o01 => {
                self.cpu.sc = self.cpu.lac as u8 & 0o37; // ACS
                self.cpu.lac &= LINK;
            }
            0o02 => {
                let a = self.pointer::<L>();
                let op = self.load::<L>(a);
                self.multiply(op);
            }
            0o03 => {
                let a = self.pointer::<L>();
                let op = self.load::<L>(a);
                self.divide(op);
            }
            0o04 => {
                self.normalize();
                let c = &mut self.cpu;
                if c.lac & MASK == 0o4000 && c.mq == 0 {
                    c.lac &= LINK;
                }
            }
            0o05..=0o07 => {
                let n = self.operand::<L>() as u32 & 0o37;
                // GT keeps the last bit that was shifted out to the right
                if code != 5 && n != 0 {
                    let long = (self.cpu.lac as i32) << 12 | self.cpu.mq as i32;
                    let long = if code == 6 { long << 8 >> 8 } else { long & 0o77777777 };
                    self.cpu.gt = long >> (n - 1) & 1 != 0;
                }
                self.shift(code, n);
                self.cpu.sc = 0o37;
            }
            0o21 => {
                // DAD: AC'MQ += double word (low word first)
                let a = self.pointer::<L>();
                let low = self.cpu.mq + self.load::<L>(a);
                let high = self.load::<L>(a & 0o70000 | (a + 1) & MASK);
                self.cpu.mq = low & MASK;
                self.cpu.lac = (self.cpu.lac & MASK) + high + (low >> 12);
            }
            0o22 => {
                // DST
                let a = self.pointer::<L>();
                self.store::<L>(a, self.cpu.mq);
                self.store::<L>(a & 0o70000 | (a + 1) & MASK, self.cpu.lac & MASK);
            }
            0o24 => {
                // DPSZ
                if (self.cpu.lac | self.cpu.mq) & MASK == 0 {
                    self.skip();
                }
            }
            // DPIC and DCM contain MQA MQL: AC holds the low word here, MQ the high one,
            // and they end up in their right places again
            0o25 | 0o26 => {
                let c = &mut self.cpu;
                let flip = if code == 0o26 { MASK } else { 0 };
                let low = ((c.lac & MASK ^ flip) + 1) & MASK;
                c.lac = (c.mq ^ flip) + (low == 0) as u16;
                c.mq = low;
            }
            0o27 => {
                // SAM: L'AC = MQ - AC, GT = AC <= MQ as signed numbers
                let c = &mut self.cpu;
                let ac = c.lac & MASK;
                c.lac = c.mq + (ac ^ MASK) + 1;
                c.gt = ac ^ 0o4000 <= c.mq ^ 0o4000;
            }
            _ => {}
        }
    }

    /// The word after the instruction.
    fn operand<const L: bool>(&mut self) -> u16 {
        let a = self.pc15();
        self.skip();
        self.load::<L>(a)
    }

    /// Mode B: the word after the instruction as an address in the data field. It is
    /// a deferred address, so it counts up in locations 10-17.
    fn pointer<const L: bool>(&mut self) -> u16 {
        let a = self.pc15();
        self.skip();
        let t = self.defer::<L>(a);
        (self.cpu.df as u16) << 12 | t
    }

    fn load<const L: bool>(&mut self, a: u16) -> u16 {
        let v = self.read(a);
        self.pass::<L>(State::Execute, a, v);
        v
    }

    fn store<const L: bool>(&mut self, a: u16, v: u16) {
        self.write(a, v);
        self.pass::<L>(State::Execute, a, v);
    }

    /// AC'MQ = MQ * op + AC
    fn multiply(&mut self, op: u16) {
        let c = &mut self.cpu;
        let t = c.mq as u32 * op as u32 + (c.lac & MASK) as u32;
        c.lac = (t >> 12) as u16;
        c.mq = t as u16 & MASK;
        c.sc = 0o14;
        self.now += 12 * STEP;
    }

    /// MQ = AC'MQ / op, AC = remainder; overflow sets the link.
    fn divide(&mut self, op: u16) {
        let c = &mut self.cpu;
        let ac = c.lac & MASK;
        if ac >= op && self.model == Model::I {
            // The KE8-I stops after its first step, which leaves the complement of AC plus
            // the divisor; MQ stays. Not from the drawings, but all 1114 random overflows
            // that MAINDEC-8I-D0BA printed fit. The KE8-E (as in SIMH) does the other branch.
            c.lac = LINK | (ac ^ MASK) + op & MASK;
            c.sc = 0;
        } else if ac >= op {
            c.lac |= LINK;
            c.mq = (c.mq << 1 | 1) & MASK;
            c.sc = 0;
        } else {
            let long = (ac as u32) << 12 | c.mq as u32;
            c.mq = (long / op as u32) as u16;
            c.lac = (long % op as u32) as u16;
            c.sc = 0o15;
            self.now += 13 * STEP;
        }
    }

    /// NMI: shift left until the two top bits of AC differ or only the sign is left.
    fn normalize(&mut self) {
        let c = &mut self.cpu;
        let mut t = (c.lac as u32) << 12 | c.mq as u32;
        let mut n = 0;
        while t & 0o17777777 != 0 && (t ^ t << 1) & 0o40000000 == 0 {
            t = t << 1 & 0o177777777;
            n += 1;
        }
        c.lac = (t >> 12) as u16 & LAC;
        c.mq = t as u16 & MASK;
        c.sc = n;
        self.now += n as Ticks * STEP;
    }

    /// `kind` 5 = SHL (through the link), 6 = ASR (link = sign), 7 = LSR (link = 0)
    fn shift(&mut self, kind: u16, n: u32) {
        let c = &mut self.cpu;
        let all = (c.lac as u64) << 12 | c.mq as u64; // 25 bits
        let t = match kind {
            5 => all << n,
            6 => ((all as i32) << 8 >> 8 >> n.min(31)) as u64,
            _ => (all & 0o77777777) >> n,
        };
        c.lac = (t >> 12) as u16 & LAC;
        c.mq = t as u16 & MASK;
        self.now += n as Ticks * STEP;
    }
}
