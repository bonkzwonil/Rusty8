//! `ctl COMMAND`: operator commands over a Unix socket, one per connection. The client
//! sends its directory and the command, each on a line; the answer begins with `ok` or
//! `error` on a line of its own.

use crate::remote::{spawn, Handle};
use crate::session::{Frontend, Session};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn default_socket() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty())?;
    Some(Path::new(&dir).join(concat!(env!("CARGO_BIN_NAME"), ".sock")))
}

/// The frontend; removes the socket at the end.
struct Socket(PathBuf);

impl Frontend for Socket {
    fn describe(&self) -> Option<String> {
        Some(format!("ctl socket {}", self.0.display()))
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Listen on `path`, open only for this user. A socket left over is replaced.
pub fn open(s: &mut Session, path: &Path) -> Result<(), String> {
    extern "C" {
        fn umask(mask: u32) -> u32;
    }
    if UnixStream::connect(path).is_ok() {
        return Err(format!("{}: another machine is listening there", path.display()));
    }
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_socket()) {
        let _ = std::fs::remove_file(path);
    }
    // SAFETY: umask cannot fail
    let old = unsafe { umask(0o177) };
    let l = UnixListener::bind(path);
    unsafe { umask(old) };
    let l = l.map_err(|e| format!("{}: {e}", path.display()))?;
    let socket = std::path::absolute(path).unwrap_or(path.into());
    s.subscribe(Box::new(Socket(socket)));
    let h = s.handle.clone();
    spawn("ctl", move || {
        for s in l.incoming() {
            let h = h.clone();
            let r = s.map_err(|e| e.to_string()).and_then(|s| spawn("ctl request", move || drop(request(s, h))));
            if r.is_err() {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    })
}

fn request(mut s: UnixStream, h: Handle) -> io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut lines = BufReader::new((&s).take(1 << 16)).lines();
    let (Some(dir), Some(line)) = (lines.next().transpose()?, lines.next().transpose()?) else { return Ok(()) };
    drop(lines);
    // the owner of the machine answers itself, so `exit` is answered before the end
    h.send(move |session| {
        let mut text = String::new();
        let r = session.command_from(&line, dir.into(), &mut text);
        let _ = match r {
            Ok(()) => write!(s, "ok\n{text}"),
            Err(e) => write!(s, "error\n{text}{e}"),
        };
    });
    Ok(())
}

/// The client. Prints the answer.
pub fn client(args: &[String]) -> Result<(), String> {
    let (socket, words) = match args {
        [o, path, words @ ..] if o == "--socket" => (Some(path.into()), words),
        _ => (default_socket(), args),
    };
    let socket = socket.ok_or("XDG_RUNTIME_DIR is not set, use ctl --socket PATH COMMAND")?;
    let dir = std::env::current_dir().map_err(|e| e.to_string())?;
    let line = if words.is_empty() { "help".into() } else { words.join(" ") };
    let request = format!("{}\n{line}\n", dir.display());
    if request.lines().count() != 2 {
        return Err("no line breaks, please".into());
    }
    let err = |e: io::Error| format!("{}: {e}", socket.display());
    let mut s = UnixStream::connect(&socket).map_err(err)?;
    s.write_all(request.as_bytes()).map_err(err)?;
    let mut text = String::new();
    s.read_to_string(&mut text).map_err(err)?;
    let (state, text) = text.split_once('\n').ok_or("no answer")?;
    if state != "ok" {
        return Err(text.trim_end().into());
    }
    print!("{text}");
    Ok(())
}
