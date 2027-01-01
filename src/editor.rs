// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY,
};

use crate::wide;

pub(crate) const EXE: &str = "notepad++.exe";
const APP_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\notepad++.exe";
const INSTALL_PATH: &str = r"Software\Notepad++";

fn registry_path(root: HKEY, key: &str, view: u32) -> Option<PathBuf> {
    let key = wide(key);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | view;
    let mut bytes = 0;
    let result = unsafe {
        RegGetValueW(root, key.as_ptr(), std::ptr::null(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut bytes)
    };
    if result != 0 || bytes < 2 {
        return None;
    }
    let mut text = vec![0u16; (bytes as usize).div_ceil(2)];
    let result = unsafe {
        RegGetValueW(root, key.as_ptr(), std::ptr::null(), flags, std::ptr::null_mut(), text.as_mut_ptr().cast(), &mut bytes)
    };
    if result != 0 {
        return None;
    }
    let end = text.iter().position(|&unit| unit == 0).unwrap_or(text.len());
    Some(PathBuf::from(OsString::from_wide(&text[..end])))
}

pub(crate) fn is_editor_path(path: &Path) -> bool {
    path.is_absolute() && path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(EXE))
}

pub(crate) fn is_available(path: &Path) -> bool {
    is_editor_path(path) && path.is_file()
}

pub(crate) fn resolve(configured: Option<&Path>) -> Option<PathBuf> {
    match configured {
        Some(path) => is_available(path).then(|| path.to_path_buf()),
        None => find(),
    }
}

fn find() -> Option<PathBuf> {
    let registry = [(HKEY_CURRENT_USER, 0), (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6464KEY), (HKEY_LOCAL_MACHINE, RRF_SUBKEY_WOW6432KEY)];
    let registered = registry.into_iter().flat_map(|(root, view)| {
        [
            registry_path(root, APP_PATH, view),
            registry_path(root, INSTALL_PATH, view).map(|dir| dir.join(EXE)),
        ].into_iter().flatten()
    });
    let standard = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].into_iter()
        .filter_map(std::env::var_os)
        .map(|dir| PathBuf::from(dir).join("Notepad++").join(EXE))
        .chain(std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join(r"Programs\Notepad++").join(EXE)));
    let path = std::env::var_os("PATH");
    let search = path.iter().flat_map(std::env::split_paths).map(|dir| dir.join(EXE));
    registered.chain(standard).chain(search).find(|path| is_available(path))
}

pub(crate) fn open(program: &Path, file: &Path, line: usize) -> io::Result<()> {
    if !file.is_file() {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    Command::new(program).arg(format!("-n{line}")).arg(file).spawn()?;
    Ok(())
}
