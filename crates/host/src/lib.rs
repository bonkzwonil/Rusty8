//! What the command line program and the daemon have in common: options, image
//! files, real-time pacing, signals.
//!
//! ```no_run
//! # fn main() -> Result<(), String> {
//! let (opt, rest) = rusty8_host::Options::parse(std::env::args().skip(1))?;
//! // `rest` holds the arguments this library does not know, in their order
//! let (mut m, mut drives) = opt.setup()?;
//! let stop = rusty8_host::catch_signals();
//! let mut pacer = rusty8_host::Pacer::new(opt.speed);
//! while !stop.load(std::sync::atomic::Ordering::Relaxed) {
//!     let wait = pacer.run(&mut m, false);
//!     // ... m.io.take_output(0), m.io.type_bytes(0, ..) ...
//!     std::thread::sleep(wait);
//! }
//! drives.save(&m)?;
//! # Ok(()) }
//! ```

mod drives;
mod options;
mod pacer;

pub use drives::{write_safely, Drives, Pending};
pub use options::{parse_octal, parse_speed, parse_unit, unit_name, units, MediaSpec, Options, HELP};
pub use pacer::Pacer;

use std::sync::atomic::{AtomicBool, Ordering};

static STOP: AtomicBool = AtomicBool::new(false);

/// From now on SIGTERM, SIGINT and SIGHUP only set the returned flag. A second
/// signal does nothing more, so images are always written completely.
pub fn catch_signals() -> &'static AtomicBool {
    extern "C" fn handler(_: i32) {
        STOP.store(true, Ordering::Relaxed);
    }
    extern "C" {
        fn signal(sig: i32, f: extern "C" fn(i32)) -> usize;
    }
    const HUP_INT_TERM: [i32; 3] = [1, 2, 15];
    for s in HUP_INT_TERM {
        // SAFETY: the handler only stores to an atomic, which is allowed in a signal
        unsafe { signal(s, handler) };
    }
    &STOP
}
