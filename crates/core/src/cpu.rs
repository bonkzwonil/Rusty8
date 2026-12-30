//! Instruction set of the PDP-8 with KM8-E memory extension and time-share option.
//!
//! AC and LINK live together in `lac` (bit 12 = LINK), so TAD, IAC and the
//! rotates are plain 13-bit arithmetic. Addresses are 15 bits: field << 12 | word.

use crate::io::{Io, IotCtx};
use crate::panel::{Lamps, State};
use crate::Ticks;
use alloc::boxed::Box;
use alloc::vec;

pub const MASK: u16 = 0o7777;
pub const LINK: u16 = 0o10000;
pub const LAC: u16 = 0o17777;
pub const WORDS: usize = 32768;

pub type Mem = [u16; WORDS];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Model {
    /// PDP-8/I: 1.5 us memory cycle, 4.25 us IOT
    I,
    /// PDP-8/E: 1.2 us memory cycle
    E,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cpu {
    pub pc: u16,
    /// LINK (bit 12) and AC (bits 0-11)
    pub lac: u16,
    pub mq: u16,
    /// EAE step counter, 5 bits
    pub sc: u8,
    pub ir: u16,
    /// Last memory address (15 bits) and data, for the panel
    pub ma: u16,
    pub mb: u16,
    /// Data field, instruction field, instruction buffer (0-7 each)
    pub df: u8,
    pub ifl: u8,
    pub ib: u8,
    /// Save field: UF << 6 | IF << 3 | DF at the last interrupt
    pub sf: u8,
    /// User mode flag and buffer, user interrupt (KM8-E time share)
    pub uf: bool,
    pub ub: bool,
    pub uint: bool,
    pub ion: bool,
    /// ION was just executed: one more instruction without interrupt
    pub ion_hold: bool,
    /// Interrupts inhibited from CIF/RTF/RMF until the next JMP/JMS
    pub ii: bool,
    /// EAE "greater than" flag, EAE mode B
    pub gt: bool,
    pub mode_b: bool,
    /// Major state of the last memory cycle
    pub state: State,
    /// After a single cycle: what the instruction in `ir` still has to do (`Defer` or
    /// `Execute`), and its address. Always `None` between instructions.
    pub pending: Option<(State, u16)>,
}

pub struct Machine {
    pub cpu: Cpu,
    pub mem: Box<Mem>,
    /// Words of memory installed (multiple of 4096)
    pub mem_words: usize,
    pub io: Io,
    pub lamps: Lamps,
    pub model: Model,
    /// KE8-E installed
    pub eae: bool,
    /// Front panel switches: SR (12 bits), DF and IF switches
    pub sr: u16,
    pub sw_df: u8,
    pub sw_if: u8,
    pub running: bool,
    pub now: Ticks,
    /// Instructions executed
    pub icount: u64,
}

impl Machine {
    pub fn new(model: Model) -> Self {
        let mem: Box<Mem> = vec![0u16; WORDS].into_boxed_slice().try_into().unwrap();
        Machine {
            cpu: Cpu::default(),
            mem,
            mem_words: WORDS,
            io: Io::new(),
            lamps: Lamps::new(),
            model,
            eae: true,
            sr: 0,
            sw_df: 0,
            sw_if: 0,
            running: false,
            now: 0,
            icount: 0,
        }
    }

    /// Clear registers and devices (memory, media and time stay), set the start address.
    pub fn reset(&mut self, start: u16) {
        self.cpu = Cpu { pc: start & MASK, ifl: (start >> 12) as u8 & 7, ib: (start >> 12) as u8 & 7, ..Cpu::default() };
        self.io.clear(self.now);
        self.running = false;
    }

    #[inline(always)]
    pub fn read(&self, a: u16) -> u16 {
        self.mem[a as usize & (WORDS - 1)]
    }

    #[inline(always)]
    pub fn write(&mut self, a: u16, v: u16) {
        let a = a as usize & (WORDS - 1);
        if a < self.mem_words {
            self.mem[a] = v & MASK;
        }
    }

    /// Next instruction address with field.
    pub fn pc15(&self) -> u16 {
        (self.cpu.ifl as u16) << 12 | self.cpu.pc
    }

    /// Duration of a memory cycle.
    pub fn cycle(&self) -> Ticks {
        match self.model {
            Model::I => 15,
            Model::E => 12,
        }
    }

    /// Run until `now` reaches `until` or the machine halts, as fast as possible.
    /// The lamps are only sampled at the end.
    pub fn run_until(&mut self, until: Ticks) {
        self.finish();
        self.run_loop::<false>(until);
        self.lamp_rest();
    }

    /// Same, but every memory cycle lights the lamps for its duration.
    pub fn run_until_lamps(&mut self, until: Ticks) {
        self.finish();
        self.run_loop::<true>(until);
        if !self.running {
            self.lamp_rest();
            // a halted machine still has time passing for its lamps
            // and devices still move: a tape runs on to its end zone
            while self.now < until {
                self.now = self.io.next_event.clamp(self.now + 1, until);
                if self.now >= self.io.next_event {
                    self.tick::<true>();
                }
            }
        }
    }

    /// Execute exactly one instruction (or take one interrupt). One that was begun with
    /// `single_cycle` is finished.
    pub fn step(&mut self) {
        if self.cpu.pending.is_some() {
            self.finish();
        } else {
            self.step_one::<true>();
        }
    }

    fn finish(&mut self) {
        while self.running && self.cpu.pending.is_some() {
            self.single_cycle();
        }
    }

    /// Only one memory cycle: fetch, defer or execute (SING STEP).
    pub fn single_cycle(&mut self) {
        let ir = self.cpu.ir;
        let (st, mut ea) = match self.cpu.pending.take() {
            Some(p) => {
                if self.now >= self.io.next_event {
                    self.tick::<true>();
                }
                p
            }
            None => {
                if self.begin::<true>() {
                    return; // the interrupt was this cycle
                }
                let (ir, at) = self.fetch::<true>();
                if ir >= 0o6000 {
                    self.operate::<true>(ir);
                } else if ir & 0o400 != 0 {
                    self.cpu.pending = Some((State::Defer, at));
                } else if ir >= 0o5000 {
                    self.execute::<true>(5, at); // a direct JMP needs no further cycle
                } else {
                    self.cpu.pending = Some((State::Execute, at));
                }
                return;
            }
        };
        if st == State::Defer {
            ea = (self.cpu.df as u16) << 12 | self.defer::<true>(ea);
            if ir < 0o5000 {
                self.cpu.pending = Some((State::Execute, ea));
                return;
            }
        }
        self.execute::<true>(ir >> 9, ea);
    }

    fn run_loop<const L: bool>(&mut self, until: Ticks) {
        while self.running && self.now < until {
            self.step_one::<L>();
        }
    }

    /// Wake the devices that are due. Their data breaks stop the processor for some cycles.
    #[inline(never)]
    fn tick<const L: bool>(&mut self) {
        self.io.tick(self.now, &mut self.mem);
        for b in core::mem::take(&mut self.io.breaks) {
            for _ in 0..b.words {
                if let Some(wc) = b.word_count {
                    self.pass::<L>(State::WordCount, wc, self.read(wc));
                    self.pass::<L>(State::CurrentAddress, wc + 1, self.read(wc + 1));
                }
                self.pass::<L>(State::Break, b.addr, self.read(b.addr));
            }
        }
    }

    #[inline(always)]
    fn step_one<const L: bool>(&mut self) {
        if !self.begin::<L>() {
            self.instruction::<L>();
        }
    }

    /// Before an instruction: devices and interrupts. True = an interrupt was taken.
    #[inline(always)]
    fn begin<const L: bool>(&mut self) -> bool {
        if self.now >= self.io.next_event {
            self.tick::<L>();
        }
        if self.cpu.ion {
            if self.cpu.ion_hold {
                self.cpu.ion_hold = false;
            } else if (self.io.irq || self.cpu.uint) && !self.cpu.ii {
                self.interrupt::<L>();
                return true;
            }
        }
        self.icount += 1;
        false
    }

    fn interrupt<const L: bool>(&mut self) {
        let c = &mut self.cpu;
        c.sf = (c.uf as u8) << 6 | c.ifl << 3 | c.df;
        c.ifl = 0;
        c.ib = 0;
        c.df = 0;
        c.uf = false;
        c.ub = false;
        c.ion = false;
        c.ir = 0o4000;
        let pc = c.pc;
        self.write(0, pc);
        self.cpu.pc = 1;
        self.pass::<L>(State::Execute, 0, pc);
    }

    /// One memory cycle has passed: remember MA/MB, advance time, light lamps.
    #[inline(always)]
    pub(crate) fn pass<const L: bool>(&mut self, st: State, ma: u16, mb: u16) {
        self.cpu.ma = ma;
        self.cpu.mb = mb;
        self.cpu.state = st;
        let d = self.cycle();
        self.now += d;
        if L {
            self.lamps.add(&self.cpu, st, self.running, d as u32);
        }
    }

    /// Fetch cycle. Returns the instruction and, if it refers to memory, the address in it.
    #[inline(always)]
    fn fetch<const L: bool>(&mut self) -> (u16, u16) {
        let fld = (self.cpu.ifl as u16) << 12;
        let pc = self.cpu.pc;
        let ir = self.read(fld | pc);
        self.cpu.ir = ir;
        self.cpu.pc = (pc + 1) & MASK;
        self.pass::<L>(State::Fetch, fld | pc, ir);

        let page = if ir & 0o200 != 0 { pc & 0o7600 } else { 0 };
        (ir, fld | page | (ir & 0o177))
    }

    #[inline(always)]
    fn instruction<const L: bool>(&mut self) {
        let (ir, mut ea) = self.fetch::<L>();
        if ir < 0o6000 {
            if ir & 0o400 != 0 {
                ea = (self.cpu.df as u16) << 12 | self.defer::<L>(ea);
            }
            self.execute::<L>(ir >> 9, ea);
        } else {
            self.operate::<L>(ir);
        }
    }

    /// Execute cycle of AND, TAD, ISZ, DCA, JMS; JMP has none.
    #[inline(always)]
    fn execute<const L: bool>(&mut self, op: u16, ea: u16) {
        match op {
            0 => {
                let m = self.read(ea);
                self.cpu.lac &= m | LINK;
                self.pass::<L>(State::Execute, ea, m);
            }
            1 => {
                let m = self.read(ea);
                self.cpu.lac = (self.cpu.lac + m) & LAC;
                self.pass::<L>(State::Execute, ea, m);
            }
            2 => {
                let m = (self.read(ea) + 1) & MASK;
                self.write(ea, m);
                if m == 0 {
                    self.skip();
                }
                self.pass::<L>(State::Execute, ea, m);
            }
            3 => {
                let m = self.cpu.lac & MASK;
                self.write(ea, m);
                self.cpu.lac &= LINK;
                self.pass::<L>(State::Execute, ea, m);
            }
            _ => {
                // JMS and JMP go to the instruction buffer field
                let ea = (self.cpu.ib as u16) << 12 | (ea & MASK);
                self.cpu.ifl = self.cpu.ib;
                self.cpu.uf = self.cpu.ub;
                self.cpu.ii = false;
                if op == 4 {
                    let ret = self.cpu.pc;
                    self.write(ea, ret);
                    self.cpu.pc = (ea + 1) & MASK;
                    self.pass::<L>(State::Execute, ea, ret);
                } else {
                    self.cpu.pc = ea & MASK;
                }
            }
        }
    }

    /// IOT and OPR
    #[inline(always)]
    fn operate<const L: bool>(&mut self, ir: u16) {
        if ir < 0o7000 {
            if self.cpu.uf {
                self.cpu.uint = true;
            } else {
                self.iot::<L>(ir);
            }
        } else if ir & 0o400 == 0 {
            self.group1(ir);
        } else if ir & 1 == 0 {
            self.group2(ir);
        } else if self.eae {
            self.eae_op::<L>(ir);
        } else {
            let c = &mut self.cpu;
            if ir & 0o200 != 0 {
                c.lac &= LINK;
            }
            let ac = c.lac & MASK;
            match ir & 0o120 {
                0o120 => {
                    c.lac = c.lac & LINK | c.mq;
                    c.mq = ac;
                }
                0o020 => {
                    c.mq = ac;
                    c.lac &= LINK;
                }
                0o100 => c.lac |= c.mq,
                _ => {}
            }
        }
    }

    /// Read an address word; locations 10-17 count up first.
    #[inline(always)]
    pub(crate) fn defer<const L: bool>(&mut self, p: u16) -> u16 {
        let mut t = self.read(p);
        if p & 0o7770 == 0o10 {
            t = (t + 1) & MASK;
            self.write(p, t);
        }
        self.pass::<L>(State::Defer, p, t);
        t
    }

    #[inline(always)]
    pub(crate) fn skip(&mut self) {
        self.cpu.pc = (self.cpu.pc + 1) & MASK;
    }

    #[inline(always)]
    fn group1(&mut self, ir: u16) {
        let mut l = self.cpu.lac;
        if ir & 0o200 != 0 {
            l &= LINK;
        }
        if ir & 0o100 != 0 {
            l &= MASK;
        }
        if ir & 0o040 != 0 {
            l ^= MASK;
        }
        if ir & 0o020 != 0 {
            l ^= LINK;
        }
        if ir & 0o001 != 0 {
            l = (l + 1) & LAC;
        }
        let rar = |l: u16| l >> 1 | (l & 1) << 12;
        let ral = |l: u16| (l << 1) & LAC | l >> 12;
        match ir & 0o016 {
            0o010 => l = rar(l),
            0o012 => l = rar(rar(l)),
            0o004 => l = ral(l),
            0o006 => l = ral(ral(l)),
            0o002 if self.model == Model::E => l = l & LINK | (l & 0o77) << 6 | (l >> 6) & 0o77,
            // RAR and RAL together are undefined. As on the 8/E: 7014 gives AC AND
            // instruction, 7016 the address path of a memory reference
            0o014 => l &= ir | LINK,
            0o016 => l = l & LINK | self.cpu.ma & 0o7600 | ir & 0o177,
            _ => {}
        }
        self.cpu.lac = l;
    }

    #[inline(always)]
    fn group2(&mut self, ir: u16) {
        let l = self.cpu.lac;
        let cond = ir & 0o100 != 0 && l & 0o4000 != 0
            || ir & 0o040 != 0 && l & MASK == 0
            || ir & 0o020 != 0 && l & LINK != 0;
        if cond != (ir & 0o010 != 0) {
            self.skip();
        }
        if ir & 0o200 != 0 {
            self.cpu.lac &= LINK;
        }
        if ir & 0o006 != 0 {
            if self.cpu.uf {
                self.cpu.uint = true;
                return;
            }
            if ir & 0o004 != 0 {
                self.cpu.lac |= self.sr & MASK;
            }
            if ir & 0o002 != 0 {
                self.running = false;
            }
        }
    }

    #[inline(never)]
    fn iot<const L: bool>(&mut self, ir: u16) {
        if self.model == Model::I {
            self.now += 27; // 4.25 us in total
            if L {
                self.lamps.add(&self.cpu, State::Pause, true, 27);
            }
        }
        let dev = (ir >> 3) & 0o77;
        let f = ir & 7;
        match dev {
            0 => self.iot_cpu(f),
            0o20..=0o27 => self.iot_km8(dev as u8 & 7, f),
            _ => {
                let mut ctx = IotCtx {
                    ac: self.cpu.lac & MASK,
                    link: self.cpu.lac & LINK != 0,
                    skip: false,
                    now: self.now,
                    mem: &mut self.mem,
                };
                self.io.iot(dev as u8, f as u8, &mut ctx);
                let IotCtx { ac, link, skip, .. } = ctx;
                self.cpu.lac = (link as u16) << 12 | ac & MASK;
                if skip {
                    self.skip();
                }
            }
        }
    }

    fn iot_cpu(&mut self, f: u16) {
        let irq = self.io.irq || self.cpu.uint;
        let c = &mut self.cpu;
        match f {
            0 => {
                // SKON
                if c.ion {
                    c.pc = (c.pc + 1) & MASK;
                }
                c.ion = false;
            }
            1 => {
                c.ion = true;
                c.ion_hold = true;
            }
            2 => c.ion = false,
            3 => {
                if irq {
                    self.skip()
                }
            }
            4 => {
                // GTF. Bit 3 stays 0: MAINDEC-8E-D1HA does RTF, GTF and wants it so,
                // though interrupts are inhibited at that moment
                let link = c.lac & LINK;
                c.lac = link
                    | link >> 1
                    | (c.gt as u16) << 10
                    | (irq as u16) << 9
                    | (c.ion as u16) << 7
                    | c.sf as u16;
            }
            5 => {
                // RTF
                let ac = c.lac & MASK;
                c.lac = (ac & 0o4000) << 1 | ac;
                c.gt = ac & 0o2000 != 0;
                c.ub = ac & 0o100 != 0;
                c.ib = (ac >> 3) as u8 & 7;
                c.df = ac as u8 & 7;
                c.ion = true;
                c.ion_hold = true;
                c.ii = true;
            }
            6 => {
                // SGT
                if c.gt {
                    self.skip()
                }
            }
            _ => {
                // CAF; an interrupt inhibit after CIF stays
                c.lac = 0;
                c.gt = false;
                c.mode_b = false;
                c.ion = false;
                c.uint = false;
                self.io.clear(self.now);
            }
        }
    }

    fn iot_km8(&mut self, n: u8, f: u16) {
        let c = &mut self.cpu;
        if f == 4 {
            match n {
                0 => c.uint = false,                    // CINT
                1 => c.lac |= (c.df as u16) << 3,       // RDF
                2 => c.lac |= (c.ifl as u16) << 3,      // RIF
                3 => c.lac |= c.sf as u16,              // RIB
                4 => {
                    // RMF
                    c.ub = c.sf & 0o100 != 0;
                    c.ib = c.sf >> 3 & 7;
                    c.df = c.sf & 7;
                    c.ii = true;
                }
                5 => {
                    // SINT
                    if c.uint {
                        self.skip()
                    }
                }
                6 => {
                    c.ub = false; // CUF
                    c.ii = true;
                }
                _ => {
                    c.ub = true; // SUF
                    c.ii = true;
                }
            }
        } else if f < 4 {
            if f & 1 != 0 {
                c.df = n;
            }
            if f & 2 != 0 {
                c.ib = n;
                c.ii = true;
            }
        }
    }

    /// Lamps as they glow in the present state.
    fn lamp_rest(&mut self) {
        self.lamps.add(&self.cpu, self.cpu.state, self.running, 1);
    }
}
