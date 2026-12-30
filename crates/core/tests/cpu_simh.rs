//! Comparison with SIMH (`simh-pdp8`, part of manifest.scm; $RUSTY8_SIMH names another one).
//! Covers what the C core lacks: EAE mode B, 32K, user mode, GTF/RTF/RIB with all bits, OSR.
//! Without SIMH the tests are skipped.
//!
//! Our machine runs first and writes a SIMH script on the way: registers, a few memory
//! words, `step n`, examine. SIMH then runs the script and its output is compared.
//!
//! No differences are known. Model::I is not compared: SIMH always is an 8/E with BSW and
//! mode B.
mod common;
use common::{octal, tmp, Rng};
use rusty8_core::{Machine, Model};
use std::fmt::Write;
use std::process::{Command, Stdio};

const NAMES: &str = "PC,AC,L,MQ,SC,DF,IB,SF,UB,UF,GTF,EMODE,ION,CIF_DELAY,UF_INT";
type Regs = [u16; 15];

/// IOTs that do nothing time-dependent. TFL (6040) serves as interrupt source.
const IOTS: [u16; 38] = [
    0o6000, 0o6001, 0o6001, 0o6001, 0o6002, 0o6003, 0o6004, 0o6004, 0o6005, 0o6005, 0o6006, 0o6007, 0o6040, 0o6040,
    0o6041, 0o6042, 0o6045, 0o6031, 0o6035, 0o6201, 0o6211, 0o6221, 0o6271, 0o6202, 0o6212, 0o6272, 0o6213, 0o6243,
    0o6204, 0o6214, 0o6224, 0o6234, 0o6244, 0o6254, 0o6264, 0o6274, 0o6274, 0o6205,
];

struct Script {
    m: Machine,
    rng: Rng,
    text: String,
    /// What SIMH has to print: registers of each case, or None for the whole memory
    want: Vec<(String, Regs)>,
    steps: u64,
}

impl Script {
    fn new(words: usize, seed: u64) -> Script {
        let mut m = Machine::new(Model::E);
        m.mem_words = words;
        let text = format!("set cpu {}k\nset ttix disabled\nset clk disabled\n", words / 1024);
        let mut s = Script { m, rng: Rng(seed), text, want: Vec::new(), steps: 0 };
        for a in 0..words {
            let w = s.rng.instruction(&IOTS);
            s.poke(a as u16, w);
        }
        s
    }

    fn poke(&mut self, a: u16, v: u16) {
        if (a as usize) < self.m.mem_words {
            self.m.write(a, v);
            writeln!(self.text, "d {a:o} {v:o}").unwrap();
        }
    }

    fn regs(&self) -> Regs {
        let c = &self.m.cpu;
        [
            self.m.pc15(), c.lac & 0o7777, c.lac >> 12, c.mq, c.sc as u16, c.df as u16, c.ib as u16, c.sf as u16,
            c.ub as u16, c.uf as u16, c.gt as u16, c.mode_b as u16, c.ion as u16, !c.ii as u16, c.uint as u16,
        ]
    }

    fn set(&mut self, r: &Regs) {
        let c = &mut self.m.cpu;
        (c.pc, c.ifl, c.lac, c.mq) = (r[0] & 0o7777, (r[0] >> 12) as u8, r[2] << 12 | r[1], r[3]);
        (c.sc, c.df, c.ib, c.sf) = (r[4] as u8, r[5] as u8, r[6] as u8, r[7] as u8);
        (c.ub, c.uf, c.gt, c.mode_b) = (r[8] != 0, r[9] != 0, r[10] != 0, r[11] != 0);
        (c.ion, c.ii, c.uint, c.ion_hold) = (r[12] != 0, r[13] == 0, r[14] != 0, false);
        for (name, v) in NAMES.split(',').zip(r) {
            writeln!(self.text, "d cpu {name} {v:o}").unwrap();
        }
        self.text.push_str("d cpu ION_DELAY 1\n");
    }

    fn allowed(&self, ir: u16) -> bool {
        let c = &self.m.cpu;
        ir & 0o7000 != 0o6000 || c.uf || IOTS.contains(&ir)
    }

    /// Run up to `max` instructions on our side and note the same for SIMH.
    fn case(&mut self, max: u64, what: String) {
        let before = self.regs();
        let end = self.m.icount + max;
        let start = self.m.icount;
        self.m.running = true;
        while self.m.running && self.m.icount < end {
            let c = &self.m.cpu;
            // SIMH counts an interrupt and the instruction after it as one step
            let interrupt = c.ion && !c.ion_hold && !c.ii && (c.uint || self.m.io.irq);
            let next = self.m.read(if interrupt { 1 } else { self.m.pc15() });
            if !(self.allowed(next) || interrupt && IOTS.contains(&next)) || interrupt && !IOTS.contains(&next) && next >> 9 == 6 {
                break;
            }
            self.m.step();
        }
        let n = self.m.icount - start;
        if n > 0 {
            writeln!(self.text, "step {n}\nex cpu {NAMES}").unwrap();
            self.steps += n;
            let now = self.regs();
            self.want.push((format!("{what}, {n} steps, before {}", octal(&before)), now));
        }
    }

    fn random_state(&mut self) -> Regs {
        let r = &mut self.rng;
        let fields = (self.m.mem_words / 4096) as u16;
        let ifl = r.below(fields);
        [
            ifl << 12 | r.below(4096), r.word(), r.below(2), r.word(), r.below(32), r.below(8), ifl, r.below(128),
            0, 0, r.below(2), r.below(2), 0, 1, 0,
        ]
    }

    /// Let SIMH run the script; compare all registers after each case and all memory at the end.
    fn check(mut self, name: &str) {
        let last = self.m.mem_words - 1;
        writeln!(self.text, "ex 0-{last:o}\nquit").unwrap();
        let ini = tmp(name);
        std::fs::write(&ini, &self.text).unwrap();
        let simh = std::env::var("RUSTY8_SIMH").unwrap_or("simh-pdp8".into());
        let out = match Command::new(&simh).arg(&ini).stdin(Stdio::null()).output() {
            Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
            Err(e) => {
                eprintln!("SKIPPED, no comparison with SIMH: {simh}: {e}");
                return;
            }
        };
        let is_octal = |s: &str| !s.is_empty() && s.bytes().all(|b| (b'0'..=b'7').contains(&b));
        let mut lines = out.lines().filter_map(|l| l.split_once(":\t")).filter(|(_, v)| is_octal(v));
        let mut value = |name: &str| {
            let (n, v) = lines.next().unwrap_or_else(|| panic!("SIMH stopped early, see {}", ini.display()));
            assert_eq!(n.trim_start_matches('0'), name.trim_start_matches('0'), "order of the SIMH output");
            u16::from_str_radix(v, 8).unwrap()
        };
        for (what, ours) in &self.want {
            let simh: Vec<u16> = NAMES.split(',').map(&mut value).collect();
            assert!(simh == ours, "{what}\n     {NAMES}\nours {}\nSIMH {}", octal(ours), octal(&simh));
        }
        for a in 0..=last as u16 {
            assert_eq!(self.m.read(a), value(&format!("{a:o}")), "memory at {a:o}");
        }
        eprintln!("{name}: {} cases, {} instructions equal", self.want.len(), self.steps);
    }
}

/// Every operate instruction in both EAE modes with random registers and operands.
#[test]
fn all_operates() {
    let mut s = Script::new(32768, 11);
    for i in 0..512 * 2 * 30 {
        let ir = 0o7000 | (i & 511) as u16;
        let mut r = s.random_state();
        r[11] = (i >> 9 & 1) as u16;
        r[9] = (s.rng.below(16) == 0) as u16; // user mode
        r[8] = r[9];
        let sr = s.rng.word();
        s.m.sr = sr;
        writeln!(s.text, "d SR {sr:o}").unwrap();
        s.poke(r[0], ir);
        let operand = s.rng.word();
        s.poke(r[0] & 0o70000 | (r[0] + 1) & 0o7777, operand);
        s.set(&r);
        s.case(1, format!("{ir:o} operand {operand:o} SR {sr:o}"));
    }
    s.check("operates.ini");
}

/// Memory operands of mode B at edge values, also through the counting locations.
#[test]
fn eae_operands() {
    let mut s = Script::new(32768, 12);
    const OPS: [u16; 12] =
        [0o7405, 0o7407, 0o7443, 0o7445, 0o7457, 0o7411, 0o7413, 0o7415, 0o7417, 0o7573, 0o7575, 0o7451];
    for i in 0..24_000 {
        let ir = OPS[i % 12];
        let mut r = s.random_state();
        r[11] = (i % 8 != 0) as u16;
        if i % 5 == 0 {
            r[0] = r[0] & 0o70000 | 0o7 + s.rng.below(9);
        }
        let shift = 0o7411 <= ir && ir <= 0o7417;
        let operand = if shift { s.rng.below(32) } else { s.rng.below(4096) };
        s.poke(r[0], ir);
        s.poke(r[0] & 0o70000 | r[0] + 1 & 0o7777, operand);
        if !shift {
            for k in 0..3 {
                let v = s.rng.word();
                s.poke(r[5] << 12 | operand + k & 0o7777, v);
            }
        }
        s.set(&r);
        s.case(1, format!("{ir:o} operand {operand:o}"));
    }
    s.check("eae.ini");
}

fn programs(words: usize, seed: u64, name: &str) {
    let mut s = Script::new(words, seed);
    for i in 0..12_000 {
        let mut r = s.random_state();
        let x = &mut s.rng;
        r[6] = if x.below(4) == 0 { x.below((words / 4096) as u16) } else { r[6] };
        (r[8], r[9]) = (x.below(2), x.below(2));
        (r[12], r[13], r[14]) = (x.below(2), x.below(2), (x.below(4) == 0) as u16);
        for k in 0..12 {
            let w = s.rng.instruction(&IOTS);
            s.poke(r[0] & 0o70000 | r[0] + k & 0o7777, w);
        }
        for a in 1..4 {
            let w = s.rng.instruction(&IOTS);
            s.poke(a, w); // interrupts come here
        }
        s.set(&r);
        s.case(25, format!("program {i}"));
    }
    s.check(name);
}

#[test]
fn random_programs_32k() {
    programs(32768, 13, "programs32.ini");
}

/// Memory that is not there reads as 0 and swallows writes.
#[test]
fn random_programs_12k() {
    programs(12288, 14, "programs12.ini");
}

/// RTF inhibits interrupts until the next JMP, but GTF does not show it (MAINDEC-8E-D1HA).
#[test]
fn rtf_then_gtf() {
    let mut m = Machine::new(Model::E);
    m.reset(0o200);
    m.cpu.lac = 0o200;
    m.write(0o200, 0o6005);
    m.write(0o201, 0o6004);
    m.step();
    assert!(m.cpu.ii);
    m.cpu.lac = 0;
    m.step();
    assert_eq!(m.cpu.lac, 0o200);
}
