// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod atomic_file;
mod texts;
mod comparison;
mod directory_notify;
mod file_watch;
mod config;
mod dialogs;
mod render;
mod editor;
mod portable;
mod portable_marker;
mod takeover;
mod release_check;
mod release_ui;
mod release_note;
mod updates;
mod panes;
mod selection;

use texts::*;
use comparison::*;
use file_watch::*;
use config::*;
use dialogs::*;
use render::*;
use updates::*;

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ops::Range;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bdiff_core::{compare_cancellable, decode_cancellable, Decoded, Options, Row, Tag};
use windows_sys::core::{GUID, HRESULT, PWSTR};
use windows_sys::Win32::Foundation::{GlobalFree, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::{
    GetPixel, GetSysColor, CLR_INVALID, SetBrushOrgEx, SetStretchBltMode, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, COLOR_BTNTEXT, COLOR_GRAYTEXT, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawFocusRect, EnumFontFamiliesExW, GetStockObject, GetSysColorBrush, DrawTextW, EndPaint, ExtTextOutW, FillRect, FrameRect, GetDC, GetTextExtentPoint32W, GetTextFaceW, GetTextMetricsW, InflateRect, InvalidateRect, RedrawWindow, ReleaseDC, SelectObject,
    SetBkColor, SetBkMode, SetDCBrushColor, SetTextColor, CLEARTYPE_QUALITY, DC_BRUSH, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FIXED_PITCH, FF_DONTCARE, FW_BOLD, FW_NORMAL, HBRUSH, HDC, HFONT,
    ClientToScreen, GetMonitorInfoW, IntersectClipRect, MonitorFromWindow, RestoreDC, SaveDC, ScreenToClient, LF_FACESIZE, LOGFONTW, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
    SYMBOL_CHARSET, TEXTMETRICW, TMPF_FIXED_PITCH, TMPF_VECTOR, TRANSPARENT,
};
use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::Controls::{
    GetThemeColor, GetWindowTheme, BP_PUSHBUTTON, CDDS_POSTPAINT, CDIS_SELECTED, CDRF_NOTIFYPOSTPAINT, PBS_DISABLED, PBS_HOT, PBS_NORMAL, PBS_PRESSED, TMT_TEXTCOLOR,
    InitCommonControlsEx, SetScrollInfo, SetWindowTheme, CDDS_PREPAINT, CDIS_FOCUS, CDIS_HOT, CDIS_SHOWKEYBOARDCUES,
    CDRF_DODEFAULT, CDRF_SKIPDEFAULT, ICC_STANDARD_CLASSES, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, NMCUSTOMDRAW,
    CB_SETCUEBANNER, NMHDR, NMTTDISPINFOW, NM_CUSTOMDRAW, TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW,
    TTN_GETDISPINFOW, TTS_ALWAYSTIP, TTTOOLINFOW,
};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, IsWindowEnabled, GetFocus, GetKeyState, SetFocus, VK_A, VK_CONTROL, VK_D, VK_DOWN, VK_E,
    VK_END, VK_F, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_Q, VK_R, VK_RETURN, VK_RIGHT, VK_S, VK_SHIFT, VK_SPACE, VK_UP, VK_W,
};
use windows_sys::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, FileOpenDialog, SetWindowSubclass, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, SIGDN_FILESYSPATH};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn wide_ptr_len(p: *const u16) -> usize {
    debug_assert!(!p.is_null() && p.is_aligned());
    let mut len = 0;
    while unsafe { *p.add(len) } != 0 {
        len += 1;
    }
    len
}

unsafe fn wide_ptr_or_empty(p: *const u16) -> String {
    unsafe { wide_ptr_checked(p) }.unwrap_or_default()
}

unsafe fn wide_ptr_checked(p: *const u16) -> Result<String, std::string::FromUtf16Error> {
    let len = unsafe { wide_ptr_len(p) };
    String::from_utf16(unsafe { std::slice::from_raw_parts(p, len) })
}

fn hinstance() -> *mut c_void {
    unsafe { GetModuleHandleW(std::ptr::null()) as *mut c_void }
}
fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}
fn scale(v: i32, dpi: i32) -> i32 {
    v * dpi / 96
}

// windows-sys gives control styles as i32; keep u32 copies (they shadow the glob import).
const BS_PUSHBUTTON: u32 = 0x0000;
const BS_DEFPUSHBUTTON: u32 = 0x0001;
const BS_AUTOCHECKBOX: u32 = 0x0003;
const BS_PUSHLIKE: u32 = 0x1000;
const ES_AUTOHSCROLL: u32 = 0x0080;
const SS_LEFTNOWORDWRAP: u32 = 0x0000000C;
const SS_ENDELLIPSIS: u32 = 0x00004000;
const SS_CENTER: u32 = 0x00000001;
const SS_CENTERIMAGE: u32 = 0x00000200;
const SS_ETCHEDHORZ: u32 = 0x00000010;
const SS_ETCHEDVERT: u32 = 0x00000011;
const SS_ICON: u32 = 0x00000003;
const SS_NOTIFY: u32 = 0x00000100;
const BST_UNCHECKED: u32 = 0x0000;
const BST_CHECKED: u32 = 0x0001;
const COLOR_BTNFACE: isize = 15;

// Not exported by windows-sys with the enabled features.
const SB_VERT: i32 = 1;
const SIF_RANGE: u32 = 0x0001;
const SIF_PAGE: u32 = 0x0002;
const SIF_POS: u32 = 0x0004;
const SIF_TRACKPOS: u32 = 0x0010;
const SB_LINEUP: i32 = 0;
const SB_LINEDOWN: i32 = 1;
const SB_PAGEUP: i32 = 2;
const SB_PAGEDOWN: i32 = 3;
const SB_THUMBTRACK: i32 = 5;
const SB_THUMBPOSITION: i32 = 4;
const ETO_CLIPPED: u32 = 0x0004;

const ID_LEFT_PATH: i32 = 101;
const ID_LEFT_BROWSE: i32 = 102;
const ID_RIGHT_PATH: i32 = 103;
const ID_RIGHT_BROWSE: i32 = 104;
const ID_CASE: i32 = 105;
const ID_BLANKS: i32 = 106;
const ID_LEAD: i32 = 107;
const ID_TRAIL: i32 = 108;
const ID_DIFFERENCES_ONLY: i32 = 109;
const ID_COMPARE: i32 = 110;
const ID_STATUS: i32 = 111;
const ID_SETTINGS: i32 = 112;
const ID_PREVIOUS_DIFF: i32 = 113;
const ID_NEXT_DIFF: i32 = 114;
const ID_OPEN_EDITOR: i32 = 115;
const ID_TOOLBAR_DIVIDER: i32 = 116;
const ID_SWAP_FILES: i32 = 117;
const ID_LAYOUT: i32 = 118;
const ID_CHANGES: i32 = 119;
const ID_RECOMPARE: i32 = 120;
const ID_AMOUNT: i32 = 121;
const ID_COPY_SELECTION: usize = 5;
const ID_COPY_LINE: usize = 1;
const ID_EDIT_LINE: usize = 2;
const CF_UNICODETEXT: u32 = 13;
const ID_EDITOR_LEFT: i32 = 213;
const ID_EDITOR_RIGHT: i32 = 214;
const ID_EDITOR_AUTO: i32 = 215;
const ID_EDITOR_PICK: i32 = 216;
const KEY_WAS_DOWN: LPARAM = 1 << 30;

const ID_MENU_DE: i32 = 203;
const ID_MENU_EN: i32 = 204;
const ID_MENU_SYSTEM: i32 = 205;
const ID_MENU_LIGHT: i32 = 206;
const ID_MENU_DARK: i32 = 207;
const ID_MENU_LOCATION: i32 = 208;
const ID_MENU_ABOUT: i32 = 209;
const ID_MENU_CLIP: i32 = 210;
const ID_MENU_WRAP: i32 = 211;
const ID_MENU_SCROLL: i32 = 212;
const ID_MENU_SHORTCUTS: i32 = 217;
const ID_MENU_FONT: i32 = 218;
const ID_MENU_UPDATE_AUTO: i32 = 219;
const ID_MENU_UPDATE: i32 = 220;
const ID_LOC_OPEN: i32 = 301;
const ID_LOC_MOVE: i32 = 302;
const ID_MODAL_LINK: i32 = 303;
const ID_FONT_FACE: i32 = 401;
const ID_FONT_SIZE: i32 = 402;

const APP_NAME: &str = "bdiff";
const RESTART_POS: &str = "BDIFF_RESTART_POS";
const CONFIG_FILE: &str = "bdiff.ini";
const DIFF_CLASS: &str = "BdiffView";
const WM_APP_COMPARED: u32 = WM_APP + 1;
const WM_APP_FILES_CHANGED: u32 = WM_APP + 2;
const WM_APP_SELECT_ROW: u32 = WM_APP + 3;
const WM_APP_EDIT_ROW: u32 = WM_APP + 4;
const SAVE_TIMER: usize = 5;
// "Settings" gear in Segoe MDL2 Assets
const GEAR: &str = "\u{E713}";
const EYE: &str = "\u{E890}";
const PREVIOUS: &str = "\u{E70E}";
const NEXT: &str = "\u{E70D}";
const SWAP: &str = "\u{E8AB}";
const ARRANGEMENT: [&str; 2] = ["⊟", "◫"];

enum Status {
    Folder(String),
    Unreadable(usize, std::io::Error),
    NotText(usize),
    Memory,
    Binary(bool),
    Identical,
    Diffs(usize),
}

impl Status {
    fn text(&self, tx: &Text) -> String {
        match self {
            Status::Folder(p) => tx.is_folder.replace("{p}", p),
            Status::Unreadable(i, e) => tx.unreadable[*i].replace("{e}", &error_reason(e, tx)),
            Status::Memory => tx.err_memory.to_owned(),
            Status::NotText(i) => tx.unreadable[*i].replace("{e}", tx.err_not_text),
            Status::Binary(equal) => tx.binary[*equal as usize].to_string(),
            Status::Identical => tx.identical.to_string(),
            Status::Diffs(n) => tx.diffs[(*n != 1) as usize].replace("{n}", &n.to_string()),
        }
    }
}

struct App {
    config_dir: PathBuf,
    editor_path: Option<PathBuf>,
    dpi: i32,
    font: HFONT,
    icon_font: HFONT,
    left_label: HWND,
    left_browse: HWND,
    right_label: HWND,
    right_browse: HWND,
    left_path: HWND,
    right_path: HWND,
    ignore_label: HWND,
    c_case: HWND,
    whitespace_label: HWND,
    c_blanks: HWND,
    c_amount: HWND,
    c_lead: HWND,
    c_trail: HWND,
    toolbar_divider: HWND,
    c_differences_only: HWND,
    ignore_leading_blanks: bool,
    ignore_blank_amount: bool,
    ignore_trailing_blanks: bool,
    compare: HWND,
    settings: HWND,
    diff: HWND,
    status: HWND,
    previous_diff: HWND,
    next_diff: HWND,
    swap_files: HWND,
    arrangement: HWND,
    open_editor: HWND,
    changes: HWND,
    change_notice: HWND,
    recompare: HWND,
    expanded: bool,
    next_drop: usize,
    lang: Lang,
    theme: Theme,
    line_mode: LineMode,
    comparison_font: ComparisonFont,
    last: Option<Status>,
    cancel: Option<Arc<AtomicBool>>,
    generation: u32,
    watch_generation: usize,
    watch: Option<FileWatch>,
    pending: RefCell<Option<PendingSave>>,
    saved: RefCell<Config>,
    close_after_save: bool,
    updates: Updates,
}

impl App {
    fn toolbar_buttons(&self) -> [HWND; 6] {
        [self.c_differences_only, self.previous_diff, self.next_diff, self.swap_files, self.arrangement, self.open_editor]
    }
}

fn parse_cli(args: impl IntoIterator<Item = String>) -> (Options, bool, Vec<String>) {
    let mut cli = Options::default();
    let mut show_only = false;
    let mut files: Vec<String> = Vec::new();
    let mut switches = true;
    for a in args {
        if !switches {
            files.push(a);
            continue;
        }
        match a.to_ascii_lowercase().as_str() {
            "/i" | "-i" => cli.ignore_case = true,
            "/w" | "-w" => cli.ignore_all_blanks = true,
            "/l" | "-l" => cli.ignore_leading_blanks = true,
            "/e" | "-e" => cli.ignore_trailing_blanks = true,
            "/d" | "-d" => show_only = true,
            "--" => switches = false,
            _ => files.push(a),
        }
    }
    (cli, show_only, files)
}

fn main() {
    let Ok(args) = std::env::args_os().skip(1).map(|arg| arg.into_string()).collect::<Result<Vec<_>, _>>() else {
        let tx = Lang::system().text();
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(tx.invalid_path).as_ptr(), wide(APP_NAME).as_ptr(), MB_OK); }
        std::process::exit(1);
    };
    let restart_pos = std::env::var(RESTART_POS).ok().and_then(|s| {
        let v: Vec<i32> = s.split(',').filter_map(|n| n.parse().ok()).collect();
        (v.len() == 5).then(|| (RECT { left: v[0], top: v[1], right: v[2], bottom: v[3] }, v[4] != 0))
    });
    // only meant for this start; programs opened from bdiff must not inherit it
    std::env::remove_var(RESTART_POS);
    let (cli, show_only, files) = parse_cli(args);

    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let icc = INITCOMMONCONTROLSEX { dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_STANDARD_CLASSES | ICC_WIN95_CLASSES };
        InitCommonControlsEx(&icc);

        register_diff_class();
        if !take_over() {
            std::process::exit(1);
        }

        let config_dir = Config::dir();
        let mut cfg = match Config::load_in(&config_dir) {
            Ok(cfg) => cfg,
            Err(e) => {
                let tx = Lang::system().text();
                let text = tx.config_failed
                    .replace("{p}", &config_dir.join(CONFIG_FILE).display().to_string())
                    .replace("{e}", &error_reason(&e, tx));
                MessageBoxW(std::ptr::null_mut(), wide(&text).as_ptr(), wide(APP_NAME).as_ptr(), MB_OK | MB_ICONERROR);
                std::process::exit(1);
            }
        };
        cfg.ignore_case |= cli.ignore_case;
        cfg.ignore_all_blanks |= cli.ignore_all_blanks;
        cfg.ignore_leading_blanks |= cli.ignore_leading_blanks;
        cfg.ignore_trailing_blanks |= cli.ignore_trailing_blanks;
        cfg.show_differences_only |= show_only;
        let compare_at_start = files.iter().take(2).filter(|f| !f.trim().is_empty()).count() == 2;
        let expanded = restart_pos.is_some() && compare_at_start;
        let startup = Box::new(Startup {
            cfg,
            config_dir,
            left: files.first().cloned().unwrap_or_default(),
            right: files.get(1).cloned().unwrap_or_default(),
            compare_at_start,
            expanded,
        });

        let class_name = wide("BdiffMain");
        // resource 1 in res/app.rc
        let icon = |metric_x, metric_y| LoadImageW(hinstance(), 1 as *const u16, IMAGE_ICON, GetSystemMetrics(metric_x), GetSystemMetrics(metric_y), LR_DEFAULTCOLOR);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance(),
            hIcon: icon(SM_CXICON, SM_CYICON),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE + 1) as usize as *mut c_void,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: icon(SM_CXSMICON, SM_CYSMICON),
        };
        RegisterClassExW(&wc);

        let title = wide(APP_NAME);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            main_style(expanded),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1000,
            680,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance(),
            Box::into_raw(startup) as *mut c_void,
        );
        if hwnd.is_null() {
            return;
        }
        resize_main(hwnd, &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App));
        apply_theme(hwnd, &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App));
        let cli_keys: Vec<&str> = [
            (cli.ignore_case, "ignore_case"), (cli.ignore_all_blanks, "ignore_all_blanks"),
            (cli.ignore_leading_blanks, "ignore_leading_blanks"), (cli.ignore_trailing_blanks, "ignore_trailing_blanks"),
            (show_only, "show_differences_only"),
        ].into_iter().filter_map(|(enabled, key)| enabled.then_some(key)).collect();
        if !cli_keys.is_empty() {
            persist_option(hwnd, &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App), &cli_keys);
        }
        match restart_pos {
            Some((rect, maximized)) => {
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                GetWindowPlacement(hwnd, &mut wp);
                wp.rcNormalPosition = rect;
                wp.showCmd = (if maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }) as u32;
                SetWindowPlacement(hwnd, &wp);
                SetForegroundWindow(hwnd);
            }
            None => {
                ShowWindow(hwnd, SW_SHOW);
            }
        }
        check_if_due(hwnd, &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App));

        let mut msg = std::mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if panes::tab_key(hwnd, &msg) || handle_comparison_key(hwnd, &msg) {
                continue;
            }
            if IsDialogMessageW(hwnd, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

struct Startup {
    config_dir: PathBuf,
    cfg: Config,
    left: String,
    right: String,
    compare_at_start: bool,
    expanded: bool,
}

fn main_style(expanded: bool) -> u32 {
    let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
    if expanded { style } else { style & !WS_MAXIMIZEBOX }
}

unsafe fn resize_main(hwnd: HWND, app: &App) {
    unsafe {
        let dpi = app.dpi;
        let bar = ComparisonBar::measure(app);
        let mut frame = RECT::default();
        AdjustWindowRectExForDpi(&mut frame, main_style(app.expanded), 0, 0, dpi as u32);
        let frame_width = frame.right - frame.left;
        let frame_height = frame.bottom - frame.top;
        let mut current = RECT::default();
        GetWindowRect(hwnd, &mut current);
        let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let work = (GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0).then_some(monitor.rcWork);
        let mut client_width = if app.expanded { scale(1000, dpi) } else { bar.compact_width() + scale(48, dpi) };
        if let Some(rc) = work {
            client_width = client_width.min((rc.right - rc.left - frame_width).max(0));
        }
        let width = client_width + frame_width;
        let mut height = frame_height + if app.expanded { scale(680, dpi) } else { bar.compact_height(client_width, app.last.is_some()) };
        let mut x = current.left;
        let mut y = current.top;
        if let Some(rc) = work {
            height = height.min(rc.bottom - rc.top);
            x = x.clamp(rc.left, rc.right - width);
            y = y.clamp(rc.top, rc.bottom - height);
        }
        SetWindowPos(hwnd, std::ptr::null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_CREATE {
            let cs = lparam as *const CREATESTRUCTW;
            let startup = Box::from_raw((*cs).lpCreateParams as *mut Startup);
            let dpi = GetDpiForWindow(hwnd) as i32;
            let app = create_controls(hwnd, dpi, &startup);
            let ptr = Box::into_raw(Box::new(app));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            DragAcceptFiles(hwnd, 1);
            let mut rc = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            layout(hwnd, &*ptr, rc.right, rc.bottom);
            if startup.compare_at_start {
                do_compare(hwnd, &mut *ptr);
            }
            return 0;
        }
        let app_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
        if app_ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let app = &mut *app_ptr;
        if let Some(result) = dark_colors(hwnd, msg, wparam) {
            return result;
        }
        match msg {
            WM_DPICHANGED => {
                change_dpi(hwnd, app, (wparam & 0xFFFF) as i32, &*(lparam as *const RECT));
                0
            }
            WM_SETTINGCHANGE => {
                // Windows announces a switch between light and dark apps as "ImmersiveColorSet".
                if lparam != 0 && wide_ptr_or_empty(lparam as *const u16) == "ImmersiveColorSet" {
                    apply_theme(hwnd, app);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_GETMINMAXINFO => {
                let (width, height) = if app.expanded {
                    (scale(400, app.dpi), scale(290, app.dpi))
                } else {
                    let bar = ComparisonBar::measure(app);
                    let width = bar.compact_width();
                    (width, bar.compact_height(width, app.last.is_some()))
                };
                let mut rect = RECT { left: 0, top: 0, right: width, bottom: height };
                AdjustWindowRectExForDpi(&mut rect, main_style(app.expanded), 0, 0, app.dpi as u32);
                let info = &mut *(lparam as *mut MINMAXINFO);
                info.ptMinTrackSize.x = rect.right - rect.left;
                info.ptMinTrackSize.y = rect.bottom - rect.top;
                if !app.expanded {
                    let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                    if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0 {
                        info.ptMinTrackSize.x = info.ptMinTrackSize.x.min(monitor.rcWork.right - monitor.rcWork.left);
                    }
                }
                0
            }
            WM_SIZING if !app.expanded => {
                let rect = &mut *(lparam as *mut RECT);
                let mut frame = RECT::default();
                AdjustWindowRectExForDpi(&mut frame, main_style(false), 0, 0, app.dpi as u32);
                let width = rect.right - rect.left - (frame.right - frame.left);
                let height = ComparisonBar::measure(app).compact_height(width, app.last.is_some()) + frame.bottom - frame.top;
                if matches!(wparam as u32, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
                    rect.top = rect.bottom - height;
                } else {
                    rect.bottom = rect.top + height;
                }
                1
            }
            WM_SIZE => {
                if wparam != SIZE_MINIMIZED as WPARAM {
                    layout(hwnd, app, (lparam & 0xFFFF) as i32, ((lparam >> 16) & 0xFFFF) as i32);
                }
                0
            }
            WM_NOTIFY => {
                let hdr = &*(lparam as *const NMHDR);
                let id = hdr.idFrom as i32;
                if hdr.code == NM_CUSTOMDRAW && id == ID_OPEN_EDITOR {
                    return draw_editor_button(app, &*(lparam as *const NMCUSTOMDRAW));
                }
                if hdr.code == NM_CUSTOMDRAW && (ID_CASE..=ID_DIFFERENCES_ONLY).contains(&id) {
                    return draw_toggle(app, &*(lparam as *const NMCUSTOMDRAW));
                }
                if hdr.code == TTN_GETDISPINFOW {
                    tooltip_text(app, &mut *(lparam as *mut NMTTDISPINFOW));
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as i32;
                let code = ((wparam >> 16) & 0xFFFF) as u32;
                if id == ID_CHANGES && code == CBN_SELCHANGE {
                    let index = SendMessageW(app.changes, CB_GETCURSEL, 0, 0);
                    if index >= 0 {
                        select_difference(app, index as usize, None);
                    }
                }
                if matches!(id, ID_LEFT_PATH | ID_RIGHT_PATH) && code == EN_CHANGE && app.watch.as_ref().is_some_and(|watch| watch.notice.is_some()) {
                    sync_change_notice(hwnd, app);
                }
                if code == BN_CLICKED {
                    match id {
                        ID_LEFT_BROWSE => {
                            if let Some(p) = pick_file(hwnd, app, app.lang.text().pick_title[0], None) {
                                set_text(app.left_path, &p);
                            }
                        }
                        ID_RIGHT_BROWSE => {
                            if let Some(p) = pick_file(hwnd, app, app.lang.text().pick_title[1], None) {
                                set_text(app.right_path, &p);
                            }
                        }
                        // Enter in a field or an option sends IDOK, as for the default button
                        ID_COMPARE if app.cancel.is_some() => cancel_compare(app),
                        ID_COMPARE | IDOK => do_compare(hwnd, app),
                        ID_SETTINGS => show_settings(hwnd, app),
                        ID_PREVIOUS_DIFF | ID_NEXT_DIFF => jump_to_difference(app, id == ID_NEXT_DIFF),
                        ID_LAYOUT => toggle_arrangement(hwnd, app),
                        ID_RECOMPARE => do_compare(hwnd, app),
                        ID_SWAP_FILES => {
                            let left = get_text(app.left_path);
                            let right = get_text(app.right_path);
                            set_text(app.left_path, &right);
                            set_text(app.right_path, &left);
                            if !left.trim().is_empty() && !right.trim().is_empty() {
                                do_compare(hwnd, app);
                            }
                        }
                        ID_OPEN_EDITOR => show_editor_menu(hwnd, app),
                        ID_EDITOR_LEFT | ID_EDITOR_RIGHT => open_selected_side(hwnd, app, usize::from(id == ID_EDITOR_RIGHT)),
                        ID_CASE | ID_BLANKS | ID_AMOUNT | ID_LEAD | ID_TRAIL | ID_DIFFERENCES_ONLY => {
                            match id {
                                ID_BLANKS => update_whitespace_checks(app),
                                ID_AMOUNT => app.ignore_blank_amount = is_checked(app.c_amount),
                                ID_LEAD => app.ignore_leading_blanks = is_checked(app.c_lead),
                                ID_TRAIL => app.ignore_trailing_blanks = is_checked(app.c_trail),
                                ID_DIFFERENCES_ONLY if lparam == 0 => set_checked(app.c_differences_only, !is_checked(app.c_differences_only)),
                                _ => {}
                            }
                            if !save_toggle(hwnd, app, id) { return 0; }
                            if id == ID_DIFFERENCES_ONLY {
                                filter_visible_rows(app);
                            } else if !get_text(app.left_path).trim().is_empty() && !get_text(app.right_path).trim().is_empty() {
                                do_compare(hwnd, app);
                            }
                        }
                        _ => {}
                    }
                }
                0
            }
            WM_DROPFILES => {
                drop_files(hwnd, app, wparam as *mut c_void);
                0
            }
            WM_CONTEXTMENU if wparam as HWND == app.diff => {
                show_row_menu(hwnd, app, mouse_point(lparam));
                0
            }
            WM_APP_EDIT_ROW => {
                if let Some((file, line, _)) = row_action_target(app, mouse_point(lparam)) {
                    open_editor_at(hwnd, app, &file.to_path_buf(), line);
                }
                0
            }
            WM_APP_SELECT_ROW => {
                let dv = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
                let index = dv.content.blocks.partition_point(|block| block.end <= wparam);
                if dv.content.blocks.get(index).is_some_and(|block| block.contains(&wparam)) {
                    select_difference(app, index, Some(wparam));
                }
                0
            }
            WM_APP_COMPARED => {
                let finished = Box::from_raw(lparam as *mut Finished);
                if finished.generation == app.generation {
                    let mut successful = matches!(finished.outcome.status, Status::Identical | Status::Diffs(_) | Status::Binary(_));
                    app.cancel = None;
                    set_text(app.compare, app.lang.text().compare);
                    app.last = Some(finished.outcome.status);
                    let mut rows = finished.outcome.rows;
                    if !rows.set_filtered(is_checked(app.c_differences_only)) {
                        app.last = Some(Status::Memory);
                        successful = false;
                        rows = DiffRows::default();
                    }
                    if successful {
                        let names = rows.paths.each_ref().map(|p| panes::file_name(p));
                        set_text(hwnd, &format!("{APP_NAME} · {} | {}", names[0], names[1]));
                    } else {
                        set_text(hwnd, APP_NAME);
                    }
                    set_rows(app.diff, rows);
                    start_file_watch(hwnd, app, successful.then_some(finished.files));
                    populate_changes(app);
                    update_comparison_controls(app);
                    sync_change_notice(hwnd, app);
                    if successful && !app.expanded {
                        app.expanded = true;
                        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                        SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_MAXIMIZEBOX as isize);
                        resize_main(hwnd, app);
                    }
                    relayout(hwnd, app);
                    let dv = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
                    if let Some(first) = dv.content.blocks.first() {
                        let top = dv.row_y(first.start);
                        scroll_vertical(app.diff, dv, top);
                    }
                    if matches!(app.last, Some(Status::Memory)) {
                        show_error(hwnd, app, app.lang.text().err_memory.to_owned());
                    }
                }
                0
            }
            WM_APP_FILES_CHANGED => {
                if wparam == app.watch_generation && (-1..=WATCH_UNAVAILABLE as LPARAM).contains(&lparam) {
                    if let Some(watch) = &mut app.watch {
                        watch.notice = usize::try_from(lparam).ok();
                    }
                    sync_change_notice(hwnd, app);
                }
                0
            }
            WM_TIMER if wparam == SAVE_TIMER => {
                finish_save(hwnd, app);
                0
            }
            WM_TIMER if wparam == UPDATE_TIMER => {
                poll_update(hwnd, app);
                0
            }
            WM_CLOSE if IsWindowEnabled(hwnd) == 0 => 0,
            WM_CLOSE if app.pending.borrow().is_some() => {
                app.close_after_save = true;
                EnableWindow(hwnd, 0);
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                if let Some(cancel) = &app.cancel {
                    cancel.store(true, Ordering::Relaxed);
                }
                for font in [app.font, app.icon_font] {
                    if !font.is_null() {
                        DeleteObject(font as *mut c_void);
                    }
                }
                drop(Box::from_raw(app_ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe fn make_font(face: &str, height: i32) -> HFONT {
    unsafe { make_font_weight(face, height, FW_NORMAL as i32) }
}

unsafe fn make_font_weight(face: &str, height: i32, weight: i32) -> HFONT {
    let face = wide(face);
    unsafe { CreateFontW(height, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH as u32) | ((FF_DONTCARE as u32) << 4), face.as_ptr()) }
}

unsafe fn change_dpi(hwnd: HWND, app: &mut App, dpi: i32, suggested: &RECT) {
    unsafe {
        app.dpi = dpi;
        let old_fonts = [app.font, app.icon_font];
        app.font = make_font("Segoe UI", -(10 * dpi / 72));
        app.icon_font = make_font("Segoe MDL2 Assets", -scale(16, dpi));
        for h in [app.left_label, app.left_browse, app.right_label, app.right_browse, app.left_path, app.right_path, app.ignore_label, app.c_case, app.whitespace_label, app.c_blanks, app.c_amount, app.c_lead, app.c_trail, app.compare, app.status, app.arrangement, app.changes, app.change_notice, app.recompare] {
            SendMessageW(h, WM_SETFONT, app.font as WPARAM, 0);
        }
        for h in app.toolbar_buttons().into_iter().filter(|&h| h != app.arrangement).chain([app.settings]) {
            SendMessageW(h, WM_SETFONT, app.icon_font as WPARAM, 0);
        }
        for font in old_fonts {
            DeleteObject(font as *mut c_void);
        }
        let dv = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
        replace_diff_font(app.diff, dv, dpi, &app.comparison_font);

        SetWindowPos(hwnd, std::ptr::null_mut(), suggested.left, suggested.top, suggested.right - suggested.left, suggested.bottom - suggested.top, SWP_NOZORDER | SWP_NOACTIVATE);
        let mut client: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut client);
        layout(hwnd, app, client.right, client.bottom);
        update_scroll(app.diff, &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView));
        RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    }
}

unsafe fn create_control(parent: HWND, class: &str, text: &str, style: u32, exstyle: u32, id: i32, font: HFONT) -> HWND {
    let class_w = wide(class);
    let text_w = wide(text);
    unsafe {
        let h = CreateWindowExW(exstyle, class_w.as_ptr(), text_w.as_ptr(), WS_CHILD | WS_VISIBLE | style, 0, 0, 0, 0, parent, (id as usize) as *mut c_void, hinstance(), std::ptr::null());
        SendMessageW(h, WM_SETFONT, font as WPARAM, 1);
        h
    }
}

unsafe fn create_controls(hwnd: HWND, dpi: i32, startup: &Startup) -> App {
    let tx = startup.cfg.lang.text();
    unsafe {
        let font = make_font("Segoe UI", -(10 * dpi / 72));
        let icon_font = make_font("Segoe MDL2 Assets", -scale(16, dpi));
        let left_label = create_control(hwnd, "STATIC", tx.file1, 0, 0, 0, font);
        let left_path = create_control(hwnd, "EDIT", &startup.left, WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE, ID_LEFT_PATH, font);
        let left_browse = create_control(hwnd, "BUTTON", tx.choose, WS_TABSTOP | BS_PUSHBUTTON, 0, ID_LEFT_BROWSE, font);
        let right_label = create_control(hwnd, "STATIC", tx.file2, 0, 0, 0, font);
        let right_path = create_control(hwnd, "EDIT", &startup.right, WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE, ID_RIGHT_PATH, font);
        let right_browse = create_control(hwnd, "BUTTON", tx.choose, WS_TABSTOP | BS_PUSHBUTTON, 0, ID_RIGHT_BROWSE, font);

        let ignore_label = create_control(hwnd, "STATIC", tx.ignore, SS_CENTERIMAGE, 0, 0, font);
        let c_case = create_toggle(hwnd, tx.case, ID_CASE, font, startup.cfg.ignore_case);
        let whitespace_label = create_control(hwnd, "STATIC", tx.whitespace, SS_CENTERIMAGE, 0, 0, font);
        let c_lead = create_toggle(hwnd, tx.lead, ID_LEAD, font, startup.cfg.ignore_leading_blanks);
        let c_trail = create_toggle(hwnd, tx.trail, ID_TRAIL, font, startup.cfg.ignore_trailing_blanks);
        let c_amount = create_toggle(hwnd, tx.amount, ID_AMOUNT, font, startup.cfg.ignore_blank_amount);
        let c_blanks = create_toggle(hwnd, tx.blanks, ID_BLANKS, font, startup.cfg.ignore_all_blanks);
        let c_differences_only = create_toggle(hwnd, EYE, ID_DIFFERENCES_ONLY, icon_font, startup.cfg.show_differences_only);
        let previous_diff = create_control(hwnd, "BUTTON", PREVIOUS, WS_TABSTOP | WS_DISABLED | BS_PUSHBUTTON, 0, ID_PREVIOUS_DIFF, icon_font);
        let next_diff = create_control(hwnd, "BUTTON", NEXT, WS_TABSTOP | WS_DISABLED | BS_PUSHBUTTON, 0, ID_NEXT_DIFF, icon_font);
        let swap_files = create_control(hwnd, "BUTTON", SWAP, WS_TABSTOP | BS_PUSHBUTTON, 0, ID_SWAP_FILES, icon_font);
        let arrangement = create_control(hwnd, "BUTTON", ARRANGEMENT[usize::from(startup.cfg.stacked)], WS_TABSTOP | BS_PUSHBUTTON, 0, ID_LAYOUT, font);
        let open_editor = create_control(hwnd, "BUTTON", "", WS_TABSTOP | WS_DISABLED | BS_PUSHBUTTON, 0, ID_OPEN_EDITOR, icon_font);
        let toolbar_divider = create_control(hwnd, "STATIC", "", SS_ETCHEDVERT, 0, ID_TOOLBAR_DIVIDER, font);
        let settings = create_control(hwnd, "BUTTON", GEAR, WS_TABSTOP | BS_PUSHBUTTON, 0, ID_SETTINGS, icon_font);
        let compare = create_control(hwnd, "BUTTON", tx.compare, WS_TABSTOP | BS_DEFPUSHBUTTON, 0, ID_COMPARE, font);
        let changes = create_control(hwnd, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0, ID_CHANGES, font);
        let change_notice = create_control(hwnd, "STATIC", tx.changed_files[0], SS_CENTERIMAGE | SS_ENDELLIPSIS, 0, 0, font);
        let recompare = create_control(hwnd, "BUTTON", tx.recompare, WS_TABSTOP | BS_PUSHBUTTON, 0, ID_RECOMPARE, font);
        ShowWindow(change_notice, SW_HIDE);
        ShowWindow(recompare, SW_HIDE);

        let class_w = wide(DIFF_CLASS);
        let diff = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            class_w.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_TABSTOP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            hwnd,
            (ID_STATUS as usize + 100) as *mut c_void,
            hinstance(),
            (&startup.cfg.comparison_font as *const ComparisonFont).cast(),
        );
        let view = &mut *(GetWindowLongPtrW(diff, GWLP_USERDATA) as *mut DiffView);
        view.line_mode = startup.cfg.line_mode;
        view.stacked = startup.cfg.stacked;
        view.split = startup.cfg.split;
        let status = create_control(hwnd, "STATIC", "", SS_LEFTNOWORDWRAP | SS_ENDELLIPSIS, 0, ID_STATUS, font);

        let app = App {
            config_dir: startup.config_dir.clone(),
            editor_path: startup.cfg.editor_path.clone(),
            dpi,
            font,
            icon_font,
            left_label,
            left_browse,
            right_label,
            right_browse,
            left_path,
            right_path,
            ignore_label,
            c_case,
            whitespace_label,
            c_blanks,
            c_amount,
            c_lead,
            c_trail,
            toolbar_divider,
            c_differences_only,
            ignore_blank_amount: startup.cfg.ignore_blank_amount,
            ignore_leading_blanks: startup.cfg.ignore_leading_blanks,
            ignore_trailing_blanks: startup.cfg.ignore_trailing_blanks,
            compare,
            settings,
            diff,
            status,
            previous_diff,
            next_diff,
            swap_files,
            arrangement,
            open_editor,
            changes,
            change_notice,
            recompare,
            expanded: startup.expanded,
            next_drop: 0,
            lang: startup.cfg.lang,
            theme: startup.cfg.theme,
            line_mode: startup.cfg.line_mode,
            comparison_font: startup.cfg.comparison_font.clone(),
            last: None,
            cancel: None,
            generation: 0,
            watch_generation: 0,
            saved: RefCell::new(startup.cfg.clone()),
            watch: None, pending: RefCell::new(None), close_after_save: false,
            updates: Updates::new(startup.cfg.update_auto),
        };
        update_whitespace_checks(&app);
        create_tooltips(hwnd, &app);
        app
    }
}

unsafe fn apply_texts(app: &App) {
    let tx = app.lang.text();
    unsafe {
        for (h, s) in [
            (app.left_label, tx.file1),
            (app.right_label, tx.file2),
            (app.left_browse, tx.choose),
            (app.right_browse, tx.choose),
            (app.ignore_label, tx.ignore),
            (app.c_case, tx.case),
            (app.whitespace_label, tx.whitespace),
            (app.c_blanks, tx.blanks),
            (app.c_amount, tx.amount),
            (app.c_lead, tx.lead),
            (app.c_trail, tx.trail),
            (app.compare, if app.cancel.is_some() { tx.cancel } else { tx.compare }),
            (app.recompare, tx.recompare),
        ] {
            set_text(h, s);
        }
        populate_changes(app);
        update_comparison_controls(app);
        sync_change_notice(GetParent(app.compare), app);
    }
}

unsafe fn create_toggle(hwnd: HWND, text: &str, id: i32, font: HFONT, on: bool) -> HWND {
    let h = unsafe { create_control(hwnd, "BUTTON", text, WS_TABSTOP | BS_AUTOCHECKBOX | BS_PUSHLIKE, 0, id, font) };
    unsafe { set_checked(h, on) };
    h
}

unsafe fn create_tooltips(hwnd: HWND, app: &App) {
    unsafe {
        let tips = CreateWindowExW(
            WS_EX_TOPMOST, TOOLTIPS_CLASSW, std::ptr::null(), WS_POPUP | TTS_ALWAYSTIP,
            CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT,
            hwnd, std::ptr::null_mut(), hinstance(), std::ptr::null(),
        );
        if tips.is_null() {
            return;
        }
        for button in app.toolbar_buttons().into_iter().chain([app.settings, app.c_lead, app.c_trail, app.c_amount, app.c_blanks]) {
            let tool = TTTOOLINFOW {
                cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                hwnd,
                uId: button as usize,
                lpszText: usize::MAX as PWSTR,
                ..Default::default()
            };
            SendMessageW(tips, TTM_ADDTOOLW, 0, &tool as *const TTTOOLINFOW as LPARAM);
        }
    }
}

unsafe fn tooltip_text(app: &App, tip: &mut NMTTDISPINFOW) {
    let tx = app.lang.text();
    let text = match unsafe { GetDlgCtrlID(tip.hdr.idFrom as HWND) } {
        ID_LEAD => tx.whitespace_tips[0],
        ID_TRAIL => tx.whitespace_tips[1],
        ID_BLANKS => tx.whitespace_tips[2],
        ID_AMOUNT => tx.whitespace_tips[3],
        ID_DIFFERENCES_ONLY => tx.differences_only,
        ID_PREVIOUS_DIFF => tx.previous_diff,
        ID_NEXT_DIFF => tx.next_diff,
        ID_SWAP_FILES => tx.swap_files,
        ID_LAYOUT => {
            let view = unsafe { &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView) };
            tx.arrangement[usize::from(view.stacked)]
        }
        ID_OPEN_EDITOR => tx.open_editor,
        ID_SETTINGS => tx.settings,
        _ => return,
    };
    tip.szText.fill(0);
    for (slot, unit) in tip.szText[..79].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
    tip.lpszText = tip.szText.as_mut_ptr();
}

unsafe fn set_checked(h: HWND, on: bool) {
    unsafe { SendMessageW(h, BM_SETCHECK, if on { BST_CHECKED } else { BST_UNCHECKED } as WPARAM, 0) };
}

unsafe fn update_whitespace_checks(app: &App) {
    unsafe {
        let all = is_checked(app.c_blanks);
        for (control, selected) in [(app.c_lead, app.ignore_leading_blanks), (app.c_trail, app.ignore_trailing_blanks), (app.c_amount, app.ignore_blank_amount)] {
            set_checked(control, all || selected);
            EnableWindow(control, i32::from(!all));
        }
    }
}

unsafe fn set_bounds(h: HWND, x: i32, y: i32, w: i32, ht: i32) {
    unsafe { MoveWindow(h, x, y, w, ht, 1) };
}

unsafe fn control_visible(control: HWND) -> bool {
    (unsafe { GetWindowLongPtrW(control, GWL_STYLE) }) & WS_VISIBLE as isize != 0
}

unsafe fn show_control(control: HWND, visible: bool) {
    unsafe {
        if control_visible(control) != visible {
            ShowWindow(control, if visible { SW_SHOWNA } else { SW_HIDE });
        }
    }
}

unsafe fn relayout(hwnd: HWND, app: &App) {
    unsafe {
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect);
        layout(hwnd, app, rect.right, rect.bottom);
    }
}

struct ComparisonBar {
    margin: i32,
    gap: i32,
    button_height: i32,
    browse_width: i32,
    icon_width: i32,
    status_height: i32,
    ignore_width: i32,
    case_width: i32,
    whitespace_width: i32,
    segments: [i32; 4],
}

impl ComparisonBar {
    unsafe fn measure(app: &App) -> Self {
        let dpi = app.dpi;
        let label = |control| unsafe { text_width(control, app.font) };
        let toggle = |control| label(control) + scale(16, dpi);
        Self {
            margin: scale(12, dpi),
            gap: scale(8, dpi),
            button_height: scale(24, dpi),
            browse_width: scale(110, dpi),
            icon_width: scale(28, dpi),
            status_height: scale(18, dpi),
            ignore_width: label(app.ignore_label),
            case_width: toggle(app.c_case),
            whitespace_width: label(app.whitespace_label),
            segments: [app.c_lead, app.c_trail, app.c_amount, app.c_blanks].map(toggle),
        }
    }

    fn settings_x(&self, width: i32) -> i32 {
        width - self.margin - self.browse_width - self.gap - self.icon_width
    }

    fn whitespace_x(&self) -> i32 {
        2 * self.margin + self.ignore_width + self.gap + self.case_width
    }

    fn whitespace_end(&self) -> i32 {
        self.whitespace_x() + self.whitespace_width + self.gap + self.segments.iter().sum::<i32>()
    }

    fn compact_width(&self) -> i32 {
        self.whitespace_end() + 2 * self.gap + self.margin + self.browse_width + self.icon_width
    }

    fn option_positions(&self, width: i32, toolbar_x: i32, toolbar_y: i32) -> (i32, i32, i32) {
        let row_step = self.button_height + self.gap;
        let case_y = toolbar_y + if self.whitespace_end() + self.gap > toolbar_x { row_step } else { 0 };
        if self.whitespace_end() > width - self.margin {
            (case_y, self.margin, case_y + row_step)
        } else {
            (case_y, self.whitespace_x(), case_y)
        }
    }

    fn compact_height(&self, width: i32, show_status: bool) -> i32 {
        let toolbar_y = self.margin + 2 * self.button_height;
        let (_, _, whitespace_y) = self.option_positions(width, self.settings_x(width), toolbar_y);
        let status = if show_status { self.gap + self.status_height } else { 0 };
        whitespace_y + self.button_height + status + self.margin
    }
}

unsafe fn layout(hwnd: HWND, app: &App, cw: i32, ch: i32) {
    unsafe {
        let d = app.dpi;
        let bar = ComparisonBar::measure(app);
        let compact_status = app.last.is_some();
        if !app.expanded {
            let wanted = bar.compact_height(cw, compact_status);
            if ch != wanted {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect) != 0 && SetWindowPos(
                    hwnd, std::ptr::null_mut(), 0, 0, rect.right - rect.left,
                    rect.bottom - rect.top + wanted - ch,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                ) != 0 {
                    return;
                }
            }
        }
        let m = bar.margin;
        let line = bar.button_height;
        let gap = bar.gap;
        let lab = text_width(app.left_label, app.font).max(text_width(app.right_label, app.font)) + m;
        let browse = bar.browse_width;
        let action_x = cw - m - browse;
        let row_h = scale(22, d);
        let mut positions = Vec::with_capacity(22);
        let mut place = |h, x, y, w: i32, hgt: i32| positions.push((h, x, y, w.max(0), hgt.max(0)));

        let mut y = m;
        for (label, edit, button) in [(app.left_label, app.left_path, app.left_browse), (app.right_label, app.right_path, app.right_browse)] {
            place(label, m, y + scale(3, d), lab, row_h);
            place(edit, m + lab, y, action_x - gap - m - lab, row_h);
            place(button, action_x, y, browse, row_h);
            y += line;
        }

        let btn_h = bar.button_height;
        let icon_w = bar.icon_width;
        let icon_gap = scale(3, d);
        let divider_w = scale(2, d);
        let divider_h = scale(16, d);
        let settings_x = bar.settings_x(cw);
        let divider_x = settings_x - gap - divider_w;
        let tools = app.toolbar_buttons();
        let toolbar_x = if app.expanded {
            divider_x - gap - tools.len() as i32 * icon_w - (tools.len() as i32 - 1) * icon_gap
        } else {
            settings_x
        };
        for (i, control) in tools.into_iter().enumerate() {
            show_control(control, app.expanded);
            place(control, toolbar_x + i as i32 * (icon_w + icon_gap), y, icon_w, btn_h);
        }
        show_control(app.toolbar_divider, app.expanded);
        place(app.toolbar_divider, divider_x, y + (btn_h - divider_h) / 2, divider_w, divider_h);
        place(app.settings, settings_x, y, icon_w, btn_h);
        place(app.compare, action_x, y, browse, btn_h);

        let (case_y, mut x, whitespace_y) = bar.option_positions(cw, toolbar_x, y);
        place(app.ignore_label, m, case_y, bar.ignore_width, btn_h);
        place(app.c_case, m + bar.ignore_width + gap, case_y, bar.case_width, btn_h);
        place(app.whitespace_label, x, whitespace_y, bar.whitespace_width, btn_h);
        x += bar.whitespace_width + gap;
        for (button, w) in [app.c_lead, app.c_trail, app.c_amount, app.c_blanks].into_iter().zip(bar.segments) {
            place(button, x, whitespace_y, w, btn_h);
            x += w;
        }
        y = whitespace_y + btn_h + gap;

        if control_visible(app.recompare) {
            let width = text_width(app.recompare, app.font) + 2 * m;
            place(app.change_notice, m, y, cw - width - 2 * m - gap, btn_h);
            place(app.recompare, cw - m - width, y, width, btn_h);
            y += btn_h + gap;
        }
        let show_changes = app.expanded && SendMessageW(app.changes, CB_GETCOUNT, 0, 0) > 0;
        show_control(app.changes, show_changes);
        if show_changes {
            place(app.changes, m, y, cw - 2 * m, scale(180, d));
            y += row_h + gap;
        }

        let status_h = bar.status_height;
        let footer_y = if app.expanded { ch - m - status_h } else { y };
        show_control(app.status, app.expanded || compact_status);
        place(app.status, m, footer_y, cw - 2 * m, status_h);
        show_control(app.diff, app.expanded);
        if app.expanded {
            place(app.diff, m, y, cw - 2 * m, footer_y - gap - y);
        }

        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_NOCOPYBITS;
        let mut batch = BeginDeferWindowPos(positions.len() as i32);
        for &(h, x, y, w, height) in &positions {
            if batch.is_null() {
                break;
            }
            batch = DeferWindowPos(batch, h, std::ptr::null_mut(), x, y, w, height, flags);
        }
        if batch.is_null() || EndDeferWindowPos(batch) == 0 {
            for (h, x, y, w, height) in positions {
                SetWindowPos(h, std::ptr::null_mut(), x, y, w, height, flags);
            }
        }
        RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
    }
}

unsafe fn update_comparison_controls(app: &App) {
    unsafe {
        let dv = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
        let selected = dv.selected;
        let block_count = dv.content.blocks.len();
        let tx = app.lang.text();
        let status = match selected {
            Some(i) => {
                let numbers = dv.selected_row.map_or_else(
                    || dv.content.first_lines(i),
                    |index| [0, 1].map(|side| row_cell(&dv.content.rows[index], side).as_ref().map(|(number, _)| *number)),
                );
                let numbers = format_line_ranges(numbers.map(|number| number.map(|n| (n, n))));
                let position = tx.diff_position.replace("{i}", &(i + 1).to_string()).replace("{n}", &block_count.to_string());
                format!("{position} · {}: {numbers}", tx.line_numbers)
            }
            None => app.last.as_ref().map(|s| s.text(tx)).unwrap_or_default(),
        };
        set_text(app.status, &status);
        let available = app.cancel.is_none() && matches!(app.last, Some(Status::Diffs(_)));
        let previous = available && selected.is_some_and(|i| i > 0);
        let next = available && selected.map_or(0, |i| i + 1) < block_count;
        let editor = available && selected.is_some();
        SendMessageW(app.changes, CB_SETCURSEL, selected.unwrap_or(usize::MAX), 0);
        EnableWindow(app.changes, available.into());
        let focus = GetFocus();
        if (focus == app.previous_diff && !previous) || (focus == app.next_diff && !next) || (focus == app.open_editor && !editor) {
            SetFocus(app.diff);
        }
        EnableWindow(app.previous_diff, previous.into());
        EnableWindow(app.next_diff, next.into());
        EnableWindow(app.open_editor, editor.into());
    }
}

fn format_line_ranges(ranges: [Option<(usize, usize)>; 2]) -> String {
    let [left, right] = ranges.map(|range| match range {
        Some((first, last)) if first != last => format!("{first}–{last}"),
        Some((first, _)) => first.to_string(),
        None => "–".to_string(),
    });
    format!("{left} | {right}")
}

fn change_label(tx: &Text, names: [&str; 2], index: usize, ranges: [Option<(usize, usize)>; 2], previous: [usize; 2]) -> String {
    let span = |side: usize, (first, last): (usize, usize)| {
        if first == last { format!("{} {first}", names[side]) } else { format!("{} {first}–{last}", names[side]) }
    };
    let (kind, description) = match ranges {
        [Some(left), Some(right)] => (0, format!("{} · {}", span(0, left), span(1, right))),
        [left, right] => {
            let side = usize::from(right.is_some());
            let other = 1 - side;
            let mut text = span(side, left.or(right).unwrap());
            if previous[other] > 0 {
                text.push_str(&format!(" {} {} {}", tx.after_line, names[other], previous[other]));
            }
            (if side == 1 { 1 } else { 2 }, text)
        }
    };
    format!("{} · {} · {description}", index + 1, tx.change_types[kind])
}

unsafe fn populate_changes(app: &App) {
    unsafe {
        let view = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
        let contents = &view.content;
        let tx = app.lang.text();
        SendMessageW(app.changes, WM_SETREDRAW, 0, 0);
        SendMessageW(app.changes, CB_RESETCONTENT, 0, 0);
        SendMessageW(app.changes, CB_SETCUEBANNER, 0, wide(tx.pick_change).as_ptr() as LPARAM);
        if matches!(app.last, Some(Status::Diffs(_))) {
            let original = contents.hidden.as_ref().map_or(&contents.blocks, |(_, blocks)| blocks);
            let names = tx.pane_names[usize::from(view.stacked)];
            let mut previous = [0; 2];
            let mut end = 0;
            for (index, block) in original.iter().enumerate() {
                let gap = block.start - end;
                for line in &mut previous { *line += gap; }
                let ranges = contents.line_ranges(index);
                let label = wide(&change_label(tx, names, index, ranges, previous));
                for (side, range) in ranges.iter().enumerate() {
                    if let Some((_, last)) = range { previous[side] = *last; }
                }
                end = block.end;
                SendMessageW(app.changes, CB_ADDSTRING, 0, label.as_ptr() as LPARAM);
            }
        }
        SendMessageW(app.changes, WM_SETREDRAW, 1, 0);
    }
}

unsafe fn jump_to_difference(app: &App, forward: bool) {
    if app.cancel.is_some() || !matches!(app.last, Some(Status::Diffs(_))) {
        return;
    }
    unsafe {
        let dv = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
        let index = if forward { Some(dv.selected.map_or(0, |i| i + 1)) } else { dv.selected.and_then(|i| i.checked_sub(1)) };
        if let Some(index) = index.filter(|&index| index < dv.content.blocks.len()) {
            select_difference(app, index, None);
            SetFocus(app.diff);
        }
    }
}

unsafe fn select_difference(app: &App, index: usize, clicked_row: Option<usize>) {
    if app.cancel.is_some() || !matches!(app.last, Some(Status::Diffs(_))) {
        return;
    }
    unsafe {
        let dv = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
        let Some(block) = dv.content.blocks.get(index) else { return };
        let top = dv.row_y(block.start);
        dv.selected = Some(index);
        dv.selected_row = clicked_row;
        if clicked_row.is_some() {
            InvalidateRect(app.diff, std::ptr::null(), 1);
        } else {
            scroll_vertical(app.diff, dv, top);
        }
        update_comparison_controls(app);
    }
}

unsafe fn toggle_arrangement(hwnd: HWND, app: &App) {
    unsafe {
        let dv = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
        dv.stacked = !dv.stacked;
        if !persist_option(hwnd, app, &["stacked"]) {
            dv.stacked = !dv.stacked;
            return;
        }
        set_text(app.arrangement, ARRANGEMENT[usize::from(dv.stacked)]);
        populate_changes(app);
        update_comparison_controls(app);
        update_scroll(app.diff, dv);
        if let Some(index) = dv.selected {
            let row = dv.row_y(dv.selected_row.unwrap_or(dv.content.blocks[index].start));
            let page = panes::window_layout(app.diff, dv).page_height();
            if row < dv.top || row >= dv.top.saturating_add(page) {
                scroll_vertical(app.diff, dv, row);
            }
        }
        InvalidateRect(app.diff, std::ptr::null(), 1);
        SetFocus(app.diff);
        relayout(hwnd, app);
    }
}

unsafe fn handle_comparison_key(hwnd: HWND, msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let key = msg.wParam as u16;
    if key == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_C && unsafe { GetKeyState(VK_CONTROL as i32) } < 0 {
        unsafe {
            let app = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App);
            if msg.hwnd != app.diff { return false; }
            if msg.lParam & KEY_WAS_DOWN == 0 { copy_selected_text(hwnd, app); }
        }
        return true;
    }
    if !matches!(key, VK_UP | VK_DOWN | VK_W | VK_S | VK_A | VK_D | VK_SPACE | VK_Q | VK_E | VK_R | VK_F
        | VK_LEFT | VK_RIGHT | VK_HOME | VK_END | VK_PRIOR | VK_NEXT)
    {
        return false;
    }
    unsafe {
        let app = &*(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const App);
        if GetParent(msg.hwnd) == app.diff { return false; }
        if msg.hwnd == app.left_path || msg.hwnd == app.right_path || msg.hwnd == app.changes || GetKeyState(VK_CONTROL as i32) < 0 {
            return false;
        }
        if matches!(key, VK_Q | VK_E | VK_R | VK_F) {
            if msg.hwnd != app.diff {
                return false;
            }
            if msg.lParam & KEY_WAS_DOWN == 0 {
                match key {
                    VK_Q => PostMessageW(hwnd, WM_COMMAND, ID_EDITOR_LEFT as WPARAM, 0),
                    VK_E => PostMessageW(hwnd, WM_COMMAND, ID_EDITOR_RIGHT as WPARAM, 0),
                    VK_F => PostMessageW(hwnd, WM_COMMAND, ID_DIFFERENCES_ONLY as WPARAM, 0),
                    _ => PostMessageW(hwnd, WM_COMMAND, IDOK as WPARAM, 0),
                };
            }
        } else if matches!(key, VK_HOME | VK_END | VK_PRIOR | VK_NEXT) {
            if msg.hwnd != app.diff {
                return false;
            }
            let command = match key {
                VK_HOME => SB_TOP,
                VK_END => SB_BOTTOM,
                VK_PRIOR => SB_PAGEUP,
                _ => SB_PAGEDOWN,
            };
            PostMessageW(app.diff, WM_VSCROLL, command as WPARAM, 0);
        } else if matches!(key, VK_A | VK_D | VK_LEFT | VK_RIGHT) {
            if matches!(key, VK_LEFT | VK_RIGHT) && msg.hwnd != app.diff {
                return false;
            }
            let dv = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
            if dv.line_mode != LineMode::Scroll {
                return false;
            }
            let step = 4 * dv.char_w * if matches!(key, VK_D | VK_RIGHT) { 1 } else { -1 };
            scroll_horizontal(app.diff, dv, dv.horizontal.saturating_add(step));
        } else {
            if key == VK_SPACE && msg.hwnd != app.diff {
                return false;
            }
            if app.cancel.is_some() || !matches!(app.last, Some(Status::Diffs(_))) {
                return false;
            }
            let forward = if key == VK_SPACE { GetKeyState(VK_SHIFT as i32) >= 0 } else { matches!(key, VK_DOWN | VK_S) };
            jump_to_difference(app, forward);
        }
        true
    }
}

fn drop_side(empty: [bool; 2], next: usize) -> usize {
    empty.into_iter().position(|value| value).unwrap_or(next)
}

unsafe fn drop_files(hwnd: HWND, app: &mut App, hdrop: *mut c_void) {
    unsafe {
        let mut point = POINT::default();
        let in_client = DragQueryPoint(hdrop, &mut point) != 0;
        let count = DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0);
        let files = (0..count.min(2)).filter_map(|index| {
            let length = DragQueryFileW(hdrop, index, std::ptr::null_mut(), 0);
            let mut buffer = vec![0u16; length as usize + 1];
            let copied = DragQueryFileW(hdrop, index, buffer.as_mut_ptr(), buffer.len() as u32);
            (copied != 0).then(|| String::from_utf16(&buffer[..copied as usize]))
        }).collect::<Result<Vec<_>, _>>();
        DragFinish(hdrop);
        let Ok(files) = files else {
            show_error(hwnd, app, app.lang.text().invalid_path.to_string());
            return;
        };

        let fields = [app.left_path, app.right_path];
        match files.as_slice() {
            [left, right] => {
                set_text(fields[0], left);
                set_text(fields[1], right);
                app.next_drop = 0;
            }
            [file] => {
                let mut target = None;
                if in_client && ClientToScreen(hwnd, &mut point) != 0 {
                    target = fields.iter().position(|&field| {
                        let mut rect = RECT::default();
                        GetWindowRect(field, &mut rect) != 0 && point_in_rect(point, rect)
                    });
                }
                let side = target.unwrap_or_else(|| {
                    let empty = fields.map(|field| get_text(field).trim().is_empty());
                    let side = drop_side(empty, app.next_drop);
                    app.next_drop = 1 - side;
                    side
                });
                set_text(fields[side], file);
            }
            _ => return,
        }
        if fields.into_iter().all(|field| !get_text(field).trim().is_empty()) {
            do_compare(hwnd, app);
        }
    }
}

fn mouse_point(lparam: LPARAM) -> POINT {
    POINT { x: lparam as i16 as i32, y: (lparam >> 16) as i16 as i32 }
}

fn point_in_rect(point: POINT, rect: RECT) -> bool {
    (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
}

unsafe fn view_cell(diff: HWND, view: &DiffView, point: POINT) -> Option<(usize, usize)> {
    let panes = unsafe { view_panes(diff, view) };
    let side = panes.iter().position(|&pane| point_in_rect(point, pane))?;
    let row = view.row_at(view.top.saturating_add(point.y - panes[side].top));
    let content = view.content.rows.get(row)?;
    row_cell(content, side).as_ref()?;
    Some((row, side))
}

unsafe fn row_action_target(app: &App, point: POINT) -> Option<(&Path, usize, &str)> {
    if app.cancel.is_some() || !matches!(app.last, Some(Status::Diffs(_) | Status::Identical)) {
        return None;
    }
    unsafe {
        let view = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
        let (row, side) = view_cell(app.diff, view, point)?;
        let (line, text) = row_cell(&view.content.rows[row], side).as_ref()?;
        Some((&view.content.paths[side], *line, text))
    }
}

unsafe fn copy_selected_text(hwnd: HWND, app: &App) {
    unsafe {
        let view = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
        if let Some(text) = view.text_selection.and_then(|s| s.text(&view.content.rows)) {
            if !copy_to_clipboard(hwnd, &text) { show_error(hwnd, app, app.lang.text().copy_failed.to_string()); }
        }
    }
}

unsafe fn show_row_menu(hwnd: HWND, app: &App, screen: POINT) {
    if app.cancel.is_some() || !matches!(app.last, Some(Status::Diffs(_) | Status::Identical)) {
        return;
    }
    unsafe {
        let dv = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
        let keyboard = (screen.x, screen.y) == (-1, -1);
        let mut anchor = screen;
        let (row, side) = if keyboard {
            let selected = dv.text_selection.filter(|s| s.active());
            let row = selected.map(|s| s.end.row).or(dv.selected_row)
                .or_else(|| dv.selected.map(|i| dv.content.blocks[i].start)).unwrap_or_else(|| dv.row_at(dv.top));
            let side = selected.map(|s| s.side);
            let pane = view_panes(app.diff, dv)[side.unwrap_or(0)];
            anchor = POINT { x: pane.left + dv.char_w * dv.gutter_columns,
                y: (pane.top + dv.row_y(row) - dv.top + dv.line_h).clamp(pane.top, pane.bottom.max(pane.top)) };
            ClientToScreen(app.diff, &mut anchor);
            (row, side)
        } else {
            let mut point = screen;
            if ScreenToClient(app.diff, &mut point) == 0 { return; }
            let Some((row, side)) = view_cell(app.diff, dv, point) else { return };
            (row, Some(side))
        };
        let Some(row) = dv.content.rows.get(row) else { return };
        let targets = [0, 1].map(|n| row_cell(row, n).as_ref().map(|(line, text)| (dv.content.paths[n].clone(), *line, text.clone())));
        let tx = app.lang.text();
        let menu = CreatePopupMenu();
        if menu.is_null() { return; }
        let selected = dv.text_selection.filter(|s| s.active() && side.is_none_or(|side| side == s.side));
        let flags = if selected.is_some() { MF_STRING } else { MF_STRING | MF_GRAYED };
        AppendMenuW(menu, flags, ID_COPY_SELECTION, wide(tx.copy_selection).as_ptr());
        for (n, target) in targets.iter().enumerate() {
            if target.is_none() || side.is_some_and(|side| side != n) { continue; }
            for (command, action) in [(ID_COPY_LINE, tx.copy_line), (ID_EDIT_LINE, tx.edit_line)] {
                let label = if keyboard {
                    format!("{} – {}", action, [tx.file1, tx.file2][n].trim_end_matches(':'))
                } else { action.to_string() };
                AppendMenuW(menu, MF_STRING, 2 * n + command, wide(&label).as_ptr());
            }
        }
        let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, anchor.x, anchor.y, 0, hwnd, std::ptr::null()) as usize;
        DestroyMenu(menu);
        if command == 0 { return; }
        if command == ID_COPY_SELECTION {
            copy_selected_text(hwnd, app);
            return;
        }
        if let Some((file, line, text)) = &targets[(command - 1) / 2] {
            if (command - 1) % 2 == 0 {
                if !copy_to_clipboard(hwnd, text) { show_error(hwnd, app, tx.copy_failed.to_string()); }
            } else {
                open_editor_at(hwnd, app, file, *line);
            }
        }
    }
}

unsafe fn copy_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let text = wide(text);
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * std::mem::size_of::<u16>());
        if memory.is_null() {
            return false;
        }
        let data = GlobalLock(memory) as *mut u16;
        if !data.is_null() {
            std::ptr::copy_nonoverlapping(text.as_ptr(), data, text.len());
            GlobalUnlock(memory);
            if OpenClipboard(hwnd) != 0 {
                let copied = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, memory).is_null();
                CloseClipboard();
                if copied {
                    return true;
                }
            }
        }
        GlobalFree(memory);
        false
    }
}

unsafe fn draw_editor_button(app: &App, cd: &NMCUSTOMDRAW) -> LRESULT {
    if cd.dwDrawStage == CDDS_PREPAINT {
        return CDRF_NOTIFYPOSTPAINT as LRESULT;
    }
    if cd.dwDrawStage != CDDS_POSTPAINT {
        return CDRF_DODEFAULT as LRESULT;
    }
    let control = cd.hdr.hwndFrom;
    let enabled = IsWindowEnabled(control) != 0;
    let state = if !enabled {
        PBS_DISABLED
    } else if cd.uItemState & CDIS_SELECTED != 0 {
        PBS_PRESSED
    } else if cd.uItemState & CDIS_HOT != 0 {
        PBS_HOT
    } else {
        PBS_NORMAL
    };
    let theme = GetWindowTheme(control);
    let mut foreground = 0;
    if theme == 0 || GetThemeColor(theme, BP_PUSHBUTTON, state, TMT_TEXTCOLOR as i32, &mut foreground) < 0 {
        foreground = if enabled && is_dark_theme() { DARK_TEXT } else { GetSysColor(if enabled { COLOR_BTNTEXT } else { COLOR_GRAYTEXT }) };
    }
    let dc = cd.hdc;
    let area = cd.rc;
    let size = scale(16, app.dpi);
    let background = match GetPixel(dc, (area.left + area.right) / 2, (area.top + area.bottom) / 2) {
        CLR_INVALID if is_dark_theme() => DARK_FIELD,
        CLR_INVALID => GetSysColor(COLOR_BTNFACE as i32),
        color => color,
    };
    const WIDTH: usize = 64;
    const MASK: &[u8; WIDTH * WIDTH] = include_bytes!("../res/edit-64.mask");
    let foreground = foreground.to_le_bytes();
    let background = background.to_le_bytes();
    let pixels = MASK.map(|coverage| {
        let coverage = u32::from(coverage);
        let channel = |index: usize| {
            (u32::from(foreground[index]) * coverage
                + u32::from(background[index]) * (255 - coverage)
                + 127)
                / 255
        };
        (channel(0) << 16) | (channel(1) << 8) | channel(2)
    });
    let bitmap = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: WIDTH as i32,
            biHeight: -(WIDTH as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let saved = SaveDC(dc);
    if saved != 0 {
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
    }
    StretchDIBits(
        dc,
        (area.left + area.right - size) / 2,
        (area.top + area.bottom - size) / 2,
        size,
        size,
        0,
        0,
        WIDTH as i32,
        WIDTH as i32,
        pixels.as_ptr().cast(),
        &bitmap,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    if saved != 0 {
        RestoreDC(dc, saved);
    }
    CDRF_DODEFAULT as LRESULT
}

unsafe fn draw_toggle(app: &App, cd: &NMCUSTOMDRAW) -> LRESULT {
    let control = cd.hdr.hwndFrom;
    if cd.dwDrawStage != CDDS_PREPAINT || !unsafe { is_checked(control) } {
        return CDRF_DODEFAULT as LRESULT;
    }
    let enabled = unsafe { IsWindowEnabled(control) } != 0;
    let hot = cd.uItemState & CDIS_HOT != 0;
    let (fill, border, ink) = match (is_dark_theme(), enabled, hot) {
        (true, false, _) => (rgb(54, 66, 78), rgb(94, 110, 126), rgb(172, 184, 196)),
        (true, true, true) => (rgb(45, 88, 133), rgb(126, 184, 239), DARK_TEXT),
        (true, true, false) => (rgb(38, 74, 110), rgb(126, 184, 239), DARK_TEXT),
        (false, false, _) => (rgb(220, 229, 238), rgb(160, 174, 189), rgb(79, 93, 107)),
        (false, true, true) => (rgb(184, 218, 250), rgb(0, 95, 184), rgb(17, 17, 17)),
        (false, true, false) => (rgb(203, 228, 252), rgb(0, 95, 184), rgb(17, 17, 17)),
    };
    let hdc = cd.hdc;
    let mut rect = cd.rc;
    unsafe {
        let brush = GetStockObject(DC_BRUSH) as HBRUSH;
        let old_brush_color = SetDCBrushColor(hdc, fill);
        FillRect(hdc, &rect, brush);
        SetDCBrushColor(hdc, border);
        FrameRect(hdc, &rect, brush);
        SetDCBrushColor(hdc, old_brush_color);
        let text = wide(&get_text(control));
        let font = if control == app.c_differences_only { app.icon_font } else { app.font };
        let old_font = SelectObject(hdc, font);
        let old_mode = SetBkMode(hdc, TRANSPARENT as i32);
        let old_ink = SetTextColor(hdc, ink);
        DrawTextW(hdc, text.as_ptr(), text.len() as i32 - 1, &mut rect, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        SetTextColor(hdc, old_ink);
        SetBkMode(hdc, old_mode);
        SelectObject(hdc, old_font);
        if cd.uItemState & CDIS_FOCUS != 0 && cd.uItemState & CDIS_SHOWKEYBOARDCUES != 0 {
            InflateRect(&mut rect, -scale(3, app.dpi), -scale(3, app.dpi));
            DrawFocusRect(hdc, &rect);
        }
    }
    CDRF_SKIPDEFAULT as LRESULT
}

unsafe extern "system" fn editor_menu_keys(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == MSGF_MENU as i32 {
            let msg = &mut *(lparam as *mut MSG);
            if msg.message == WM_KEYDOWN {
                match msg.wParam as u16 {
                    VK_W => msg.wParam = VK_UP as WPARAM,
                    VK_S => msg.wParam = VK_DOWN as WPARAM,
                    VK_SPACE if msg.lParam & KEY_WAS_DOWN != 0 => return 1,
                    VK_SPACE => msg.wParam = VK_RETURN as WPARAM,
                    _ => {}
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}

unsafe fn text_width(h: HWND, font: HFONT) -> i32 {
    unsafe {
        let w: Vec<u16> = get_text(h).encode_utf16().collect();
        let dc = GetDC(h);
        let old = SelectObject(dc, font);
        let mut size = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut size);
        SelectObject(dc, old);
        ReleaseDC(h, dc);
        size.cx
    }
}

unsafe fn set_text(h: HWND, s: &str) {
    let w = wide(s);
    unsafe { SetWindowTextW(h, w.as_ptr()) };
}
unsafe fn get_text(h: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(h);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}
unsafe fn is_checked(h: HWND) -> bool {
    unsafe { SendMessageW(h, BM_GETCHECK, 0, 0) == BST_CHECKED as LRESULT }
}

#[derive(Clone, Copy, PartialEq)]
enum LineMode {
    Clip,
    Wrap,
    Scroll,
}

impl LineMode {
    fn code(self) -> &'static str {
        match self {
            Self::Clip => "clip",
            Self::Wrap => "wrap",
            Self::Scroll => "scroll",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        match code {
            "clip" => Some(Self::Clip),
            "wrap" => Some(Self::Wrap),
            "scroll" => Some(Self::Scroll),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    fn code(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
    fn from_code(s: &str) -> Option<Theme> {
        match s {
            "system" => Some(Theme::System),
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            _ => None,
        }
    }
}

// COLORREF, 0x00BBGGRR
const DARK_BG: u32 = 0x00202020;
const DARK_FIELD: u32 = 0x002B2B2B;
const DARK_TEXT: u32 = 0x00FFFFFF;

static DARK: AtomicBool = AtomicBool::new(false);

fn is_dark_theme() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// Created once and never deleted.
fn dark_brush(field: bool) -> HBRUSH {
    static BG: OnceLock<usize> = OnceLock::new();
    static FIELD: OnceLock<usize> = OnceLock::new();
    let (cell, colour) = if field { (&FIELD, DARK_FIELD) } else { (&BG, DARK_BG) };
    *cell.get_or_init(|| unsafe { CreateSolidBrush(colour) } as usize) as HBRUSH
}

/// None leaves the message to Windows (always in the light theme).
unsafe fn dark_colors(hwnd: HWND, msg: u32, wparam: WPARAM) -> Option<LRESULT> {
    if !is_dark_theme() {
        return None;
    }
    let hdc = wparam as HDC;
    unsafe {
        match msg {
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                SetTextColor(hdc, DARK_TEXT);
                SetBkColor(hdc, DARK_BG);
                Some(dark_brush(false) as LRESULT)
            }
            WM_CTLCOLOREDIT => {
                SetTextColor(hdc, DARK_TEXT);
                SetBkColor(hdc, DARK_FIELD);
                Some(dark_brush(true) as LRESULT)
            }
            WM_ERASEBKGND => {
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                FillRect(hdc, &rc, dark_brush(false));
                Some(1)
            }
            _ => None,
        }
    }
}

fn system_is_dark() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let mut value: u32 = 1;
    let mut size = 4u32;
    let st = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut value as *mut u32).cast(), &mut size) };
    st == 0 && value == 0
}

/// Undocumented uxtheme exports (Windows 10 1809 and later); menus and scroll bars only turn dark
/// through them.
unsafe fn uxtheme_fn(ordinal: usize) -> Option<unsafe extern "system" fn() -> isize> {
    let name = wide("uxtheme.dll");
    unsafe {
        let lib = GetModuleHandleW(name.as_ptr());
        if lib.is_null() {
            return None;
        }
        GetProcAddress(lib, ordinal as *const u8)
    }
}

/// Ordinals 135 SetPreferredAppMode and 136 FlushMenuThemes.
unsafe fn set_app_mode(dark: bool) {
    unsafe {
        if let Some(f) = uxtheme_fn(135) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_mode(if dark { 2 } else { 3 }); // force dark, force light
        }
        if let Some(f) = uxtheme_fn(136) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}

/// Ordinal 133 AllowDarkModeForWindow.
unsafe fn allow_dark(hwnd: HWND, dark: bool) {
    unsafe {
        if let Some(f) = uxtheme_fn(133) {
            let allow: unsafe extern "system" fn(HWND, i32) -> i32 = std::mem::transmute(f);
            allow(hwnd, dark as i32);
        }
    }
}

unsafe fn theme_window(hwnd: HWND, dark: bool) {
    unsafe {
        allow_dark(hwnd, dark);
        let on = dark as i32;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&on as *const i32).cast(), 4);
    }
}

unsafe fn set_control_theme(h: HWND, name: Option<&str>) {
    unsafe {
        match name {
            Some(n) => {
                let w = wide(n);
                SetWindowTheme(h, w.as_ptr(), std::ptr::null());
            }
            None => {
                SetWindowTheme(h, std::ptr::null(), std::ptr::null());
            }
        }
    }
}

fn theme_is_dark(theme: Theme) -> bool {
    match theme {
        Theme::System => system_is_dark(),
        Theme::Light => false,
        Theme::Dark => true,
    }
}

unsafe fn apply_theme(hwnd: HWND, app: &mut App) {
    let on = theme_is_dark(app.theme);
    DARK.store(on, Ordering::Relaxed);
    unsafe {
        set_app_mode(on);
        theme_window(hwnd, on);
        let button = if on { Some("DarkMode_Explorer") } else { None };
        for h in app.toolbar_buttons().into_iter().chain([
            app.left_browse, app.right_browse, app.compare, app.settings, app.c_case, app.c_lead, app.c_trail, app.c_amount, app.c_blanks, app.recompare,
        ]) {
            set_control_theme(h, button);
        }
        for h in [app.left_path, app.right_path, app.changes] {
            set_control_theme(h, if on { Some("DarkMode_CFD") } else { None });
        }
        // The sunken 3D edge has no dark variant.
        for h in [app.left_path, app.right_path, app.diff] {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let ex = if on { ex & !(WS_EX_CLIENTEDGE as isize) } else { ex | WS_EX_CLIENTEDGE as isize };
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex);
        }
        let style = GetWindowLongPtrW(app.diff, GWL_STYLE);
        SetWindowLongPtrW(app.diff, GWL_STYLE, if on { style | WS_BORDER as isize } else { style & !(WS_BORDER as isize) });
        allow_dark(app.diff, on);
        set_control_theme(app.diff, button);
        let bar = (*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView)).horizontal_bar;
        allow_dark(bar, on);
        set_control_theme(bar, button);
        for h in [app.left_path, app.right_path, app.diff] {
            SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        }
        SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
    }
}
