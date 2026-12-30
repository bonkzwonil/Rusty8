//! Options of the native program: media, model, speed.

use crate::Drives;
use rusty8_core::{Machine, MediaKind, Model};
use std::path::PathBuf;

pub const HELP: &str = "\
Media (FILE is a SIMH image; FILE,ro = write locked; a missing file is a new blank medium):
  --dt0 .. --dt7 FILE   DECtape
  --rk0 .. --rk3 FILE   RK05 disk
  --rx0, --rx1 FILE     RX01 floppy
  --rf FILE             RF08 fixed-head disk
  --ptr FILE            paper tape in the reader
  --ptp FILE            paper tape punch
Machine:
  --model 8i|8e         default 8e
  --speed N|max         1 = the real speed (default)
  --boot UNIT           start from rk0, dt0, rx0, rf, ...
  --load FILE           load a BIN or RIM tape and start it at its start address
  --start ADDR          start address (octal, 5 digits with field), instead of the tape's
  --sr VALUE            switch register (octal)
";

#[derive(Clone, Debug, PartialEq)]
pub struct MediaSpec {
    pub kind: MediaKind,
    pub unit: usize,
    pub path: PathBuf,
    pub read_only: bool,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub model: Model,
    /// Emulated time per host time, infinite = as fast as possible
    pub speed: f64,
    pub boot: Option<(MediaKind, usize)>,
    pub load: Option<PathBuf>,
    pub start: Option<u16>,
    pub sr: u16,
    pub media: Vec<MediaSpec>,
}

impl Default for Options {
    fn default() -> Self {
        Options { model: Model::E, speed: 1.0, boot: None, load: None, start: None, sr: 0, media: Vec::new() }
    }
}

/// Every unit of the machine.
pub fn units() -> impl Iterator<Item = (MediaKind, usize)> {
    use MediaKind::*;
    [(Reader, 1), (Punch, 1), (Dectape, 8), (Rk05, 4), (Rx01, 2), (Rf08, 1)]
        .into_iter()
        .flat_map(|(k, n)| (0..n).map(move |u| (k, u)))
}

/// `dt0`, `rk0`, `rx0`, `rf`, `ptr`, `ptp`
pub fn unit_name(kind: MediaKind, unit: usize) -> String {
    match kind {
        MediaKind::Reader => "ptr".into(),
        MediaKind::Punch => "ptp".into(),
        MediaKind::Rf08 => "rf".into(),
        MediaKind::Dectape => format!("dt{unit}"),
        MediaKind::Rk05 => format!("rk{unit}"),
        MediaKind::Rx01 => format!("rx{unit}"),
    }
}

pub fn parse_unit(s: &str) -> Option<(MediaKind, usize)> {
    units().find(|&(k, u)| unit_name(k, u) == s)
}

/// Octal number up to `max`.
pub fn parse_octal(s: &str, max: u16) -> Result<u16, String> {
    u16::from_str_radix(s, 8).ok().filter(|v| *v <= max).ok_or(format!("{s}: not an octal number up to {max:o}"))
}

pub fn parse_speed(s: &str) -> Result<f64, String> {
    match s {
        "max" => Ok(f64::INFINITY),
        _ => s.parse().ok().filter(|v: &f64| v.is_finite() && *v > 0.0).ok_or(format!("{s}: not a speed")),
    }
}

impl Options {
    /// Take the options described in `HELP` (`--x VALUE` or `--x=VALUE`); the second
    /// result has all other arguments. After `--` nothing is interpreted.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<(Options, Vec<String>), String> {
        let mut o = Options::default();
        let mut rest = Vec::new();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if arg == "--" {
                rest.push(arg);
                rest.extend(args);
                break;
            }
            let (name, inline) = match arg.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (arg.as_str(), None),
            };
            let Some(name) = name.strip_prefix("--") else {
                rest.push(arg);
                continue;
            };
            let unit = parse_unit(name);
            if unit.is_none() && !["model", "speed", "boot", "load", "start", "sr"].contains(&name) {
                rest.push(arg);
                continue;
            }
            let v = inline.or_else(|| args.next()).ok_or(format!("--{name} needs a value"))?;
            let err = |e: String| format!("--{name} {e}");
            if let Some((kind, unit)) = unit {
                o.media.push(MediaSpec::new(kind, unit, &v));
                continue;
            }
            match name {
                "model" => {
                    o.model = match v.to_lowercase().as_str() {
                        "8i" | "i" | "8/i" => Model::I,
                        "8e" | "e" | "8/e" => Model::E,
                        _ => return Err(err(format!("{v}: not 8i or 8e"))),
                    }
                }
                "speed" => o.speed = parse_speed(&v).map_err(err)?,
                "boot" => o.boot = Some(parse_unit(&v).ok_or(err(format!("{v}: no such unit")))?),
                "load" => o.load = Some(v.into()),
                "start" => o.start = Some(parse_octal(&v, 0o77777).map_err(err)?),
                _ => o.sr = parse_octal(&v, 0o7777).map_err(err)?,
            }
        }
        Ok((o, rest))
    }

    /// Build the machine, mount the media, load and start what was asked for.
    pub fn setup(&self) -> Result<(Machine, Drives), String> {
        let mut m = Machine::new(self.model);
        let mut d = Drives::default();
        m.sr = self.sr;
        for s in &self.media {
            d.mount(&mut m, s)?;
        }
        let mut start = self.start;
        if let Some(p) = &self.load {
            let tape = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            let addr = m.load_bin(&tape).map_err(|e| format!("{}: {e}", p.display()))?;
            start = start.or(Some(addr));
        }
        if let Some((k, u)) = self.boot {
            m.boot(k, u).map_err(|e| format!("boot {}: {e}", unit_name(k, u)))?;
        } else if let Some(a) = start {
            m.reset(a);
            m.running = true;
        }
        Ok((m, d))
    }
}

impl MediaSpec {
    /// `file` may end in `,ro`.
    pub fn new(kind: MediaKind, unit: usize, file: &str) -> Self {
        let (path, read_only) = match file.strip_suffix(",ro") {
            Some(p) => (p, true),
            None => (file, false),
        };
        MediaSpec { kind, unit, path: path.into(), read_only }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<(Options, Vec<String>), String> {
        Options::parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn options() {
        let (o, rest) = parse("--http 8080 --rk0 a.rk05,ro --dt3=b.tu56 --speed max --boot rk0 --start 10200 -v --model 8i").unwrap();
        assert_eq!(rest, ["--http", "8080", "-v"]);
        assert_eq!(o.media[0], MediaSpec { kind: MediaKind::Rk05, unit: 0, path: "a.rk05".into(), read_only: true });
        assert_eq!(o.media[1], MediaSpec { kind: MediaKind::Dectape, unit: 3, path: "b.tu56".into(), read_only: false });
        assert_eq!((o.speed, o.boot, o.start), (f64::INFINITY, Some((MediaKind::Rk05, 0)), Some(0o10200)));
        assert_eq!(o.model, Model::I);
        assert_eq!(parse("-- --rk0 x").unwrap().1, ["--", "--rk0", "x"]);
        for bad in ["--rk0", "--boot rk9", "--start 8", "--start 100000", "--speed 0", "--speed nan", "--model 11"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        for (k, u) in units() {
            assert_eq!(parse_unit(&unit_name(k, u)), Some((k, u)));
        }
    }
}
