//! Which file is in which drive, and writing changed images back.

use crate::{unit_name, MediaSpec};
use rusty8_core::{Machine, MediaKind};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The files behind the mounted media.
#[derive(Default)]
pub struct Drives {
    slots: Vec<Slot>,
}

struct Slot {
    spec: MediaSpec,
    /// Hash of the contents last written, as `dirty` stays set in the core
    saved: Option<u64>,
}

/// A changed image on its way to its file.
pub struct Pending {
    pub kind: MediaKind,
    pub unit: usize,
    pub path: PathBuf,
    pub image: Vec<u8>,
    hash: u64,
}

impl Pending {
    pub fn write(&self) -> Result<(), String> {
        write_safely(&self.path, &self.image).map_err(|e| format!("{}: {e}", self.path.display()))
    }
}

impl Drives {
    /// Mount a file. What was in the drive before is written back first. A missing file
    /// is a new blank medium, unless it is write locked or for the reader. A file
    /// without write permission is mounted write locked.
    pub fn mount(&mut self, m: &mut Machine, spec: &MediaSpec) -> Result<(), String> {
        // before reading: it may be the same file again, with another lock
        self.save_unit(m, spec.kind, spec.unit)?;
        let mut spec = spec.clone();
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", spec.path.display());
        let image = match fs::read(&spec.path) {
            Ok(v) => v,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !spec.read_only && spec.kind != MediaKind::Reader => Vec::new(),
            Err(e) => return Err(fail(&e)),
        };
        // the real path, so that a symbolic link survives the rename when saving
        let full = match fs::canonicalize(&spec.path) {
            Ok(p) => p,
            Err(_) => std::path::absolute(&spec.path).map_err(|e| fail(&e))?,
        };
        let me = (spec.kind, spec.unit);
        if let Some(s) = self.slots.iter().find(|s| s.spec.path == full && (s.spec.kind, s.spec.unit) != me) {
            return Err(fail(&format!("already in {}", unit_name(s.spec.kind, s.spec.unit))));
        }
        let locked = spec.read_only || fs::metadata(&full).is_ok_and(|a| a.permissions().readonly());
        m.io.attach(spec.kind, spec.unit, image, locked, m.now).map_err(|e| fail(&e))?;
        self.forget(spec.kind, spec.unit);
        spec.read_only = locked;
        spec.path = full;
        self.slots.push(Slot { spec, saved: None });
        Ok(())
    }

    /// Write back and unmount. If writing fails, the medium stays in the drive.
    pub fn unmount(&mut self, m: &mut Machine, kind: MediaKind, unit: usize) -> Result<(), String> {
        self.save_unit(m, kind, unit)?;
        m.io.detach(kind, unit);
        self.forget(kind, unit);
        Ok(())
    }

    /// Drop the connection to the file; the medium stays mounted.
    pub fn forget(&mut self, kind: MediaKind, unit: usize) {
        self.slots.retain(|s| (s.spec.kind, s.spec.unit) != (kind, unit));
    }

    pub fn get(&self, kind: MediaKind, unit: usize) -> Option<&MediaSpec> {
        self.slots.iter().map(|s| &s.spec).find(|s| (s.kind, s.unit) == (kind, unit))
    }

    /// Write all changed images back. Tries every one, then reports the errors.
    pub fn save(&mut self, m: &Machine) -> Result<(), String> {
        let mut errors = Vec::new();
        for p in self.pending(m) {
            match p.write() {
                Ok(()) => self.written(&p),
                Err(e) => errors.push(e),
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
    }

    /// Write one image back if it has changed.
    pub fn save_unit(&mut self, m: &Machine, kind: MediaKind, unit: usize) -> Result<(), String> {
        for p in self.pending(m).iter().filter(|p| (p.kind, p.unit) == (kind, unit)) {
            p.write()?;
            self.written(p);
        }
        Ok(())
    }

    /// The images changed since they were last written, for a caller that writes them in
    /// another thread. It calls `written` for each success.
    pub fn pending(&self, m: &Machine) -> Vec<Pending> {
        let mut v = Vec::new();
        for Slot { spec: s, saved } in &self.slots {
            if s.read_only || s.kind == MediaKind::Reader || !m.io.status(s.kind, s.unit, m.now).dirty {
                continue;
            }
            if let Some(image) = m.io.image(s.kind, s.unit) {
                let hash = hash(&image);
                if *saved != Some(hash) {
                    v.push(Pending { kind: s.kind, unit: s.unit, path: s.path.clone(), image, hash });
                }
            }
        }
        v
    }

    pub fn written(&mut self, p: &Pending) {
        for s in &mut self.slots {
            if (s.spec.kind, s.spec.unit) == (p.kind, p.unit) && s.spec.path == p.path {
                s.saved = Some(p.hash);
            }
        }
    }
}

/// FNV-1a over 64-bit words
fn hash(b: &[u8]) -> u64 {
    b.chunks(8).fold(0xcbf2_9ce4_8422_2325 ^ b.len() as u64, |h, c| {
        let mut w = [0; 8];
        w[..c.len()].copy_from_slice(c);
        let h = (h ^ u64::from_le_bytes(w)).wrapping_mul(0x100_0000_01b3);
        h ^ h >> 29
    })
}

/// Replace a file so that at any time either the old or the new contents are complete:
/// temporary file in the same directory, fsync, rename.
pub fn write_safely(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let mut tmp = std::ffi::OsString::from(".");
    tmp.push(name);
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = dir.join(tmp);
    let write = || {
        let mut f = File::create(&tmp)?;
        if let Ok(a) = fs::metadata(path) {
            f.set_permissions(a.permissions())?;
        }
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        File::open(dir)?.sync_all()
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_file_and_keeps_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rusty8-host-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.img");
        fs::write(&f, b"old").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o640)).unwrap();
        write_safely(&f, b"new contents").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"new contents");
        assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert!(write_safely(&dir.join("none/x"), b"").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn remounting_a_changed_file_keeps_the_changes() {
        let f = std::env::temp_dir().join(format!("rusty8-host-{}.ptp", std::process::id()));
        let mut m = Machine::new(rusty8_core::Model::E);
        let mut d = Drives::default();
        let spec = MediaSpec { kind: MediaKind::Punch, unit: 0, path: f.clone(), read_only: false };
        d.mount(&mut m, &spec).unwrap();
        // CLA IAC; PLS; PSF; JMP .-1; HLT
        for (i, w) in [0o7201, 0o6026, 0o6021, 0o5202, 0o7402].into_iter().enumerate() {
            m.write(0o200 + i as u16, w);
        }
        m.reset(0o200);
        m.running = true;
        m.run_until(rusty8_core::TICKS_PER_SEC);
        d.mount(&mut m, &spec).unwrap();
        assert_eq!(m.io.image(MediaKind::Punch, 0), Some(vec![1]));
        assert_eq!(fs::read(&f).unwrap(), [1]);
        fs::remove_file(&f).unwrap();
    }

    #[test]
    fn hash_sees_changes() {
        assert_ne!(hash(&[0; 16]), hash(&[0; 17]));
        assert_ne!(hash(&[0; 16]), hash(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]));
    }
}
