//! `--script`: a dialogue with the machine in emulated time, for tests.

use crate::session::Session;
use rusty8_core::{Ticks, TICKS_PER_SEC};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::Ordering;

/// Output is looked at this often (1 ms), so runs do not depend on the host.
const SLICE: Ticks = TICKS_PER_SEC / 1000;

#[derive(Debug, PartialEq)]
pub enum Command {
    Wait(Vec<u8>),
    Send(Vec<u8>),
    Halt,
    Run(f64),
    Limit(f64),
    Do(String),
}

pub fn seconds(s: &str) -> Result<f64, String> {
    s.parse().ok().filter(|v: &f64| (0.0..1e9).contains(v)).ok_or(format!("{s}: not a number of seconds"))
}

fn unescape(s: &str) -> Result<Vec<u8>, String> {
    let mut v = Vec::new();
    let mut it = s.bytes();
    while let Some(b) = it.next() {
        if b != b'\\' {
            v.push(b);
            continue;
        }
        v.push(match it.next() {
            Some(b'r') => b'\r',
            Some(b'n') => b'\n',
            Some(b't') => b'\t',
            Some(b'e') => 0o33,
            Some(b's') => b' ',
            Some(b'\\') => b'\\',
            Some(b'x') => {
                let mut digit = || it.next().and_then(|c| (c as char).to_digit(16)).ok_or("\\x needs two hex digits");
                (digit()? * 16 + digit()?) as u8
            }
            _ => return Err("unknown \\ sequence; there are \\r \\n \\t \\e \\s \\\\ \\xHH".into()),
        });
    }
    Ok(v)
}

/// Commands with their line numbers. Errors begin with the line number, too.
pub fn parse(file: &Path) -> Result<Vec<(usize, Command)>, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!(" {e}"))?;
    let mut v = Vec::new();
    for (n, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        v.push((n, parse_line(line).map_err(|e| format!("{n}: {e}"))?));
    }
    Ok(v)
}

fn parse_line(line: &str) -> Result<Command, String> {
    let (word, arg) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let arg = arg.trim();
    if arg.is_empty() != (word == "halt") {
        return Err(if word == "halt" { "halt takes no value".into() } else { format!("{word}: nothing after it") });
    }
    Ok(match word {
        "wait" => Command::Wait(unescape(arg)?),
        "send" => Command::Send(unescape(arg)?),
        "halt" => Command::Halt,
        "run" => Command::Run(seconds(arg)?),
        "limit" => Command::Limit(seconds(arg)?),
        "do" => Command::Do(arg.to_string()),
        _ => return Err(format!("{word}: no such command; there are wait, send, halt, run, limit, do")),
    })
}

/// Run the commands. The error says at which line it went wrong.
pub fn run(s: &mut Session, commands: Vec<(usize, Command)>, mut limit: f64) -> Result<(), String> {
    // printed, but not yet matched by a `wait`
    let mut seen: Vec<u8> = Vec::new();
    for (n, c) in commands {
        let ticks = |secs: f64| (secs * TICKS_PER_SEC as f64) as Ticks;
        let done = match c {
            Command::Limit(v) => {
                limit = v;
                Ok(())
            }
            Command::Send(text) => {
                let keys: Vec<u8> = text.into_iter().map(|b| s.tty[0].typed(b)).collect();
                s.m.io.type_bytes(0, &keys, s.m.now);
                Ok(())
            }
            Command::Do(line) => {
                let mut out = String::new();
                let r = s.command(&line, &mut out);
                print!("{out}");
                if s.quit {
                    return Ok(());
                }
                r
            }
            Command::Run(secs) => {
                advance(s, ticks(secs), &mut seen, |_| false).map(|_| ())
            }
            Command::Halt => match advance(s, ticks(limit), &mut seen, |_| false) {
                Ok(_) if s.m.running => Err(format!("still running after {limit} s at {}", s.next_instruction())),
                r => r.map(|_| ()),
            },
            Command::Wait(text) => {
                let found = advance(s, ticks(limit), &mut seen, |seen| match find(seen, &text) {
                    Some(i) => {
                        seen.drain(..i + text.len());
                        true
                    }
                    None => {
                        // all but a possible beginning of the text is of no more use
                        let keep = seen.len().min(text.len().max(200));
                        seen.drain(..seen.len() - keep);
                        false
                    }
                });
                match found {
                    Ok(false) => {
                        let why = if s.m.running { format!("not within {limit} s") } else { "the machine has halted".into() };
                        Err(format!("waited for \"{}\": {why}, next {}\nlast output: \"{}\"", text.escape_ascii(),
                            s.next_instruction(), seen.escape_ascii()))
                    }
                    r => r.map(|_| ()),
                }
            }
        };
        done.map_err(|e| format!("{n}: {e}"))?;
    }
    Ok(())
}

/// Let `time` pass, or less if the machine halts or `found` says so (then true).
fn advance(s: &mut Session, time: Ticks, seen: &mut Vec<u8>, mut found: impl FnMut(&mut Vec<u8>) -> bool) -> Result<bool, String> {
    let end = s.m.now + time;
    loop {
        if found(seen) {
            return Ok(true);
        }
        if !s.m.running || s.m.now >= end {
            return Ok(false);
        }
        if s.stop.load(Ordering::Relaxed) {
            return Err("interrupted".into());
        }
        s.m.run_until(end.min(s.m.now + SLICE));
        let text = s.tty[0].printed(s.m.io.take_output(0));
        if !text.is_empty() {
            let mut out = std::io::stdout();
            out.write_all(&text).and_then(|()| out.flush()).map_err(|e| e.to_string())?;
            seen.extend(text);
        }
    }
}

fn find(text: &[u8], what: &[u8]) -> Option<usize> {
    text.windows(what.len()).position(|w| w == what)
}

#[test]
fn lines() {
    assert_eq!(parse_line(r"send DIR\r\x03\\"), Ok(Command::Send(b"DIR\r\x03\\".to_vec())));
    assert_eq!(parse_line("wait   .\\s"), Ok(Command::Wait(b". ".to_vec())));
    assert_eq!(parse_line("halt"), Ok(Command::Halt));
    for bad in ["halt 3", "wait", "send \\q", "send \\x1", "run fast", "run -1", "foo bar"] {
        assert!(parse_line(bad).is_err(), "{bad}");
    }
}
