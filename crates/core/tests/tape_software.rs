//! Starts every entry of tools/media-catalog.txt that is present and talks to it.
mod disk_common;
mod tape_common;
use disk_common::Pdp8;
use rusty8_core::MediaKind::{self, *};
use tape_common::media;

const OS8: &str = "os8/al-4711c-ba-os8-v3d-1.1978.tu56";

/// File, then pairs of input and what the answer must contain. The first input is
/// normally empty. `|` in an input is a pause.
const TALKS: &[(&str, &[(&str, &str)])] = &[
    (OS8, &[("", "\n."), ("DIR\r", "PAL8  .SV  19")]),
    ("os8/al-4712c-ba-os8-v3d-2.1978.tu56", &[("", "\n."), ("DIR DTA1:\r", "FREE BLOCKS")]),
    ("os8/al-4761c-ba-os8-v3d-ext.1978.tu56", &[("", "\n."), ("DIR DTA1:\r", "FREE BLOCKS")]),
    ("os8/al-4549d-ba-fr4-v3d-1.1978.tu56", &[("", "\n."), ("DIR DTA1:\r", "FREE BLOCKS")]),
    ("os8/al-5596d-ba-fr4-v3d-2.1978.tu56", &[("", "\n."), ("DIR DTA1:\r", "FREE BLOCKS")]),
    ("os8/al-5642a-ba-macrel-linker.1978.tu56", &[("", "\n."), ("DIR DTA1:\r", "FREE BLOCKS")]),
    ("tss8/tss8_init.bin", &[("", "ETC?"), ("START\r", "YEAR:"), ("03-30-74\r", "HR:MIN -"), ("10:15\r|\r", "."), ("LOGIN 2 LXHE\r", "JOB 01")]),
    ("dec/focal69.pt", &[("", "*"), ("TYPE FSQT(2)\r", "1.4142")]),
    ("dec/binloader.pt", &[("", "")]),
    ("simh-os8/Disks/os8_rx.dsk", &[("", "\n."), ("DIR\r", "BASIC .SV")]),
    ("simh-os8/Disks/os8f4_rx.dsk", &[("", "\n."), ("DIR\r", "FRTS  .SV")]),
    ("pdp8online/baird_games.rx01", &[("", "WUMPUS"), ("R CHESS\r", "YOUR MOVE?"), ("\x03", "\n."), ("R SPACWR\r", "?")]),
    ("pdp8online/diag-games-kermit.rk05", &[("", "DIAGNOSTIC SYSTEM"), ("DIR\r", "MUSIC .SV"), ("R CHESS\r", "YOUR MOVE?")]),
    ("pdp8online/disk2.fortran.rk05", &[("", "\n."), ("DIR\r", "FORLIB.RL")]),
    ("pdp8online/multos8.rk05", &[("", "\n."), ("DATE 30-DEC-75\r", "\n."), ("R MULTOS\r", "MULTOS")]),
    ("pdp8online/tc08diag.tu56", &[("", "\n."), ("DIR\r", "TCBASX.DG")]),
    ("tapes/focal71.bin", &[("", "*"), ("TYPE FSQT(2)\r", "1.4142")]),
    ("tapes/chess.bin", &[("", "4143"), ("6343\r", "6343")]),
    ("tapes/8k-basic.ptp", &[("", "READY."), ("10 PRINT SQR(2)\r|20 END\r|RUN\r", "1.414214")]),
    ("tapes/edu10-basic.ptp", &[("", "OPTION LETTER?"), ("G", "0 OR 1?"), ("1", "READY."), ("10 PRINT 2+3\r|20 END\r|RUN\r", " 5 ")]),
    ("slyngstad/misc/blackjack-pb", &[("", "SHUFFLE"), ("2\r", "YOUR WAGER?")]),
    ("slyngstad/misc/chess-endgame-pb", &[("", "YOU PLAY WHITE KING")]),
];

fn kind(s: &str) -> MediaKind {
    match s {
        "reader" => Reader,
        "dectape" => Dectape,
        "rk05" => Rk05,
        "rx01" => Rx01,
        "rf08" => Rf08,
        _ => panic!("unknown kind {s}"),
    }
}

/// Give the program time until the text has come and the line is quiet for half a second.
fn wait(p: &mut Pdp8, from: usize, text: &str) -> bool {
    let mut quiet = 0;
    for _ in 0..900 {
        let n = p.log[0].len();
        p.run_ms(100);
        quiet = if p.log[0].len() == n { quiet + 1 } else { 0 };
        if quiet >= 5 && p.log[0][from..].contains(text) {
            return true;
        }
    }
    false
}

#[test]
fn every_entry_starts() {
    let list = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/media-catalog.txt")).unwrap();
    let mut failed = Vec::new();
    for line in list.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split('|').map(str::trim).collect();
        let [file, k, unit, _, start, mounts, ..] = f[..] else { panic!("{line}") };
        let talk = TALKS.iter().find(|t| t.0 == file).unwrap_or_else(|| panic!("no test for {file}")).1;
        let Some(image) = media(file) else { continue };
        let mut p = Pdp8::new(file != "tss8/tss8_init.bin");
        p.m.io.tc08.fast = true;
        for m in mounts.split_whitespace() {
            let v: Vec<&str> = m.split(':').collect();
            p.attach(kind(v[0]), v[1].parse().unwrap(), &media(v[2]).unwrap());
        }
        if k == "bin" {
            let at = p.m.load_bin(&image).unwrap();
            p.start(if start.is_empty() { at } else { u16::from_str_radix(start, 8).unwrap() });
        } else {
            let unit: usize = unit.parse().unwrap();
            if unit != 0 {
                let Some(os8) = media(OS8) else { continue };
                p.attach(Dectape, 0, &os8);
            }
            p.attach(kind(k), unit, &image);
            p.m.boot(kind(k), 0).unwrap();
        }
        for (input, answer) in talk {
            let from = p.log[0].len();
            for part in input.split('|') {
                let bytes: Vec<u8> = part.bytes().map(|b| b | 0x80).collect(); // as a Teletype sends it
                p.m.io.type_bytes(0, &bytes, p.m.now);
                if input.contains('|') {
                    p.run_ms(3000);
                }
            }
            if !wait(&mut p, from, answer) {
                failed.push(format!("{file}: {input:?} not answered with {answer:?}, PC {:o}:\n{}", p.m.pc15(), p.log[0]));
                break;
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
}
