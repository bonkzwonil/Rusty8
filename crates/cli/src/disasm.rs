//! One instruction in PAL-like notation, for `regs`, `step` and `list`.

const BASIC: [&str; 6] = ["AND", "TAD", "ISZ", "DCA", "JMS", "JMP"];
const IOTS: [(u16, &str); 36] = [
    (0o6000, "SKON"), (0o6001, "ION"), (0o6002, "IOF"), (0o6003, "SRQ"), (0o6004, "GTF"), (0o6005, "RTF"),
    (0o6006, "SGT"), (0o6007, "CAF"), (0o6011, "RSF"), (0o6012, "RRB"), (0o6014, "RFC"), (0o6016, "RRB RFC"),
    (0o6021, "PSF"), (0o6022, "PCF"), (0o6024, "PPC"), (0o6026, "PLS"), (0o6030, "KCF"), (0o6031, "KSF"),
    (0o6032, "KCC"), (0o6034, "KRS"), (0o6035, "KIE"), (0o6036, "KRB"), (0o6040, "TFL"), (0o6041, "TSF"),
    (0o6042, "TCF"), (0o6044, "TPC"), (0o6045, "TSK"), (0o6046, "TLS"), (0o6204, "CINT"), (0o6214, "RDF"),
    (0o6224, "RIF"), (0o6234, "RIB"), (0o6244, "RMF"), (0o6254, "SINT"), (0o6264, "CUF"), (0o6274, "SUF"),
];

/// `pc` = address of the instruction (without field), for the current page.
pub fn disasm(pc: u16, ir: u16) -> String {
    match ir >> 9 {
        op @ 0..=5 => {
            let page = if ir & 0o200 != 0 { pc & 0o7600 } else { 0 };
            let i = if ir & 0o400 != 0 { " I" } else { "" };
            format!("{}{i} {:o}", BASIC[op as usize], page | ir & 0o177)
        }
        6 => match ir {
            _ if ir & 0o7704 == 0o6200 && ir & 3 != 0 => {
                format!("{} {:o}", ["", "CDF", "CIF", "CDF CIF"][ir as usize & 3], ir & 0o70)
            }
            _ => match IOTS.iter().find(|(code, _)| *code == ir) {
                Some((_, name)) => name.to_string(),
                None => format!("IOT {:o}", ir & 0o777),
            },
        },
        _ => operate(ir),
    }
}

fn operate(ir: u16) -> String {
    let mut v = Vec::new();
    let mut bits = |list: &[(u16, &'static str)]| v.extend(list.iter().filter(|(b, _)| ir & b != 0).map(|(_, n)| *n));
    if ir & 0o400 == 0 {
        bits(&[(0o200, "CLA"), (0o100, "CLL"), (0o40, "CMA"), (0o20, "CML"), (1, "IAC")]);
        v.extend(match ir >> 1 & 7 {
            1 => Some("BSW"),
            2 => Some("RAL"),
            3 => Some("RTL"),
            4 => Some("RAR"),
            5 => Some("RTR"),
            6 => Some("RAL RAR"),
            7 => Some("RTL RTR"),
            _ => None,
        });
    } else if ir & 1 == 0 {
        if ir & 0o10 == 0 {
            bits(&[(0o100, "SMA"), (0o40, "SZA"), (0o20, "SNL")]);
        } else if ir & 0o160 == 0 {
            v.push("SKP");
        } else {
            bits(&[(0o100, "SPA"), (0o40, "SNA"), (0o20, "SZL")]);
        }
        let mut bits = |list: &[(u16, &'static str)]| v.extend(list.iter().filter(|(b, _)| ir & b != 0).map(|(_, n)| *n));
        bits(&[(0o200, "CLA"), (4, "OSR"), (2, "HLT")]);
    } else {
        bits(&[(0o200, "CLA"), (0o100, "MQA"), (0o20, "MQL")]);
        match ir & 0o56 {
            0 => {}
            // the meaning of the rest depends on the EAE mode
            n => return format!("{} EAE {n:o}", v.join(" ")).trim().to_string(),
        }
    }
    if v.is_empty() { "NOP".into() } else { v.join(" ") }
}

#[test]
fn names() {
    for (pc, ir, s) in [
        (0o200, 0o1777, "TAD I 377"), (0, 0o5010, "JMP 10"), (0, 0o6203, "CDF CIF 0"), (0, 0o6211, "CDF 10"),
        (0, 0o6046, "TLS"), (0, 0o6742, "IOT 742"), (0, 0o7000, "NOP"), (0, 0o7307, "CLA CLL IAC RTL"),
        (0, 0o7402, "HLT"), (0, 0o7410, "SKP"), (0, 0o7650, "SNA CLA"), (0, 0o7521, "MQA MQL"), (0, 0o7405, "EAE 4"),
        (0, 0o7604, "CLA OSR"),
    ] {
        assert_eq!(disasm(pc, ir), s, "{ir:o}");
    }
}
