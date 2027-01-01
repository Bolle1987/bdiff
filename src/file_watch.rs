// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use super::*;
use crate::directory_notify::{NotifyBuffer, BUFFER_SIZE};
use std::cell::UnsafeCell;
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_IO_INCOMPLETE, ERROR_PATH_NOT_FOUND};
use windows_sys::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::Storage::FileSystem::{
    FileBasicInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
    GetDriveTypeW, GetVolumeInformationByHandleW, ReadDirectoryChangesW,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FILE_READ_ATTRIBUTES,
};

pub(super) const WATCH_UNAVAILABLE: usize = 4;

pub(super) struct FileSnapshot {
    pub(super) opts: Options,
    pub(super) inputs: [String; 2],
    pub(super) paths: [PathBuf; 2],
    stamps: [Option<FileStamp>; 2],
}

impl FileSnapshot {
    pub(super) fn new(inputs: [String; 2], opts: Options) -> Self {
        let paths = inputs.each_ref().map(|path| std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path)));
        let stamps = paths.each_ref().map(|path| file_stamp(path).ok());
        Self { opts, inputs, paths, stamps }
    }

    pub(super) fn changes(&self, previous: Option<usize>) -> Option<usize> {
        let mut missing = 0;
        let mut changed = previous.is_some_and(|kind| kind != WATCH_UNAVAILABLE);
        let mut unavailable = false;
        for (index, path) in self.paths.iter().enumerate() {
            match file_stamp(path) {
                Ok(stamp) => {
                    if !changed {
                        changed = self.stamps[index].as_ref().is_none_or(|old| {
                            old.changed(&stamp, || file_stamp(path).ok()?.id)
                        });
                    }
                }
                Err(error) if missing_path(&error) => {
                    changed = true;
                    missing |= 1 << index;
                }
                Err(_) => unavailable = true,
            }
        }
        if changed { Some(missing) } else { unavailable.then_some(WATCH_UNAVAILABLE) }
    }
}

struct DirectoryWatch {
    dir: std::fs::File,
    names: Vec<Vec<u16>>,
    request: Box<UnsafeCell<OVERLAPPED>>,
    buffer: Box<UnsafeCell<NotifyBuffer>>,
    pending: bool,
}

impl DirectoryWatch {
    fn new(parent: &Path, paths: &[PathBuf; 2]) -> Option<Self> {
        use std::path::{Component, Prefix};
        let Component::Prefix(prefix) = parent.components().next()? else { return None };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else { return None };
        const DRIVE_REMOTE: u32 = 4;
        let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
        if unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_REMOTE { return None; }
        let dir = std::fs::File::options().access_mode(FILE_LIST_DIRECTORY)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED).open(parent).ok()?;
        let mut fs = [0u16; 32];
        let ok = unsafe {
            GetVolumeInformationByHandleW(dir.as_raw_handle(), null_mut(), 0, null_mut(), null_mut(),
                null_mut(), fs.as_mut_ptr(), fs.len() as u32)
        };
        if ok == 0 { return None; }
        let filesystem = String::from_utf16(&fs[..fs.iter().position(|&ch| ch == 0)?]).ok()?;
        if !matches!(filesystem.as_str(), "FAT" | "FAT32" | "exFAT") { return None; }
        let names = paths.iter().filter(|path| path.parent() == Some(parent))
            .filter_map(|path| Some(path.file_name()?.encode_wide().collect())).collect();
        let mut watch = Self {
            dir, names, pending: false,
            request: Box::new(UnsafeCell::new(OVERLAPPED::default())),
            buffer: Box::new(UnsafeCell::new(NotifyBuffer::new())),
        };
        watch.start();
        watch.pending.then_some(watch)
    }

    fn start(&mut self) {
        *self.request.get_mut() = OVERLAPPED::default();
        self.pending = unsafe {
            ReadDirectoryChangesW(self.dir.as_raw_handle(), self.buffer.get().cast(),
                BUFFER_SIZE as u32, 0,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE,
                null_mut(), self.request.get(), None) != 0
        };
    }

    fn changed(&mut self) -> bool {
        if !self.pending { return false; }
        let mut bytes = 0;
        let ok = unsafe { GetOverlappedResult(self.dir.as_raw_handle(), self.request.get(), &mut bytes, 0) };
        if ok == 0 && std::io::Error::last_os_error().raw_os_error() == Some(ERROR_IO_INCOMPLETE as i32) {
            return false;
        }
        self.pending = false;
        if ok == 0 { return false; }
        let matches = self.buffer.get_mut().names(bytes).any(|entry| {
            self.names.iter().any(|name| unsafe {
                CompareStringOrdinal(name.as_ptr(), name.len() as i32,
                    entry.as_ptr(), entry.len() as i32, 1) == CSTR_EQUAL
            })
        });
        if bytes == 0 || matches { return true; }
        self.start();
        false
    }
}

impl Drop for DirectoryWatch {
    fn drop(&mut self) {
        if self.pending {
            let mut bytes = 0;
            unsafe {
                CancelIoEx(self.dir.as_raw_handle(), self.request.get());
                GetOverlappedResult(self.dir.as_raw_handle(), self.request.get(), &mut bytes, 1);
            }
        }
    }
}

fn missing_path(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error().map(|code| code as u32), Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND))
}

struct FileStamp {
    created: u64,
    modified: u64,
    size: u64,
    change_time: i64,
    attributes: u32,
    id: Option<u64>,
}

impl FileStamp {
    fn changed(&self, current: &Self, confirm_id: impl FnOnce() -> Option<u64>) -> bool {
        self.created != current.created || self.modified != current.modified
            || self.size != current.size || self.change_time != current.change_time
            || self.attributes != current.attributes
            || matches!((self.id, current.id), (Some(old), Some(new)) if old != new && confirm_id() == Some(new))
    }
}

fn file_stamp(path: &Path) -> std::io::Result<FileStamp> {
    let file = std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).open(path)?;
    let metadata = file.metadata()?;
    let mut info = FILE_BASIC_INFO::default();
    let ok = unsafe {
        GetFileInformationByHandleEx(file.as_raw_handle(), FileBasicInfo, (&mut info as *mut FILE_BASIC_INFO).cast(), std::mem::size_of::<FILE_BASIC_INFO>() as u32)
    };
    let change_time = if ok != 0 { info.ChangeTime } else { 0 };
    let id = if change_time == 0 {
        let mut data = BY_HANDLE_FILE_INFORMATION::default();
        let found = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut data) };
        let index = (u64::from(data.nFileIndexHigh) << 32) | u64::from(data.nFileIndexLow);
        (found != 0 && index != 0).then_some(index)
    } else {
        None
    };
    Ok(FileStamp {
        created: metadata.creation_time(),
        modified: metadata.last_write_time(),
        size: metadata.file_size(),
        change_time,
        attributes: metadata.file_attributes(),
        id,
    })
}

pub(super) struct FileWatch {
    pub(super) opts: Options,
    pub(super) inputs: [String; 2],
    _stop: Sender<()>,
    pub(super) notice: Option<usize>,
}

pub(super) unsafe fn start_file_watch(hwnd: HWND, app: &mut App, files: Option<FileSnapshot>) {
    app.watch_generation += 1;
    app.watch = files.map(|files| {
        let (stop, receiver) = mpsc::channel::<()>();
        let target = hwnd as usize;
        let generation = app.watch_generation;
        let inputs = files.inputs.clone();
        let opts = files.opts;
        std::thread::spawn(move || {
            let mut directories = Vec::new();
            for (index, path) in files.paths.iter().enumerate() {
                let Some(parent) = path.parent() else { continue };
                if index == 1 && files.paths[0].parent() == Some(parent) { continue; }
                if let Some(watch) = DirectoryWatch::new(parent, &files.paths) {
                    directories.push(watch);
                }
            }
            let mut notice = None;
            while receiver.recv_timeout(Duration::from_secs(1)) == Err(RecvTimeoutError::Timeout) {
                let changed = directories.iter_mut().any(DirectoryWatch::changed);
                let current = files.changes(if changed { Some(0) } else { notice });
                if current != notice {
                    let value = current.map_or(-1, |kind| kind as LPARAM);
                    if unsafe { PostMessageW(target as HWND, WM_APP_FILES_CHANGED, generation, value) } != 0 {
                        notice = current;
                    }
                }
            }
        });
        FileWatch { opts, inputs, _stop: stop, notice: None }
    });
}

pub(super) unsafe fn sync_change_notice(hwnd: HWND, app: &App) {
    unsafe {
        let notice = app.watch.as_ref().and_then(|watch| {
            let tx = app.lang.text();
            if watch.opts != comparison_options(app) {
                Some(tx.stale_options)
            } else if watch.inputs[0] == get_text(app.left_path) && watch.inputs[1] == get_text(app.right_path) {
                watch.notice.map(|kind| tx.changed_files[kind])
            } else {
                None
            }
        });
        let visible = app.expanded && app.cancel.is_none() && notice.is_some();
        if let Some(text) = notice {
            set_text(app.change_notice, text);
        }
        if visible != control_visible(app.recompare) {
            if !visible && GetFocus() == app.recompare {
                SetFocus(app.compare);
            }
            show_control(app.change_notice, visible);
            show_control(app.recompare, visible);
            relayout(hwnd, app);
        }
    }
}
