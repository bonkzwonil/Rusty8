//! TSS/8 on RF08: time sharing with user mode traps, clock and five terminals.
mod disk_common;
use disk_common::{load, Pdp8};
use rusty8_core::MediaKind::Rf08;

const INIT: &str = "web/media/tss8/tss8_init.bin";
const DISK: &str = "web/media/tss8/tss8_rf.dsk";

/// BASIC has no prompt.
const READY: &str = "READY\r\n\r\n";

#[test]
fn two_users_at_the_same_time() {
    let Some([init, disk]) = load([INIT, DISK]) else { return };
    let mut p = Pdp8::new(false);
    p.attach(Rf08, 0, &disk);
    p.m.load_bin(&init).unwrap();
    p.start(0o24200);
    p.wait(0, &["ETC?"], 10);
    p.send(0, "START\r", &["YEAR:"], 10);
    p.send(0, "03-30-74\r", &["HR:MIN -"], 10); // two digits for the month
    p.m.io.type_bytes(0, b"10:15\r", p.m.now);
    p.run_ms(3000);

    // console and line 40/41; both compute at the same time
    for (line, job) in [(0, "JOB 01  [00,02]  K00"), (1, "JOB 02  [00,02]  K01")] {
        p.send(line, "\r", &["\n."], 10);
        let out = p.send(line, "LOGIN 2 LXHE\r", &["\n."], 20);
        assert!(out.contains(job), "{out}");
        p.send(line, "R BASIC\r", &["OLD--"], 20);
        p.send(line, "NEW\r", &["NAME--"], 20);
        p.send(line, "SUM\r", &[READY], 20);
        let first = format!("10 FOR I=1 TO {}", 2000 + line * 1000);
        for l in [&first, "20 LET S=S+I*I", "30 NEXT I", "40 PRINT \"SUM\";S", "50 END"] {
            p.m.io.type_bytes(line, format!("{l}\r").as_bytes(), p.m.now);
            p.run_ms(300);
        }
    }
    for line in [0, 1] {
        p.m.io.type_bytes(line, b"RUN\r", p.m.now);
    }
    p.run_ms(1000);
    let user_mode = (0..1000).filter(|_| { p.run_ms(1); p.m.cpu.uf }).count();
    assert!(user_mode > 500, "{user_mode} of 1000 samples in user mode");
    let both = p.send(2, "\r", &["\n."], 10) + &p.send(2, "LOGIN 1 VH3M\r", &["\n."], 20) + &p.send(2, "SYSTAT\r", &["\n."], 60);
    assert!(both.matches("BASIC").count() == 2, "{both}");
    for line in [0, 1] {
        if !p.log[line].trim_end().ends_with("READY") {
            p.wait(line, &[READY], 300);
        }
    }
    println!("{both}\n{}\n{}", p.log[0], p.log[1]);
    // 2000*2001*4001/6 and 3000*3001*6001/6
    assert!(p.log[0].contains("SUM 2.6686"), "{}", p.log[0]);
    assert!(p.log[1].contains("SUM 9.0045"), "{}", p.log[1]);
}
