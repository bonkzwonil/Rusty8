//! PDP-8 machine: CPU, memory, devices, front panel. No I/O with the host here;
//! frontends (CLI, WebAssembly) feed bytes in and take bytes out.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod cpu;
mod eae;
pub mod io;
pub mod load;
pub mod panel;

pub use cpu::{Cpu, Machine, Model};
pub use io::{Io, IotCtx, MediaKind, UnitStatus};
pub use panel::Lamps;

/// Emulated time in units of 100 ns.
pub type Ticks = u64;
pub const TICKS_PER_SEC: Ticks = 10_000_000;
pub const NEVER: Ticks = Ticks::MAX;
