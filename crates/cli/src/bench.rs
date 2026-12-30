//! `--bench`: instructions per second of the CPU loop.
use rusty8_core::{Machine, Model, TICKS_PER_SEC};
use std::time::Instant;

/// Each starts at 200.
const PROGRAMS: [(&str, &[u16]); 3] = [
    // ISZ 20; JMP .-1; ISZ 21; JMP 200; JMP 200
    ("count", &[0o2020, 0o5200, 0o2021, 0o5200, 0o5200]),
    // TAD I 10; CLL RAL; AND 210; DCA I 11; TAD 211; SZA; JMP 200; JMP 200; 7707; 1
    ("mixed", &[0o1410, 0o7104, 0o0210, 0o3411, 0o1211, 0o7440, 0o5200, 0o5200, 0o7707, 1]),
    // KSF; JMP .-1
    ("wait for key", &[0o6031, 0o5200]),
];

pub fn run() {
    for (name, words) in PROGRAMS {
        for lamps in [false, true] {
            let mut m = Machine::new(Model::E);
            for (i, w) in words.iter().enumerate() {
                m.write(0o200 + i as u16, *w);
            }
            // pointers to field 1, which takes the results
            m.write(0o10, 0);
            m.write(0o11, 0);
            m.reset(0o200);
            m.cpu.df = 1;
            m.running = true;
            let t = Instant::now();
            let slice = TICKS_PER_SEC / 100;
            while t.elapsed().as_secs_f64() < 1.0 {
                let end = m.now + slice;
                if lamps { m.run_until_lamps(end) } else { m.run_until(end) }
            }
            let s = t.elapsed().as_secs_f64();
            println!("{name:13} {} {:6.1} MIPS, {:4.0} x real time", if lamps { "with lamps   " } else { "without lamps" },
                m.icount as f64 / s / 1e6, m.now as f64 / TICKS_PER_SEC as f64 / s);
        }
    }
}
