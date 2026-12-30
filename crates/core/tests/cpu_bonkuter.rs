//! Comparison with the PDP-8 core of the Bonkuter (C, 8K, EAE mode A only).
//!
//! The source is not part of this repository: it is taken from $RUSTY8_C_CORE or
//! ~/bonkuter/fw/mini/src/pdp8.c. Without it, or without a C compiler, the tests are skipped.
//!
//! Known differences, all decided against the C core:
//! - 7014 and 7016 (RAR with RAL) are undefined. The C core takes them for RAR and RTR,
//!   SIMH and this emulator do what the 8/E data paths do. Not compared here.
//! - A counting location (10-17) that counts up to its own address: the C core reads the
//!   operand before it writes the pointer back. In the machine the pointer is rewritten in
//!   the defer cycle, so the execute cycle finds the new value (SIMH too). Not compared.
//! - Divide overflow on the 8/I, see eae.rs; the C core is an 8/E. Not compared.
//! - The C core has no switch register, user mode or EAE mode B. Not used here.
mod common;
use common::{octal, tmp, Rng};
use rusty8_core::{Machine, Model};
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, OnceLock};

const WRAPPER: &str = r#"
#include CORE
uint16_t dev_read(uint8_t reg) { (void)reg; return 0; }
void dev_write(uint8_t reg, uint16_t value) { (void)reg; (void)value; }
void t_set(const uint16_t *r, int eae) {
    pdp8_reset(0);
    pdp8_eae = eae;
    cpu.pc = r[0]; cpu.lac = r[1]; cpu.mq = r[2]; cpu.sc = r[3]; cpu.ir = r[4]; cpu.df = r[5]; cpu.ifl = r[6];
    cpu.ib = r[7]; cpu.sf = r[8]; cpu.ion = r[9]; cpu.ii = r[10]; cpu.gt = r[11]; cpu.tflag = r[12];
}
void t_get(uint16_t *r) {
    uint16_t v[] = { cpu.pc, cpu.lac, cpu.mq, cpu.sc, cpu.ir, cpu.df, cpu.ifl, cpu.ib, cpu.sf, cpu.ion, cpu.ii,
        cpu.gt, cpu.tflag, cpu.halted };
    for (int i = 0; i < 14; i++) r[i] = v[i];
}
void t_step(void) { pdp8_run(1); }
"#;

type Regs = [u16; 14];
const NAMES: &str = "pc lac mq sc ir df if ib sf ion ii gt tflag halted";

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
}

struct CCore {
    set: unsafe extern "C" fn(*const u16, c_int),
    get: unsafe extern "C" fn(*mut u16),
    step: unsafe extern "C" fn(),
    peek: unsafe extern "C" fn(u16) -> u16,
    poke: unsafe extern "C" fn(u16, u16),
}

impl CCore {
    fn load() -> Result<CCore, String> {
        let src = std::env::var("RUSTY8_C_CORE").map(PathBuf::from).unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("bonkuter/fw/mini/src/pdp8.c")
        });
        if !src.exists() {
            return Err(format!("{} not found", src.display()));
        }
        let (c, so) = (tmp("bonkuter.c"), tmp("bonkuter.so"));
        std::fs::write(&c, WRAPPER).unwrap();
        let out = Command::new("gcc")
            .args(["-O2", "-w", "-shared", "-fPIC", "-DPDP8_K=8"])
            .arg(format!("-DCORE=\"{}\"", src.display()))
            .arg("-o")
            .args([&so, &c])
            .output()
            .map_err(|e| format!("gcc: {e}"))?;
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let path = CString::new(so.to_str().unwrap()).unwrap();
        // The signatures are those of WRAPPER and pdp8.h
        unsafe {
            let lib = dlopen(path.as_ptr(), 2); // RTLD_NOW
            assert!(!lib.is_null(), "dlopen {}", so.display());
            let f = |name: &str| {
                let p = dlsym(lib, CString::new(name).unwrap().as_ptr());
                assert!(!p.is_null(), "{name}");
                p
            };
            Ok(CCore {
                set: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const u16, c_int)>(f("t_set")),
                get: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut u16)>(f("t_get")),
                step: std::mem::transmute::<*mut c_void, unsafe extern "C" fn()>(f("t_step")),
                peek: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u16) -> u16>(f("pdp8_peek")),
                poke: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(u16, u16)>(f("pdp8_poke")),
            })
        }
    }

    fn regs(&self) -> Regs {
        let mut r = [0; 14];
        unsafe { (self.get)(r.as_mut_ptr()) };
        r
    }
}

/// The C core has global state, so one test at a time.
fn core() -> Option<MutexGuard<'static, CCore>> {
    static CORE: OnceLock<Result<Mutex<CCore>, String>> = OnceLock::new();
    match CORE.get_or_init(|| CCore::load().map(Mutex::new)) {
        Ok(c) => Some(c.lock().unwrap_or_else(|e| e.into_inner())),
        Err(e) => {
            eprintln!("SKIPPED, no comparison with the C core: {e}");
            None
        }
    }
}

fn machine(model: Model, eae: bool) -> Machine {
    let mut m = Machine::new(model);
    m.eae = eae;
    m.mem_words = 8192;
    m
}

fn set(m: &mut Machine, c: &CCore, r: &Regs) {
    unsafe { (c.set)(r.as_ptr(), m.eae as c_int) };
    m.reset(0);
    let p = &mut m.cpu;
    (p.pc, p.lac, p.mq, p.sc, p.ir) = (r[0], r[1], r[2], r[3] as u8, r[4]);
    (p.df, p.ifl, p.ib, p.sf) = (r[5] as u8, r[6] as u8, r[7] as u8, r[8] as u8);
    (p.ion, p.ii, p.gt) = (r[9] != 0, r[10] != 0, r[11] != 0);
    if r[12] != 0 {
        printer_flag(m);
    }
    m.running = true;
}

/// Set the printer flag from outside, as TFL does.
fn printer_flag(m: &mut Machine) {
    let mut ctx = rusty8_core::IotCtx { ac: 0, link: false, skip: false, now: m.now, mem: &mut m.mem };
    m.io.iot(4, 0, &mut ctx);
}

fn regs(m: &mut Machine) -> Regs {
    let mut ctx = rusty8_core::IotCtx { ac: 0, link: false, skip: false, now: m.now, mem: &mut m.mem };
    m.io.iot(4, 1, &mut ctx); // TSF
    let tflag = ctx.skip;
    let p = &m.cpu;
    [
        p.pc, p.lac, p.mq, p.sc as u16, p.ir, p.df as u16, p.ifl as u16, p.ib as u16, p.sf as u16, p.ion as u16,
        p.ii as u16, p.gt as u16, tflag as u16, !m.running as u16,
    ]
}

fn poke(m: &mut Machine, c: &CCore, a: u16, v: u16) {
    m.write(a, v);
    unsafe { (c.poke)(a, v) };
}

fn same(m: &mut Machine, c: &CCore, before: &Regs, what: impl Fn() -> String) {
    let (ours, theirs) = (regs(m), c.regs());
    assert!(ours == theirs, "{}\n       {NAMES}\nbefore {}\nours   {}\nC core {}", what(), octal(before), octal(&ours), octal(&theirs));
}

fn undefined(ir: u16) -> bool {
    ir & 0o7414 == 0o7014
}

/// SWAB and SWBA; the C core has only mode A, where they are MQL NMI and SCA DVI.
fn mode_switch(ir: u16) -> bool {
    ir == 0o7431 || ir == 0o7447
}

/// Would a DVI (alone or with other bits of group 3) at 200 overflow?
fn divide_overflow(m: &Machine, ir: u16) -> bool {
    let mut ac = if ir & 0o200 != 0 { 0 } else { m.cpu.lac & 0o7777 };
    if ir & 0o20 != 0 {
        ac = 0;
    }
    if ir & 0o100 != 0 {
        ac |= m.cpu.mq;
    }
    if ir & 0o40 != 0 {
        ac |= m.cpu.sc as u16;
    }
    ac >= m.read(0o201)
}

/// AND/TAD/ISZ I through a counting location that then points to itself.
fn own_pointer(m: &Machine, ir: u16) -> bool {
    let page = if ir & 0o200 != 0 { m.cpu.pc & 0o7600 } else { 0 };
    let p = page | ir & 0o177;
    ir < 0o3000 && ir & 0o400 != 0 && p & 0o7770 == 0o10 && m.cpu.df == m.cpu.ifl
        && (m.read((m.cpu.ifl as u16) << 12 | p) + 1) & 0o7777 == p
}

/// Every operate instruction with every value of L and AC.
#[test]
fn all_operates() {
    let Some(c) = core() else { return };
    let mut n = 0;
    for (model, eae) in [(Model::E, false), (Model::E, true), (Model::I, false), (Model::I, true)] {
        let mut m = machine(model, eae);
        let mut rng = Rng(1);
        for ir in 0o7000..=0o7777 {
            // the 8/I has no BSW, but its EAE runs 7431 and 7447 like the C core
            let bsw = ir & 0o7416 == 0o7002;
            if undefined(ir) || if model == Model::E { eae && mode_switch(ir) } else { bsw } {
                continue;
            }
            poke(&mut m, &c, 0o200, ir);
            for lac in 0..8192 {
                poke(&mut m, &c, 0o201, rng.word());
                let mut r: Regs = [0; 14];
                (r[0], r[1], r[2], r[3], r[11]) = (0o200, lac, rng.word(), rng.below(32), rng.below(2));
                set(&mut m, &c, &r);
                if model == Model::I && eae && ir & 0o416 == 0o406 && ir & 1 != 0 && divide_overflow(&m, ir) {
                    continue;
                }
                m.step();
                unsafe { (c.step)() };
                same(&mut m, &c, &r, || format!("{ir:o} {model:?} eae {eae}"));
                n += 1;
            }
        }
    }
    eprintln!("{n} operate instructions equal");
}

/// Random programs with interrupts and field changes, stepped side by side.
#[test]
fn random_programs() {
    const IOTS: [u16; 24] = [
        0o6000, 0o6001, 0o6001, 0o6002, 0o6003, 0o6004, 0o6005, 0o6006, 0o6007, 0o6040, 0o6041, 0o6042, 0o6045, 0o6031,
        0o6201, 0o6211, 0o6271, 0o6202, 0o6212, 0o6213, 0o6214, 0o6224, 0o6234, 0o6244,
    ];
    let Some(c) = core() else { return };
    let mut steps = 0u64;
    for eae in [false, true] {
        let mut m = machine(Model::E, eae);
        let mut rng = Rng(2 + eae as u64);
        for prog in 0..1500 {
            for a in 0..8192 {
                let w = if rng.below(4) == 0 { rng.word() } else { rng.instruction(&IOTS) };
                poke(&mut m, &c, a, w);
            }
            let f = |rng: &mut Rng| if rng.below(8) == 0 { rng.below(8) } else { rng.below(2) };
            let ifl = rng.below(2);
            let r: Regs = [
                rng.below(4096), rng.below(8192), rng.word(), rng.below(32), 0, f(&mut rng), ifl, ifl, rng.below(64),
                rng.below(2), rng.below(2), rng.below(2), rng.below(2), 0,
            ];
            set(&mut m, &c, &r);
            for step in 0..400 {
                let ir = m.read(m.pc15());
                // a random word may be an IOT of any device; the C core has few of them
                if undefined(ir) || own_pointer(&m, ir) || mode_switch(ir) || ir & 0o7000 == 0o6000 && !IOTS.contains(&ir) {
                    let at = m.pc15();
                    if at as usize >= m.mem_words {
                        break;
                    }
                    poke(&mut m, &c, at, 0o7000);
                }
                let before = regs(&mut m);
                m.step();
                unsafe { (c.step)() };
                steps += 1;
                m.cpu.ub = false; // RTF
                same(&mut m, &c, &before, || format!("{ir:o} eae {eae} program {prog} step {step}"));
                if !m.running {
                    break;
                }
            }
            for a in 0..8192 {
                assert_eq!(m.read(a), unsafe { (c.peek)(a) }, "eae {eae} program {prog}: address {a:o}");
            }
        }
    }
    eprintln!("{steps} random instructions equal");
}

/// Two of the cases MAINDEC-8I-D0BA prints, and the same on the 8/E.
#[test]
fn divide_overflow_of_both_models() {
    for (model, ac, mq, op, lac, quotient) in [
        (Model::I, 0, 0, 0, 0o17777, 0),
        (Model::I, 0o7354, 0o4062, 0o4102, 0o14525, 0o4062),
        (Model::E, 0, 0, 0, 0o10000, 1),
        (Model::E, 0o7354, 0o4062, 0o4102, 0o17354, 0o0145),
    ] {
        let mut m = machine(model, true);
        m.write(0o200, 0o7407);
        m.write(0o201, op);
        m.reset(0o200);
        (m.cpu.lac, m.cpu.mq) = (ac, mq);
        m.step();
        assert_eq!((m.cpu.lac, m.cpu.mq, m.cpu.sc), (lac, quotient, 0), "{model:?}");
    }
}
