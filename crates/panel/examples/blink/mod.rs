//! A small program that makes the lamps blink: a bit walks through AC and link, a pointer
//! through memory, with subroutine calls, multiplier register and terminal output between.

use rusty8_core::{Machine, Model};

const PROGRAM: &[(u16, u16)] = &[
    (0o10, 0o0001), // the walking bit
    (0o11, 0o0000), // counter of the delay
    (0o12, 0o1234), // pointer
    (0o200, 0o7300), // CLA CLL
    (0o201, 0o1010), // TAD 10
    (0o202, 0o7004), // RAL
    (0o203, 0o7430), // SZL
    (0o204, 0o7001), // IAC
    (0o205, 0o3010), // DCA 10
    (0o206, 0o1010), // TAD 10
    (0o207, 0o7421), // MQL
    (0o210, 0o1412), // TAD I 12
    (0o211, 0o5217), // JMP 217
    (0o212, 0o2012), // ISZ 12
    (0o213, 0o7000), // NOP
    (0o214, 0o7411), // NMI: moves the step counter
    (0o215, 0o6046), // TLS
    (0o216, 0o5200), // JMP 200
    (0o217, 0o7200), // CLA
    (0o220, 0o1010), // TAD 10
    (0o221, 0o4240), // JMS 240
    (0o222, 0o5212), // JMP 212
    (0o240, 0o0000), // subroutine: delay
    (0o241, 0o6211), // CDF 10
    (0o242, 0o2011), // ISZ 11
    (0o243, 0o5242), // JMP .-1
    (0o244, 0o6201), // CDF 0
    (0o245, 0o5640), // JMP I 240
];

pub fn machine() -> Machine {
    let mut m = Machine::new(Model::I);
    m.eae = true;
    for (a, w) in PROGRAM {
        m.write(*a, *w);
    }
    m.reset(0o200);
    m.sr = 0o200;
    m.running = true;
    m
}
