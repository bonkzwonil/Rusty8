//! The program from outside: script mode, prompt through a pipe, exit status, files.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Prints a dot, then echoes what is typed; `!` halts.
/// 200: CLA CLL; TAD 220 (256 = dot); TLS; TSF; JMP .-1; KSF; JMP .-1; KRB; TLS; TAD 221; SZA CLA; JMP 203; HLT
const ECHO: [u16; 18] = [
    0o7300, 0o1220, 0o6046, 0o6041, 0o5203, 0o6031, 0o5205, 0o6036, 0o6046, 0o1221, 0o7640, 0o5203, 0o7402, 0, 0, 0,
    0o256, 0o7537,
];

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("echo.bin"), bin_tape(0o200, &ECHO)).unwrap();
    d
}

/// A BIN format tape: leader, origin, words, checksum, trailer.
fn bin_tape(start: u16, words: &[u16]) -> Vec<u8> {
    let frames = |w: u16, mark: u8| [(w >> 6) as u8 & 0o77 | mark, w as u8 & 0o77];
    let mut body: Vec<u8> = frames(start, 0o100).into();
    body.extend(words.iter().flat_map(|w| frames(*w, 0)));
    let sum = body.iter().fold(0u16, |s, b| s.wrapping_add(*b as u16)) & 0o7777;
    body.extend(frames(sum, 0));
    [vec![0o200; 16], body, vec![0o200; 16]].concat()
}

fn rusty8(dir: &Path, args: &[&str], input: &str) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_rusty8"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    c.wait_with_output().unwrap()
}

fn script(dir: &Path, text: &str, more: &[&str]) -> (Option<i32>, String, String) {
    std::fs::write(dir.join("s.txt"), text).unwrap();
    let args = [&["--load", "echo.bin", "--start", "200", "--script", "s.txt"], more].concat();
    let o = rusty8(dir, &args, "");
    (o.status.code(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

#[test]
fn script_dialogue() {
    let d = dir("dialogue");
    let text = "# talk\nwait .\nsend hello\nwait HELLO\nsend a\\s!\nhalt\ndo regs\n";
    let a = script(&d, text, &[]);
    assert_eq!(a.0, Some(0), "{a:?}");
    assert!(a.1.starts_with(".HELLOA !PC 00215"), "{a:?}");
    assert_eq!(a, script(&d, text, &[]), "two runs differ");
}

#[test]
fn script_failures() {
    let d = dir("failures");
    let (code, _, err) = script(&d, "limit 0.5\nwait .\n\nwait nothing\n", &[]);
    assert_eq!(code, Some(1));
    assert!(err.contains("s.txt:4: waited for \"nothing\": not within 0.5 s"), "{err}");
    let (code, _, err) = script(&d, "send !\nwait nothing\n", &[]);
    assert_eq!(code, Some(1));
    assert!(err.contains("halted"), "{err}");
    let (code, _, err) = script(&d, "wait .\nspeak up\n", &[]);
    assert_eq!(code, Some(2));
    assert!(err.contains("s.txt:2: speak: no such command"), "{err}");
}

#[test]
fn wrong_usage() {
    let d = dir("usage");
    for (args, text) in [
        (&["os8.rk05"][..], "--rk0 os8.rk05"),
        (&["--rk7", "x"], "--rk7: no such option"),
        (&["--rk0", "none,ro"], "none"),
        (&["--baud", "fast"], "--baud fast"),
        (&["--script"], "needs a value"),
    ] {
        let o = rusty8(&d, args, "");
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(err.contains(text), "{args:?}: {err}");
    }
    let help = String::from_utf8(rusty8(&d, &["--help"], "").stdout).unwrap();
    assert!(help.contains("--script") && help.contains("--rk0"));
    assert!(help.lines().all(|l| l.len() <= 100));
}

#[test]
fn prompt() {
    let d = dir("prompt");
    let o = rusty8(&d, &["--load", "echo.bin", "--start", "200"],
        "\x05e 200-201\nd 300 1234 7402\ne 300-301\nstep\nbogus\ndep 9 1\ngo 301\nq\n");
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(o.status.code(), Some(0));
    for text in [
        "00200  7300 1220", "00300  1234 7402", "bogus: no such command", "9: not an octal number", "Halted before 00302",
    ] {
        assert!(out.contains(text), "{text}: {out}");
    }
}

/// The punch file is written on exit and on detach, but not after a failure or with --discard.
#[test]
fn media_are_written_back() {
    let d = dir("media");
    // 400: CLA CLL CMA; PLS; PSF; JMP .-1; HLT
    let punch = "do deposit 400 7340 6026 6021 5202 7402\ndo deposit 403 5402\ndo deposit pc 400\n";
    let punch = &punch.replace("5402", "5202");
    let args = ["--ptp", "out.bin"];
    let file = d.join("out.bin");
    let r = script(&d, &format!("{punch}run 0.5\nwait never\n"), &args);
    assert_eq!(r.0, Some(1));
    assert!(!file.exists());
    script(&d, &format!("{punch}halt\n"), &[args[0], args[1], "--discard"]);
    assert!(!file.exists());
    let r = script(&d, &format!("{punch}halt\n"), &args);
    assert_eq!(r.0, Some(0), "{r:?}");
    assert_eq!(std::fs::read(&file).unwrap(), [0o377]);
    let r = script(&d, &format!("do attach ptp two.bin\n{punch}halt\ndo detach ptp\nwait never\n"), &[]);
    assert_eq!(r.0, Some(1));
    assert_eq!(std::fs::read(d.join("two.bin")).unwrap(), [0o377]);
}
