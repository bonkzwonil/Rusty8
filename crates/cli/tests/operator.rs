//! The program as a machine room: operator console in a pseudo terminal or pipe, users on
//! telnet, ctl, start file, signals.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_rusty8");
const WAIT: Duration = Duration::from_secs(10);

const O_RDWR: i32 = 2;
/// O_NOCTTY and TIOCSWINSZ
const NOCTTY: i32 = if cfg!(target_os = "macos") { 0x2_0000 } else { 0o400 };
const SET_SIZE: std::ffi::c_ulong = if cfg!(target_os = "macos") { 0x8008_7467 } else { 0x5414 };

/// Writes memory 0-377 to sector 0 of RK05 drive 0, then echoes the console and
/// punches what it echoes; `!` (241) halts.
const PROGRAM: &str = "\
; a machine for the tests
set speed 10
attach rk0 a.rk05
attach ptp a.ptp
deposit 200 7200 1226 6746 7200 6744 7200 6743 6741 5207
deposit 211 6031 5211 6036 6046 6026 6041 5216 1227 7640 5211 7402
deposit 226 4000 7537
";

extern "C" {
    fn posix_openpt(flags: i32) -> i32;
    fn grantpt(fd: i32) -> i32;
    fn unlockpt(fd: i32) -> i32;
    fn ptsname(fd: i32) -> *const std::ffi::c_char;
    fn ioctl(fd: i32, request: std::ffi::c_ulong, ...) -> i32;
    fn kill(pid: i32, sig: i32) -> i32;
}

/// Everything a stream has delivered so far
#[derive(Clone, Default)]
struct Text(Arc<Mutex<Vec<u8>>>);

impl Text {
    fn collect(mut r: impl Read + Send + 'static) -> Text {
        let t = Text::default();
        let to = t.clone();
        std::thread::spawn(move || {
            let mut b = [0; 4096];
            while let Ok(n @ 1..) = r.read(&mut b) {
                to.0.lock().unwrap().extend(&b[..n]);
            }
        });
        t
    }
    fn get(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
    /// Wait for a text and forget everything up to it.
    fn expect(&self, what: &str) -> String {
        let t = Instant::now();
        while t.elapsed() < WAIT {
            let all = self.get();
            if let Some(i) = all.find(what) {
                let (before, rest) = all.split_at(i + what.len());
                *self.0.lock().unwrap() = rest.as_bytes().to_vec();
                return before.into();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no {what:?} in {:?}", self.get());
    }
}

struct Pdp8 {
    child: Child,
    dir: PathBuf,
    /// Standard output or the terminal; standard error
    out: Text,
    err: Text,
    input: Option<Box<dyn Write>>,
}

impl Drop for Pdp8 {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("op-{name}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("lib")).unwrap();
    fs::write(d.join("lib/a.pdp8"), PROGRAM.to_owned() + "run 200\n").unwrap();
    d
}

fn command(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(BIN);
    c.args(args).current_dir(dir).env_remove("XDG_RUNTIME_DIR").env("TERM", "xterm-256color").env("LANG", "C.UTF-8");
    c
}

impl Pdp8 {
    fn piped(name: &str, args: &[&str], keep_input: bool) -> Pdp8 {
        let dir = dir(name);
        let mut c = command(&dir, args);
        c.stdin(if keep_input { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().unwrap();
        let out = Text::collect(child.stdout.take().unwrap());
        let err = Text::collect(child.stderr.take().unwrap());
        let input = child.stdin.take().map(|i| Box::new(i) as Box<dyn Write>);
        Pdp8 { child, dir, out, err, input }
    }

    fn in_terminal(name: &str, args: &[&str]) -> Pdp8 {
        let dir = dir(name);
        // SAFETY: plain system calls; the name is copied before the next call
        let (master, slave) = unsafe {
            let m = posix_openpt(O_RDWR | NOCTTY);
            assert!(m >= 0 && grantpt(m) == 0 && unlockpt(m) == 0);
            let slave = std::ffi::CStr::from_ptr(ptsname(m)).to_str().unwrap().to_owned();
            (fs::File::from(OwnedFd::from_raw_fd(m)), slave)
        };
        let tty = || fs::File::options().read(true).write(true).open(&slave).unwrap();
        // macOS takes the size only at this end, and only while it is open
        let end = tty();
        // SAFETY: `struct winsize` has four u16
        assert_eq!(unsafe { ioctl(end.as_raw_fd(), SET_SIZE, &[40u16, 100, 0, 0]) }, 0);
        let child = command(&dir, args).stdin(tty()).stdout(tty()).stderr(tty()).spawn().unwrap();
        let out = Text::collect(master.try_clone().unwrap());
        Pdp8 { child, dir, err: out.clone(), out, input: Some(Box::new(master)) }
    }

    fn type_in(&mut self, s: &str) {
        self.input.as_mut().unwrap().write_all(s.as_bytes()).unwrap();
    }

    fn ctl(&self, args: &[&str]) -> (bool, String) {
        let o = command(&self.dir.join("lib"), &["ctl", "--socket", "../s"]).args(args).output().unwrap();
        (o.status.success(), String::from_utf8([o.stdout, o.stderr].concat()).unwrap())
    }

    fn signal(&self, sig: i32) {
        // SAFETY: plain system call on our own child
        assert_eq!(unsafe { kill(self.child.id() as i32, sig) }, 0);
    }

    fn wait_exit(&mut self) -> i32 {
        let t = Instant::now();
        while t.elapsed() < WAIT {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s.code().expect("ended by a signal");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("does not end: {:?}", self.out.get());
    }

    /// Address of a telnet port from the messages at the start
    fn port(log: &Text, name: &str) -> String {
        log.expect(&format!("{name}: telnet "));
        let line = log.expect("\n");
        line.trim().replace(' ', ":")
    }

    fn check_disk(&self) {
        let disk = fs::read(self.dir.join("lib/a.rk05")).unwrap();
        assert_eq!(disk.len(), 3_325_952);
        let words: Vec<u16> = disk[256..].chunks(2).take(3).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(words, [0o7200, 0o1226, 0o6746]);
    }
}

struct Client {
    s: TcpStream,
    text: Text,
}

fn telnet(addr: &str) -> Client {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(WAIT)).unwrap();
    let mut hello = [0; 9];
    s.read_exact(&mut hello).unwrap();
    assert_eq!(hello, [255, 251, 1, 255, 251, 3, 255, 253, 3]);
    let text = Text::collect(s.try_clone().unwrap());
    Client { s, text }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.s.shutdown(std::net::Shutdown::Both); // `text` still holds a copy
    }
}

impl Client {
    fn say(&mut self, s: &str, answer: &str) {
        self.s.write_all(s.as_bytes()).unwrap();
        self.text.expect(answer);
    }
}

#[test]
fn operator_in_a_terminal_and_user_on_telnet() {
    let mut p = Pdp8::in_terminal("tty", &["--telnet", "0", "--socket", "s", "lib/a.pdp8"]);
    let console = Pdp8::port(&p.out, "console");
    let line1 = Pdp8::port(&p.out, "line 1");
    p.out.expect("rusty8> ");
    let mut user = telnet(&console);
    p.out.expect("console: connected from 127.0.0.1");
    user.say("hello\r\0", "HELLO\r"); // upper case, and echoed by the PDP-8 only
    // the operator works meanwhile; a message appears above the unfinished line
    p.type_in("exami");
    p.out.expect("rusty8> exami");
    let second = telnet(&line1);
    let s = p.out.expect("rusty8> exami");
    assert!(s.contains("\r\x1b[Kline 1: connected from"), "{s:?}");
    p.type_in("ne 200\x7f1\r");
    p.out.expect("00201  1226");
    p.type_in("\x1b[A\x1b[D\x7f1\r"); // the last command again, 201 -> 211
    p.out.expect("00211  6031");
    user.say("x", "X");
    drop(second);
    p.out.expect("line 1: disconnected");
    // halt and go on
    user.say("!", "!");
    p.out.expect("Halted before 00224");
    p.out.expect("PC 00224");
    p.type_in("go 211\r");
    user.say("y", "Y");
    p.type_in("stop\r");
    p.out.expect("Stopped before 002");
    p.type_in("\x04");
    p.out.expect("`exit` ends");
    p.type_in("exit\r");
    assert_eq!(p.wait_exit(), 0);
    p.check_disk();
}

#[test]
fn service_without_terminal() {
    let mut p = Pdp8::piped("null", &["--telnet", "0", "--socket", "s", "--save-every", "1", "lib/a.pdp8"], false);
    let console = Pdp8::port(&p.err, "console");
    let mut a = telnet(&console);
    a.say("ab", "AB");
    let mut b = telnet(&console);
    b.say("c", "C");
    a.text.expect("C");
    p.err.expect("console: connected");
    drop((a, b));
    p.err.expect("console: disconnected");
    p.err.expect("console: disconnected");
    // written by the clock, not only at the end
    let t = Instant::now();
    while !p.dir.join("lib/a.rk05").exists() {
        assert!(t.elapsed() < WAIT, "never saved");
        std::thread::sleep(Duration::from_millis(20));
    }
    p.check_disk();

    let (ok, s) = p.ctl(&["show"]);
    assert!(ok && s.contains("running at") && s.contains("a.rk05") && s.contains("ctl socket"), "{s}");
    assert!(p.ctl(&["stop"]).0);
    p.err.expect("Stopped before");
    assert_eq!(p.ctl(&["e", "200-201"]), (true, "00200  7200 1226\n".into()));
    // file names are those of the caller, and a write locked image is never written
    fs::write(p.dir.join("lib/locked.rk05"), "").unwrap();
    assert!(p.ctl(&["attach", "-r", "rk1", "locked.rk05"]).0);
    assert!(p.ctl(&["attach", "rk2", "locked.rk05"]).1.contains("already in rk1"));
    assert!(p.ctl(&["show", "media"]).1.contains("locked.rk05  write locked"));
    assert!(!p.ctl(&["nonsense"]).0);
    assert!(p.ctl(&["set", "rk1", "writable"]).0);
    assert!(p.ctl(&["detach", "rk1"]).0);
    assert_eq!(fs::metadata(p.dir.join("lib/locked.rk05")).unwrap().len(), 0);
    // a second machine must not take the socket away
    let o = command(&p.dir, &["--socket", "s"]).stdin(Stdio::null()).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(p.ctl(&["go", "211"]).0);
    // the session goes on without a terminal, the next one gets what it missed
    let mut c = telnet(&console);
    c.say("1", "1");
    std::thread::sleep(Duration::from_millis(100)); // for the slow punch
    p.signal(15);
    assert_eq!(p.wait_exit(), 0);
    assert_eq!(fs::read(p.dir.join("lib/a.ptp")).unwrap().last(), Some(&(b'1' | 0x80)));
    assert!(!p.dir.join("s").exists());
    assert!(fs::read_dir(p.dir.join("lib")).unwrap().all(|f| !f.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
}

#[test]
fn ctl_ends_the_machine() {
    let mut p = Pdp8::piped("exit", &["--telnet", "0", "--socket", "s", "--save-every", "0", "lib/a.pdp8"], false);
    let console = Pdp8::port(&p.err, "console");
    telnet(&console).say("a", "A");
    assert!(!p.dir.join("lib/a.rk05").exists());
    let (ok, s) = p.ctl(&["exit"]);
    assert!(ok && s.contains("rk0: saved to"), "{s}");
    assert_eq!(p.wait_exit(), 0);
    p.check_disk();
}

#[test]
fn operator_through_a_pipe() {
    let mut p = Pdp8::piped("pipe", &["--socket", "off"], true);
    p.type_in("do lib/a.pdp8\n\x05set telnet 0\nshow media\ncontinue\n");
    let console = Pdp8::port(&p.out, "console");
    p.out.expect("a.rk05");
    telnet(&console).say("hi", "HI");
    p.type_in("break 211\n");
    p.err.expect("Breakpoint at 00211");
    p.type_in("nobreak\nquit\n");
    assert_eq!(p.wait_exit(), 0);
    p.check_disk();
}

#[test]
fn console_in_the_terminal_with_a_user_on_line_1() {
    let mut p = Pdp8::in_terminal("classic", &["--line1", "0", "lib/a.pdp8"]);
    let line1 = Pdp8::port(&p.out, "line 1");
    p.out.expect("Ctrl-E");
    p.type_in("hello");
    p.out.expect("HELLO");
    // echo on line 1 instead: KSF 6401, KRB 6406, TLS 6416
    p.type_in("\x05");
    p.out.expect("Stopped before");
    p.type_in("d 300 6401 5300 6406 6416 5300\rgo 300\r");
    telnet(&line1).say("you", "YOU");
    p.type_in("\x05");
    p.out.expect("Stopped before");
    p.out.expect("rusty8> ");
    p.type_in("\x04"); // the end of the input
    assert_eq!(p.wait_exit(), 0);
    p.check_disk();
}

#[test]
fn bad_start_file() {
    let d = dir("bad");
    fs::write(d.join("bad.pdp8"), "# comment\n\nset speed 2\nattach rk9 x\n").unwrap();
    for (args, text) in [
        (&["bad.pdp8"][..], "bad.pdp8:4: rk9: no such drive"),
        (&["--telnet", "x"], "--telnet x: not [ADDR:]PORT"),
        (&["--panel", "bad.pdp8"], "no terminal"),
    ] {
        let o = command(&d, args).stdin(Stdio::null()).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(o.status.code() == Some(2) && err.contains(text), "{err}");
    }
}

#[test]
fn panel_above_the_console_and_alone() {
    let mut p = Pdp8::in_terminal("panel", &["--panel", "--panel-telnet", "0", "--panel-options", "ascii", "lib/a.pdp8"]);
    let panel = Pdp8::port(&p.out, "panel");
    let s = p.out.expect("MULTIPLIER");
    assert!(s.contains(";40r"), "no scroll region: {s:?}");
    p.type_in("abc");
    p.out.expect("ABC");
    // F2: the keyboard belongs to the panel; h = STOP
    p.type_in("\x1bOQ");
    p.out.expect("\x1b[?1000h");
    p.type_in("h");
    p.out.expect("Stopped before");
    p.type_in("\x1bOQ");
    p.out.expect("\x1b[?1000l");

    // the same machine in a second window: name and size of its terminal, then START
    let mut s = TcpStream::connect(&panel).unwrap();
    let text = Text::collect(s.try_clone().unwrap());
    s.write_all(b"\xff\xfb\x1f\xff\xfb\x18\xff\xfa\x1f\x00\x64\x00\x1e\xff\xf0").unwrap();
    text.expect("\x18"); // asks for the name
    s.write_all(b"\xff\xfa\x18\x00XTERM-256COLOR\xff\xf0").unwrap();
    text.expect("MULTIPLIER");
    p.type_in("d sr 1\rshow b\r");
    p.out.expect("breakpoints: none");
    s.write_all(b"c").unwrap(); // CONT
    std::thread::sleep(Duration::from_millis(200));
    p.type_in("on");
    p.out.expect("ON");
    s.write_all(b"\x1b").unwrap(); // a lone Esc: leave
    text.expect("\x1b[?1000l");
    p.type_in("\x05");
    p.out.expect("Stopped before");
    p.type_in("set panel off\rexit\r");
    let end = p.out.expect("saved to");
    assert!(end.contains("\x1b[r"), "{end:?}");
    assert_eq!(p.wait_exit(), 0);
}

/// Start files made by `./mk media`, if they are there; their images are not changed.
#[test]
fn real_software() {
    let start = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/media/start");
    for (file, prompt, say, answer) in [("os8_rx", ".", "DIR/F=3\r\0", "FREE BLOCKS"), ("focal69", "*", "TYPE FSQT(2)\r\0", "1.414")] {
        let file = start.join(format!("{file}.pdp8"));
        if !file.exists() {
            eprintln!("{}: missing, left out", file.display());
            continue;
        }
        let args = ["--telnet", "0", "--socket", "off", "--discard", "--speed", "20", file.to_str().unwrap()];
        let mut p = Pdp8::piped("real", &args, false);
        let mut user = telnet(&Pdp8::port(&p.err, "console"));
        user.text.expect(prompt);
        user.say(say, answer);
        p.signal(2);
        assert_eq!(p.wait_exit(), 0);
    }
}
