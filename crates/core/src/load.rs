//! Bootstraps and BIN/RIM tapes.
use crate::io::{paper, rf08, rk8e, rx8e, tc08};
use crate::{Machine, MediaKind};
use alloc::vec::Vec;

/// Words to load, each with its 15-bit address, and the start address if the tape has one.
struct Tape {
    words: Vec<(u16, u16)>,
    start: Option<u16>,
}

impl Machine {
    /// Deposit the bootstrap of a device and start it.
    pub fn boot(&mut self, kind: MediaKind, unit: usize) -> Result<(), &'static str> {
        let (start, words) = match kind {
            MediaKind::Reader => paper::bootstrap(unit),
            MediaKind::Punch => Err("The punch cannot boot"),
            MediaKind::Dectape => tc08::bootstrap(unit),
            MediaKind::Rk05 => rk8e::bootstrap(unit),
            MediaKind::Rx01 => rx8e::bootstrap(unit),
            MediaKind::Rf08 => rf08::bootstrap(unit),
        }?;
        self.reset(start);
        for (a, w) in words {
            self.write(a, w);
        }
        self.running = true;
        Ok(())
    }

    /// Load a BIN or RIM tape into memory. Returns the start address on the tape,
    /// or 0o200 if it has none. The machine is not started.
    pub fn load_bin(&mut self, tape: &[u8]) -> Result<u16, &'static str> {
        // Anything (a title, say) may come before the leader, but a tape may also lack a leader
        let leader = tape.windows(8).position(|w| w.iter().all(|&b| b == 0o200)).unwrap_or(0);
        let t = rim(tape).or_else(|| bin(tape).ok());
        let t = match t {
            Some(t) => t,
            None => bin(&tape[leader..])?,
        };
        for (a, w) in t.words {
            self.write(a, w);
        }
        Ok(t.start.unwrap_or(0o200))
    }
}

/// Leader: 0200 and blank tape
fn skip_leader(tape: &[u8]) -> &[u8] {
    let n = tape.iter().position(|&b| b != 0 && b != 0o200).unwrap_or(tape.len());
    &tape[n..]
}

/// RIM: nothing but pairs of address and contents, no checksum.
/// A BIN tape always ends with two data words (the last is the checksum), so it never fits.
fn rim(tape: &[u8]) -> Option<Tape> {
    let t = skip_leader(tape);
    let t = &t[..t.iter().position(|&b| b == 0o200).unwrap_or(t.len())];
    if t.is_empty() || t.len() % 4 != 0 {
        return None;
    }
    let mut words = Vec::new();
    for f in t.chunks_exact(4) {
        if f[0] & 0o300 != 0o100 || (f[1] | f[2] | f[3]) & 0o300 != 0 {
            return None;
        }
        words.push(((f[0] as u16 & 0o77) << 6 | f[1] as u16, (f[2] as u16) << 6 | f[3] as u16));
    }
    // The BIN loader itself comes on such a tape and starts at the top of the field
    let start = words.iter().any(|w| w.0 == 0o7777).then_some(0o7777);
    Some(Tape { words, start })
}

/// BIN: leader, words (channel 7 = address, 3x0 = field), checksum, trailer.
/// Text between two rubouts is ignored.
fn bin(tape: &[u8]) -> Result<Tape, &'static str> {
    let (mut field, mut addr, mut sum) = (0u16, 0u16, 0u16);
    // The word read last waits here, because it may turn out to be the checksum
    let mut last: Option<(u16, u8, u8)> = None;
    let mut hi: Option<u8> = None;
    let mut words = Vec::new();
    let (mut start, mut skip) = (None, false);
    for &b in tape {
        if b == 0o377 {
            skip = !skip;
            continue;
        }
        if skip {
            continue;
        }
        match b {
            0o300.. => field = (b as u16 & 0o70) << 9,
            0o200 if last.is_some() || hi.is_some() => break,
            0o200 => {}
            0o201.. => return Err("Not a BIN tape"),
            0 if last.is_none() && hi.is_none() => {} // blank leader
            _ => match hi.take() {
                None => {
                    // the next word begins, so the one before was not the checksum
                    if let Some((f, h, l)) = last.take() {
                        sum = sum.wrapping_add(h as u16 + l as u16);
                        let w = (h as u16 & 0o77) << 6 | l as u16;
                        if h & 0o100 != 0 {
                            addr = w;
                            start = Some(f | w);
                        } else {
                            words.push((f | addr, w));
                            addr = (addr + 1) & 0o7777;
                            start = None;
                        }
                    }
                    hi = Some(b);
                }
                Some(_) if b & 0o100 != 0 => return Err("Not a BIN tape"),
                Some(h) => last = Some((field, h, b)),
            },
        }
    }
    match last {
        Some((_, h, l)) if hi.is_none() && h & 0o100 == 0 && !words.is_empty() => {
            if (h as u16) << 6 | l as u16 != sum & 0o7777 {
                return Err("Checksum error on the tape");
            }
            Ok(Tape { words, start })
        }
        _ => Err("Not a BIN tape"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Model;

    fn word(t: &mut Vec<u8>, sum: &mut u16, mark: u8, w: u16) {
        let f = [(w >> 6) as u8 | mark, w as u8 & 0o77];
        *sum += f[0] as u16 + f[1] as u16;
        t.extend(f);
    }

    #[test]
    fn bin_with_title_fields_and_start() {
        let mut t = b"TITLE\x80\x90".to_vec();
        let mut sum = 0;
        t.extend([0o200; 9]);
        word(&mut t, &mut sum, 0o100, 0o200);
        word(&mut t, &mut sum, 0, 0o7402);
        t.extend(b"\xffcomment\xff");
        t.push(0o320);
        word(&mut t, &mut sum, 0o100, 0o7777);
        word(&mut t, &mut sum, 0, 0o1234);
        word(&mut t, &mut sum, 0, 0o4321);
        word(&mut t, &mut sum, 0o100, 0o400);
        t.extend([(sum >> 6) as u8 & 0o77, sum as u8 & 0o77, 0o200, 0o200]);
        let mut m = Machine::new(Model::E);
        assert_eq!(m.load_bin(&t), Ok(0o20400));
        assert_eq!([m.read(0o200), m.read(0o27777), m.read(0o20000)], [0o7402, 0o1234, 0o4321]);
        let n = t.len() - 3;
        t[n] ^= 1;
        assert!(m.load_bin(&t).is_err());
        assert!(m.load_bin(b"no tape").is_err());
        assert!(m.load_bin(&[]).is_err());
    }

    #[test]
    fn rim_tape() {
        let mut m = Machine::new(Model::E);
        assert_eq!(m.load_bin(&[0o200, 0o102, 0, 0o74, 2, 0o102, 1, 0o12, 0o34, 0o200]), Ok(0o200));
        assert_eq!([m.read(0o200), m.read(0o201)], [0o7402, 0o1234]);
    }
}
