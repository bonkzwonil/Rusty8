//! Random machine states for the comparisons with other emulators.
#![allow(dead_code)]
use std::path::PathBuf;

/// Small pseudo random generator (xorshift64*), so that every run is the same.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 16
    }

    pub fn below(&mut self, n: u16) -> u16 {
        (self.next() % n as u64) as u16
    }

    pub fn flag(&mut self) -> bool {
        self.next() & 1 != 0
    }

    /// 12 bits, every third time a value with an edge
    pub fn word(&mut self) -> u16 {
        const EDGE: [u16; 12] = [0, 1, 2, 0o17, 0o37, 0o3777, 0o4000, 0o4001, 0o6000, 0o7776, 0o7777, 0o2000];
        if self.below(3) == 0 { EDGE[self.below(12) as usize] } else { self.below(4096) }
    }

    /// A likely instruction: memory reference, operate, or an IOT of `iots`.
    pub fn instruction(&mut self, iots: &[u16]) -> u16 {
        match self.below(16) {
            0..=7 => {
                let ir = self.below(0o6000);
                // half of the zero page references go through the counting locations
                if ir & 0o600 == 0o400 && self.flag() { ir & 0o7407 | 0o10 } else { ir }
            }
            8..=10 => 0o7000 | self.below(256),
            11 | 12 => 0o7401 | self.below(256) & 0o376,
            // few HLTs
            13 => 0o7400 | self.below(256) & if self.below(8) == 0 { 0o376 } else { 0o374 },
            _ => iots[self.below(iots.len() as u16) as usize],
        }
    }
}

/// Directory for generated files, below the (ignored) target directory.
pub fn tmp(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

pub fn octal(v: &[u16]) -> String {
    v.iter().map(|x| format!("{x:o} ")).collect()
}
