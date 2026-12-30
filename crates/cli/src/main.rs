//! `rusty8`: the machine in a terminal.

mod bench;
mod commands;
mod console;
mod ctl;
mod disasm;
mod local;
mod panel;
mod remote;
mod script;
mod session;
mod telnet;
mod term;

use rusty8_host::{catch_signals, Options};
use session::{char_time, Session, Tty};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "\
Rusty/8 - a PDP-8 in Rust, in your terminal

usage: rusty8 [options] [FILE]
       rusty8 ctl [--socket PATH] COMMAND
  rusty8 --rk0 os8.rk05 --boot rk0        OS/8 from a disk
  rusty8 --load focal.bin                 a paper tape, started at once
  rusty8 --load game.bin --baud 110       at the speed of a Teletype
  rusty8 --telnet 2330 os8.pdp8           commands from a file; terminals by telnet
  rusty8                                  just the command prompt

The PDP-8 console is in this terminal. Ctrl-E stops the machine and opens the command
prompt (`help` lists its commands); all other keys, Ctrl-C too, go to the machine.
With --telnet this terminal is the operator console all the time, and the PDP-8 console
is reached by telnet. FILE has commands to begin with, one per line. Changed media are
written back to their files on `exit`, `detach` and `save`, and when the program is
terminated.

";

const MORE: &str = "\
Terminals:
  --telnet [ADDR:]PORT  console and lines 1-4 by telnet, on five ports from here on;
                        without ADDR only from this computer. There is no password.
  --line1 [ADDR:]PORT   only this line by telnet, also --line2 to --line4
  --tty ksr|mark|7b|8b  ksr = upper case with mark parity, as DEC software expects it
                        (default); mark = small letters stay; 7b, 8b = as they are
  --baud N              speed of the console line, 110 = Teletype (default 10000)
Operator:
  --panel               show the front panel above; F2 moves the keyboard to it and back
  --panel-telnet [ADDR:]PORT   the panel alone by telnet, for a second window
  --panel-options WORDS colours true 256 16 mono, lamps circle block ascii, size auto
                        full compact, light glow noglow calm nocalm, fps=N
  --socket PATH|off     for `rusty8 ctl` (default with --telnet: $XDG_RUNTIME_DIR/rusty8.sock)
  --save-every SECONDS  write changed media back regularly, 0 = never (default with
                        --telnet 60, otherwise 0)
Other:
  --discard             never write media back to their files
  --script FILE         a dialogue without a terminal; see below
  --limit SECONDS       longest wait in a script, emulated time (default 60)
  --bench               measure the speed of the emulator
  -h, --help    -V, --version

A script has one command per line:
  wait TEXT             until the machine has printed TEXT
  send TEXT             type TEXT; \\r = RETURN, also \\n \\t \\e \\\\ \\xHH, \\s = space
  halt                  until the machine halts
  run SECONDS           let emulated time pass
  limit SECONDS         change the longest wait
  do COMMAND            a command of the prompt, e.g. do attach dt1 work.tu56
  # ...                 a comment
Only emulated time counts, so every run gives the same result. Exit status:
0 = finished, 1 = a wait failed (media are not written back then), 2 = wrong usage or
a file that cannot be read.
";

#[derive(Default)]
struct Args {
    opt: Options,
    file: Option<PathBuf>,
    telnet: Option<String>,
    panel: bool,
    panel_telnet: Option<String>,
    panel_words: Option<String>,
    lines: Vec<(usize, String)>,
    tty: Option<Tty>,
    baud: Option<u32>,
    socket: Option<String>,
    save_every: Option<u64>,
    discard: bool,
    script: Option<PathBuf>,
    limit: Option<f64>,
}

fn parse(args: Vec<String>) -> Result<Args, String> {
    let (opt, rest) = Options::parse(args)?;
    let mut a = Args { opt, ..Args::default() };
    let mut rest = rest.into_iter();
    while let Some(arg) = rest.next() {
        if arg == "--discard" {
            a.discard = true;
            continue;
        }
        if arg == "--panel" {
            a.panel = true;
            continue;
        }
        if !arg.starts_with('-') {
            if let Some(f) = a.file.replace(arg.into()) {
                return Err(format!("{}: only one FILE with commands", f.display()));
            }
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (arg, None),
        };
        const NAMES: [&str; 13] = ["--panel-telnet", "--panel-options", "--telnet", "--line1", "--line2", "--line3", "--line4", "--tty", "--baud", "--socket",
            "--save-every", "--script", "--limit"];
        if !NAMES.contains(&name.as_str()) {
            return Err(format!("{name}: no such option"));
        }
        let v = inline.or_else(|| rest.next()).ok_or(format!("{name} needs a value"))?;
        let err = |e: String| format!("{name} {e}");
        match name.as_str() {
            "--telnet" => a.telnet = Some(v),
            "--panel-telnet" => a.panel_telnet = Some(v),
            "--panel-options" => a.panel_words = Some(v),
            "--tty" => a.tty = Some(Tty::parse(&v).map_err(err)?),
            "--baud" => a.baud = Some(commands::parse_baud(&v).map_err(err)?),
            "--socket" => a.socket = Some(v),
            "--save-every" => a.save_every = Some(v.parse().map_err(|_| err(format!("{v}: not a number of seconds")))?),
            "--script" => a.script = Some(v.into()),
            "--limit" => a.limit = Some(script::seconds(&v).map_err(err)?),
            line => a.lines.push((line.as_bytes()[6] as usize - '0' as usize, v)),
        }
    }
    Ok(a)
}

/// Exit status and message
type Failure = (u8, String);

fn run(args: Vec<String>) -> Result<(), Failure> {
    let usage = |e: String| (2, e);
    let mut a = parse(args).map_err(|e| usage(format!("{e}\nTry `rusty8 --help`.")))?;
    // the start file may mount and start things only after all options are in effect
    let (m, drives) = a.opt.setup().map_err(usage)?;
    let (handle, jobs) = remote::Handle::new();
    let mut s = Session::new(m, drives, a.opt.speed, catch_signals(), handle);
    if a.discard {
        s.discard();
    }
    if let Some(baud) = a.baud {
        s.m.io.lines[0].char_time = char_time(baud);
    }
    if let Some(tty) = a.tty {
        s.tty = [tty; rusty8_core::io::LINES];
    }
    let mut out = String::new();
    if let Some(p) = a.telnet.take() {
        s.command(&format!("set telnet {p}"), &mut out).map_err(|e| usage(format!("--telnet {e}")))?;
    }
    for (n, p) in &a.lines {
        s.command(&format!("set line {n} telnet {p}"), &mut out).map_err(|e| usage(format!("--line{n} {e}")))?;
    }
    s.has_terminal = a.script.is_none() && term::init();
    let panel = [
        ("--panel-options", a.panel_words.take()),
        ("--panel-telnet", a.panel_telnet.take().map(|p| format!("telnet {p}"))),
        ("--panel", a.panel.then(|| "on".into())),
    ];
    for (option, v) in panel {
        if let Some(v) = v {
            s.command(&format!("set panel {v}"), &mut out).map_err(|e| usage(format!("{option}: {e}")))?;
        }
    }
    if let Some(f) = &a.file {
        s.command_file(f, &mut out).map_err(|e| {
            let hint = if e.contains(".pdp8:") { "".into() } else {
                format!("\nFILE has commands. A medium needs its drive, for example --rk0 {0} or --load {0}", f.display())
            };
            usage(e + &hint)
        })?;
    }

    if let Some(file) = &a.script {
        print!("{out}");
        let commands = script::parse(file).map_err(|e| (2, format!("{}:{e}", file.display())))?;
        let r = script::run(&mut s, commands, a.limit.unwrap_or(60.0));
        println!();
        r.map_err(|e| (1, format!("{}:{e}", file.display())))?;
    } else {
        let serves = !s.console_here;
        let local = local::Local::new(&s);
        // a socket somebody else has is only an error if it was asked for
        match a.socket.as_deref() {
            Some("off") => {}
            Some(p) => ctl::open(&mut s, p.as_ref()).map_err(usage)?,
            None if serves => match ctl::default_socket() {
                Some(p) => out += &ctl::open(&mut s, &p).map_or_else(|e| format!("no ctl: {e}\n"), |()| String::new()),
                None => out += "no ctl: XDG_RUNTIME_DIR is not set, use --socket\n",
            },
            None => {}
        }
        s.save_every = Some(a.save_every.unwrap_or(if serves { 60 } else { 0 })).filter(|n| *n > 0).map(Duration::from_secs);
        s.tell_state(s.m.running);
        local.start(&mut s, &out).map_err(|e| (1, e))?;
        if !s.quit {
            s.run(jobs);
        }
        s.close();
    }
    let mut out = String::new();
    let r = s.save(&mut out);
    eprint!("{out}");
    r.map_err(|e| (1, format!("not saved: {e}")))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |names: &[&str]| args.iter().any(|a| names.contains(&a.as_str()));
    let result = if args.first().is_some_and(|a| a == "ctl") {
        ctl::client(&args[1..]).map_err(|e| (1, e))
    } else if has(&["-h", "--help"]) {
        print!("{USAGE}{}{MORE}", rusty8_host::HELP);
        Ok(())
    } else if has(&["-V", "--version"]) {
        println!("Rusty/8 {}", env!("CARGO_PKG_VERSION"));
        Ok(())
    } else if has(&["--bench"]) {
        bench::run();
        Ok(())
    } else {
        run(args)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, e)) => {
            eprintln!("rusty8: {e}");
            ExitCode::from(code)
        }
    }
}
