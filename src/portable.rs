// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use std::path::{Path, PathBuf};

pub const MARKER: &str = "portable.dat";
/// Must match the installer.
pub const LINE_FIXED: &str = "bdiff-fixed";
/// Must match the installer. Counts as fixed; bdiff asks once at the next start.
pub const LINE_MOVING: &str = "bdiff-moving";

fn is_own(line: &[u8]) -> bool {
    line.eq_ignore_ascii_case(LINE_FIXED.as_bytes()) || line.eq_ignore_ascii_case(LINE_MOVING.as_bytes())
}

use crate::portable_marker::lines;

/// Must match ReadMarker in the installer.
pub fn has_own_line(bytes: &[u8]) -> bool {
    lines(bytes).any(is_own)
}

pub fn has_line(bytes: &[u8], line: &str) -> bool {
    lines(bytes).any(|l| l.eq_ignore_ascii_case(line.as_bytes()))
}

pub fn data_dir(exe_dir: Option<&Path>, fixed: PathBuf) -> PathBuf {
    match exe_dir {
        Some(dir) if runs_portable(dir) => dir.to_path_buf(),
        _ => fixed,
    }
}

/// An unreadable portable.dat counts as portable.
pub fn runs_portable(exe_dir: &Path) -> bool {
    read_portable(exe_dir).unwrap_or_else(|_| exe_dir.join(MARKER).is_file())
}

pub(super) fn read_portable(exe_dir: &Path) -> std::io::Result<bool> {
    match std::fs::read(exe_dir.join(MARKER)) {
        Ok(bytes) => Ok(!has_own_line(&bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// `portable` is the source mode: true sets LINE_FIXED, false removes the line.
pub(super) fn move_settings_locked(file: &str, from: &Path, to: &Path, exe_dir: &Path, portable: bool) -> std::io::Result<()> {
    let marker_line = if portable { Some(LINE_FIXED) } else { None };
    install_settings_locked(file, &std::fs::read(from.join(file))?, to, exe_dir, marker_line, false)
}

pub(super) fn install_settings_locked(file: &str, data: &[u8], to: &Path, exe_dir: &Path, marker_line: Option<&str>, archive: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    let target = to.join(file);
    let transaction = to.join(format!("bdiff-migration-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
    std::fs::create_dir(&transaction)?;
    let staged = transaction.join(file);
    let previous = transaction.join("previous.ini");
    let mut preserve_backup = false;
    let result = (|| {
        std::fs::write(&staged, data)?;
        let existed = match std::fs::read(&target) {
            Ok(bytes) => { std::fs::write(&previous, bytes)?; true }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
        std::fs::rename(&staged, &target)?;
        if let Err(error) = set_own_line_unlocked(exe_dir, marker_line) {
            if existed {
                preserve_backup = true;
                std::fs::rename(&previous, &target)?;
                preserve_backup = false;
            } else {
                std::fs::remove_file(&target)?;
            }
            return Err(error);
        }
        preserve_backup = archive && existed;
        Ok(())
    })();
    let _ = std::fs::remove_file(staged);
    if !preserve_backup {
        let _ = std::fs::remove_file(previous);
        let _ = std::fs::remove_dir(transaction);
    }
    result
}

pub use crate::portable_marker::{lock_busy, lock_file, try_lock_file};

pub(super) fn set_own_line_unlocked(dir: &Path, line: Option<&str>) -> std::io::Result<()> {
    let path = dir.join(MARKER);
    let old = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let new = crate::portable_marker::replace(&old, is_own, line);
    write_atomic(dir, MARKER, &new)
}

pub fn write_atomic(dir: &Path, name: &str, body: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    crate::atomic_file::write(&dir.join(name), body)
}
