//! Raw mode and size of the terminal, without dependencies.

use std::ffi::c_ulong;
use std::io::IsTerminal;
use std::sync::OnceLock;

/// `struct termios`, only passed around. It has 60 bytes in glibc and 72 on macOS.
type Termios = [u64; 32];

extern "C" {
    fn tcgetattr(fd: i32, t: *mut Termios) -> i32;
    fn tcsetattr(fd: i32, when: i32, t: *const Termios) -> i32;
    fn cfmakeraw(t: *mut Termios);
    fn ioctl(fd: i32, request: c_ulong, ...) -> i32;
}

const TCSADRAIN: i32 = 1;
const TIOCGWINSZ: c_ulong = if cfg!(target_os = "macos") { 0x4008_7468 } else { 0x5413 };

/// The settings to go back to; empty if standard input is not a terminal
static COOKED: OnceLock<Termios> = OnceLock::new();

/// Remember the present settings, and restore them should the program panic.
/// False if standard input is not a terminal.
pub fn init() -> bool {
    let mut t = [0; 32];
    // SAFETY: the buffer is larger than any termios
    if !std::io::stdin().is_terminal() || unsafe { tcgetattr(0, &mut t) } != 0 {
        return false;
    }
    if COOKED.set(t).is_ok() {
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            raw(false);
            hook(p);
        }));
    }
    true
}

/// Raw = every key goes to the program at once, Ctrl-C included.
pub fn raw(on: bool) {
    if let Some(cooked) = COOKED.get() {
        let mut t = *cooked;
        // SAFETY: `t` came from tcgetattr
        unsafe {
            if on {
                cfmakeraw(&mut t);
            }
            tcsetattr(0, TCSADRAIN, &t);
        }
    }
}

/// Columns and rows
pub fn size() -> (usize, usize) {
    let mut w = [0u16; 4]; // rows, columns, pixels
    // SAFETY: `struct winsize` has four u16
    let ok = unsafe { ioctl(0, TIOCGWINSZ, &mut w) } == 0;
    if ok && w[0] > 0 && w[1] > 0 { (w[1] as usize, w[0] as usize) } else { (80, 24) }
}
