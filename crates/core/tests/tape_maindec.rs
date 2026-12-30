//! DEC's own diagnostics (MAINDEC), from ./mk fetch. They halt or print when they find an
//! error, and print a letter or ring the bell after each pass.
mod disk_common;
mod tape_common;
use disk_common::Pdp8;
use rusty8_core::MediaKind::Dectape;
use rusty8_core::Model::{self, E, I};
use tape_common::media;

struct Test {
    tape: &'static str,
    model: Model,
    /// Switch register at the start and after each planned halt
    sr: &'static [u16],
    /// PC after the planned halts
    halts: &'static [u16],
    seconds: u64,
    /// Printed or rung at least so often
    pass: (&'static str, usize),
    /// Sign of an error in the output
    bad: &'static str,
}

const fn quiet(tape: &'static str, model: Model, sr: &'static [u16], halts: &'static [u16], seconds: u64) -> Test {
    Test { tape, model, sr, halts, seconds, pass: ("", 0), bad: "BAD" }
}

const fn counted(tape: &'static str, model: Model, seconds: u64, pass: (&'static str, usize)) -> Test {
    Test { tape, model, sr: &[0], halts: &[], seconds, pass, bad: "BAD" }
}

const TESTS: &[Test] = &[
    // Instruction tests of the 8/E
    Test { tape: "8e-d0aa", model: E, sr: &[0, 0o7777], halts: &[0o147], seconds: 20, pass: ("\x07", 10), bad: "BAD" },
    counted("8e-d0ba", E, 20, ("\x07", 10)),
    quiet("8e-d0ca", E, &[0], &[], 20), // adder
    counted("8e-d0da", E, 20, ("A", 5)),  // random AND
    counted("8e-d0ea", E, 20, ("T", 2)),  // random TAD
    counted("8e-d0fa", E, 20, ("FA", 2)), // random ISZ
    counted("8e-d0ga", E, 20, ("\x07", 2)), // random DCA
    counted("8e-d0ha", E, 20, ("HA", 1)), // random JMP
    counted("8e-d0ia", E, 20, ("\x07", 1)), // JMP, JMS
    counted("8e-d0ja", E, 20, ("JA", 1)), // random JMP, JMS
    // KE8-E, both modes. The multiply and divide test halts at 0250 at the end of a pass.
    quiet("8e-d0lb", E, &[0], &[], 60),
    quiet("8e-d0mb", E, &[0, 0], &[0o202, 0o252], 60),
    // Memory and memory extension with time share option
    quiet("8e-d1aa", E, &[0], &[], 20),
    quiet("8e-d1bb", E, &[0, 7], &[0o2633], 60),
    quiet("8e-d1fa", E, &[0, 7], &[0o2635], 60),
    quiet("8e-d1ha", E, &[7], &[], 60),
    // 8/I
    Test { tape: "8i-d01b", model: I, sr: &[0o7777], halts: &[], seconds: 20, pass: ("\x07", 10), bad: "BAD" },
    counted("8i-d02b", I, 20, ("\x07", 10)),
    counted("08-d04b", I, 20, ("04", 1)),
    counted("08-d05b", I, 20, ("05", 1)),
    counted("08-d0aa", I, 100, ("3A", 1)), // KE8-I
    quiet("8i-d0ba", I, &[0, 0], &[0o201], 60),
    quiet("08-d1gb", I, &[7], &[], 60),
    // TC08: random exerciser on unit 0 (switch 0), extended memory exerciser
    Test { tape: "08-d3ra", model: E, sr: &[0o4000, 0], halts: &[0o210], seconds: 400, pass: ("", 0), bad: "DRIVE" },
    Test { tape: "08-d3eb", model: E, sr: &[0, 0o70], halts: &[0o224], seconds: 400, pass: ("", 0), bad: "DRIVE" },
];

/// What went wrong, if anything
fn run(t: &Test, tape: &[u8]) -> Option<String> {
    let mut p = Pdp8::new(true);
    p.m.model = t.model;
    p.m.load_bin(tape).unwrap();
    p.attach(Dectape, 0, &[]);
    p.m.sr = t.sr[0];
    p.start(0o200);
    let mut halts = t.halts.iter();
    let mut switches = t.sr[1..].iter();
    for _ in 0..t.seconds * 10 {
        p.run_ms(100);
        if !p.m.running {
            if halts.next() != Some(&p.m.pc15()) {
                return Some(format!("halt at {:05o}, AC {:04o}: {}", p.m.pc15() - 1, p.m.cpu.lac & 0o7777, p.log[0]));
            }
            match switches.next() {
                Some(&sr) => p.m.sr = sr,
                None => return None, // the end of the pass
            }
            p.m.running = true;
        }
    }
    let n = if t.pass.1 == 0 { 0 } else { p.log[0].matches(t.pass.0).count() };
    if halts.next().is_some() || n < t.pass.1 || p.log[0].contains(t.bad) {
        return Some(format!("{n} passes, PC {:05o}: {}", p.m.pc15(), p.log[0]));
    }
    None
}

#[test]
fn maindec() {
    let mut failed = Vec::new();
    for t in TESTS {
        let Some(tape) = media(&format!("slyngstad/maindec/maindec-{}-pb", t.tape)) else { return };
        if let Some(e) = run(t, &tape) {
            failed.push(format!("MAINDEC-{}: {e}", t.tape));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The basic exerciser of the TC01/TC08: the parts that need nobody at the keyboard.
/// 205 (parity errors on purpose) is left out, because an image has no checksums.
#[test]
fn dectape_basic_exerciser() {
    let Some(tape) = media("slyngstad/maindec/maindec-08-d3bc-pb") else { return };
    for start in [0o203, 0o204, 0o206, 0o207, 0o210] {
        let mut p = Pdp8::new(true);
        p.m.load_bin(&tape).unwrap();
        p.attach(Dectape, 0, &[]);
        p.m.sr = 0o4000;
        p.start(start);
        p.run_ms(100);
        assert!(!p.m.running && p.m.pc15() == 0o224);
        p.m.sr = 0;
        p.m.running = true;
        p.run_ms(200_000);
        assert!(p.m.running && !p.log[0].contains("DRIVE"), "{start:o}: PC {:05o} {}", p.m.pc15(), p.log[0]);
        assert!(p.m.io.status(Dectape, 0, p.m.now).loaded);
    }
}
