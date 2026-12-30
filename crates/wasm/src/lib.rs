//! WebAssembly interface, plain C ABI. See docs/ARCHITECTURE.md; the only caller
//! is web/js/machine.js. WebAssembly here is single-threaded, and JavaScript passes
//! back only pointers it got from these functions.
#![allow(clippy::missing_safety_doc)]

use rusty8_core::panel::Key;
use rusty8_core::{Machine, MediaKind, Model};

pub struct Host {
    m: Machine,
    /// Bytes on their way to JavaScript (output, images)
    out: Vec<u8>,
    lamps: [f32; 96],
    regs: [u32; 16],
    status: [i32; 7],
}

const KEYS: [Key; 8] = [Key::Start, Key::LoadAdd, Key::Dep, Key::Exam, Key::Cont, Key::Stop, Key::SingInst, Key::SingStep];

#[no_mangle]
pub extern "C" fn rusty8_new(model_e: u32) -> *mut Host {
    let m = Machine::new(if model_e != 0 { Model::E } else { Model::I });
    Box::into_raw(Box::new(Host { m, out: Vec::new(), lamps: [0.0; 96], regs: [0; 16], status: [0; 7] }))
}

/// Buffer for bytes from JavaScript; the call that takes it frees it.
#[no_mangle]
pub extern "C" fn rusty8_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8
}

unsafe fn take(ptr: *mut u8, len: usize) -> Vec<u8> {
    Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)).into_vec()
}

/// Run for `us` microseconds of emulated time. `lamps` != 0: exact lamp times.
#[no_mangle]
pub unsafe extern "C" fn rusty8_run(h: *mut Host, us: f64, lamps: u32) {
    let m = &mut (*h).m;
    let end = m.now + (us * 10.0) as u64;
    if lamps != 0 { m.run_until_lamps(end) } else { m.run_until(end) }
}

#[no_mangle]
pub unsafe extern "C" fn rusty8_reset(h: *mut Host, start: u32) {
    (*h).m.reset(start as u16);
}

/// Change the processor model; registers, memory and media stay.
#[no_mangle]
pub unsafe extern "C" fn rusty8_model(h: *mut Host, model_e: u32) {
    (*h).m.model = if model_e != 0 { Model::E } else { Model::I };
}

#[no_mangle]
pub unsafe extern "C" fn rusty8_key(h: *mut Host, key: u32) {
    if let Some(k) = KEYS.get(key as usize) {
        (*h).m.key(*k);
    }
}

#[no_mangle]
pub unsafe extern "C" fn rusty8_switches(h: *mut Host, sr: u32, df: u32, ifl: u32) {
    let m = &mut (*h).m;
    m.sr = sr as u16 & 0o7777;
    m.sw_df = df as u8 & 7;
    m.sw_if = ifl as u8 & 7;
}

/// 96 floats, duty cycle of each lamp since the last call.
#[no_mangle]
pub unsafe extern "C" fn rusty8_lamps(h: *mut Host) -> *const f32 {
    let h = &mut *h;
    h.lamps = h.m.lamps.take();
    h.lamps.as_ptr()
}

/// 16 words: running, pc15, ac, link, mq, sc, ir, ma, mb, df, if, ion, now (s), icount lo, icount hi, eae
#[no_mangle]
pub unsafe extern "C" fn rusty8_regs(h: *mut Host) -> *const u32 {
    let h = &mut *h;
    let (m, c) = (&h.m, &h.m.cpu);
    h.regs = [
        m.running as u32, m.pc15() as u32, (c.lac & 0o7777) as u32, (c.lac >> 12) as u32,
        c.mq as u32, c.sc as u32, c.ir as u32, c.ma as u32, c.mb as u32, c.df as u32, c.ifl as u32,
        c.ion as u32, (m.now / rusty8_core::TICKS_PER_SEC) as u32, m.icount as u32, (m.icount >> 32) as u32,
        m.eae as u32,
    ];
    h.regs.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn rusty8_peek(h: *mut Host, addr: u32) -> u32 {
    (*h).m.read(addr as u16) as u32
}

#[no_mangle]
pub unsafe extern "C" fn rusty8_poke(h: *mut Host, addr: u32, v: u32) {
    (*h).m.write(addr as u16, v as u16);
}

/// Characters typed at a terminal line.
#[no_mangle]
pub unsafe extern "C" fn rusty8_type(h: *mut Host, line: usize, ptr: *mut u8, len: usize) {
    let bytes = take(ptr, len);
    let m = &mut (*h).m;
    m.io.type_bytes(line, &bytes, m.now);
}

/// Time per character of a line in microseconds.
#[no_mangle]
pub unsafe extern "C" fn rusty8_char_time(h: *mut Host, line: usize, us: u32) {
    (*h).m.io.lines[line].char_time = us as u64 * 10;
}

/// Number of characters printed since the last call; read them at `rusty8_out`.
#[no_mangle]
pub unsafe extern "C" fn rusty8_take_output(h: *mut Host, line: usize) -> usize {
    let h = &mut *h;
    h.out = h.m.io.take_output(line);
    h.out.len()
}

/// Bytes of the last `rusty8_take_output` or `rusty8_image`.
#[no_mangle]
pub unsafe extern "C" fn rusty8_out(h: *mut Host) -> *const u8 {
    (*h).out.as_ptr()
}

/// Returns 0 = mounted, 1 = refused.
#[no_mangle]
pub unsafe extern "C" fn rusty8_attach(h: *mut Host, kind: u32, unit: usize, ptr: *mut u8, len: usize, lock: u32) -> u32 {
    let image = take(ptr, len);
    let m = &mut (*h).m;
    match MediaKind::from_u8(kind as u8) {
        Some(k) => m.io.attach(k, unit, image, lock != 0, m.now).is_err() as u32,
        None => 1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn rusty8_detach(h: *mut Host, kind: u32, unit: usize) {
    if let Some(k) = MediaKind::from_u8(kind as u8) {
        (*h).m.io.detach(k, unit);
    }
}

/// Length of the present image (read it at `rusty8_out`), -1 = nothing mounted.
#[no_mangle]
pub unsafe extern "C" fn rusty8_image(h: *mut Host, kind: u32, unit: usize) -> i32 {
    let h = &mut *h;
    match MediaKind::from_u8(kind as u8).and_then(|k| h.m.io.image(k, unit)) {
        Some(v) => {
            h.out = v;
            h.out.len() as i32
        }
        None => -1,
    }
}

/// 7 ints: loaded, write locked, dirty, active, motion, pos, len
#[no_mangle]
pub unsafe extern "C" fn rusty8_status(h: *mut Host, kind: u32, unit: usize) -> *const i32 {
    let h = &mut *h;
    let s = MediaKind::from_u8(kind as u8).map(|k| h.m.io.status(k, unit, h.m.now)).unwrap_or_default();
    h.status = [
        s.loaded as i32, s.write_locked as i32, s.dirty as i32, s.active as i32, s.motion as i32, s.pos as i32, s.len as i32,
    ];
    h.status.as_ptr()
}

/// Load the bootstrap for a device and start it. 0 = ok.
#[no_mangle]
pub unsafe extern "C" fn rusty8_boot(h: *mut Host, kind: u32, unit: usize) -> u32 {
    match MediaKind::from_u8(kind as u8) {
        Some(k) => (*h).m.boot(k, unit).is_err() as u32,
        None => 1,
    }
}

/// Load a BIN or RIM format paper tape straight into memory. Start address or -1.
#[no_mangle]
pub unsafe extern "C" fn rusty8_load_bin(h: *mut Host, ptr: *mut u8, len: usize) -> i32 {
    let tape = take(ptr, len);
    match (*h).m.load_bin(&tape) {
        Ok(start) => start as i32,
        Err(_) => -1,
    }
}
