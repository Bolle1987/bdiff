// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use super::*;
use windows_sys::Win32::Graphics::Gdi::DT_END_ELLIPSIS;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, VK_TAB};

const CLASS: &str = "BdiffSplitter";
pub(super) const KEYS: [&str; 2] = ["split_side", "split_stacked"];

pub(super) struct Layout {
    pub text: [RECT; 2],
    pub headers: [RECT; 2],
    pub divider: RECT,
}

impl Layout {
    pub fn page_height(&self) -> i32 {
        self.text.iter().map(|r| r.bottom - r.top).min().unwrap_or(0).max(1)
    }
}

pub(super) fn layout(mut area: RECT, view: &DiffView) -> Layout {
    area.bottom = (area.bottom - view.bar_height).max(area.top);
    let extent = if view.stacked { area.bottom - area.top } else { area.right - area.left };
    let handle = scale(5, view.dpi).clamp(0, extent.max(0));
    let available = extent - handle;
    let split = (i64::from(available) * i64::from(view.split[view.stacked as usize]) / 1000) as i32;
    let mut sections = [area; 2];
    let mut divider = area;
    if view.stacked {
        sections[0].bottom = area.top + split;
        sections[1].top = sections[0].bottom + handle;
        divider.top = sections[0].bottom;
        divider.bottom = sections[1].top;
    } else {
        sections[0].right = area.left + split;
        sections[1].left = sections[0].right + handle;
        divider.left = sections[0].right;
        divider.right = sections[1].left;
    }
    let height = if view.content.paths.iter().any(|p| !p.as_os_str().is_empty()) { scale(24, view.dpi) } else { 0 };
    let headers = sections.map(|r| RECT { bottom: (r.top + height).min(r.bottom), ..r });
    let text = [0, 1].map(|i| RECT { top: headers[i].bottom, ..sections[i] });
    Layout { text, headers, divider }
}

pub(super) unsafe fn window_layout(hwnd: HWND, view: &DiffView) -> Layout {
    let mut area = RECT::default();
    unsafe { GetClientRect(hwnd, &mut area); }
    layout(area, view)
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub(super) unsafe fn headers(hwnd: HWND, dc: HDC, view: &DiffView, boxes: [RECT; 2]) {
    unsafe {
        let app = GetWindowLongPtrW(GetParent(hwnd), GWLP_USERDATA) as *const App;
        let Some(app) = app.as_ref() else { return };
        let font = SelectObject(dc, app.font);
        let brush = if view.brushes_dark { dark_brush(false) } else { GetSysColorBrush(COLOR_BTNFACE as i32) };
        SetTextColor(dc, if view.brushes_dark { rgb(230, 230, 230) } else { rgb(20, 20, 20) });
        for (side, mut r) in boxes.into_iter().enumerate() {
            if r.bottom <= r.top { continue; }
            FillRect(dc, &r, brush);
            FillRect(dc, &RECT { top: r.bottom - 1, ..r }, view.brushes[BR_SEP]);
            let text = wide(&file_name(&view.content.paths[side]));
            r.left += scale(7, view.dpi);
            r.right -= scale(4, view.dpi);
            DrawTextW(dc, text.as_ptr(), (text.len() - 1) as i32, &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
        }
        SelectObject(dc, font);
    }
}

pub(super) unsafe fn create(parent: HWND) -> HWND {
    let class = wide(CLASS);
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinstance(), lpszClassName: class.as_ptr(), ..Default::default() };
        RegisterClassW(&wc);
        CreateWindowExW(0, class.as_ptr(), std::ptr::null(), WS_CHILD | WS_VISIBLE,
            0, 0, 0, 0, parent, std::ptr::null_mut(), hinstance(), std::ptr::null())
    }
}

pub(super) unsafe fn tab_key(owner: HWND, msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || msg.wParam != VK_TAB as usize { return false; }
    unsafe {
        let Some(app) = (GetWindowLongPtrW(owner, GWLP_USERDATA) as *const App).as_ref() else { return false };
        if IsWindowVisible(app.diff) == 0 { return false; }
        let Some(view) = (GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView).as_ref() else { return false };
        let backwards = GetKeyState(VK_SHIFT as i32) < 0;
        let next = GetNextDlgTabItem(owner, app.diff, 0);
        let dest = if msg.hwnd == view.splitter {
            if backwards { app.diff } else { next }
        } else if (msg.hwnd == app.diff && !backwards) || (msg.hwnd == next && backwards) {
            view.splitter
        } else {
            return false;
        };
        if dest.is_null() { return false; }
        SetFocus(dest);
        true
    }
}

unsafe fn apply(diff: HWND, view: &mut DiffView, value: i32) {
    let axis = usize::from(view.stacked);
    let value = value.clamp(100, 900);
    if value != view.split[axis] {
        view.split[axis] = value;
        unsafe {
            update_scroll(diff, view);
            InvalidateRect(diff, std::ptr::null(), 1);
        }
    }
}

unsafe fn save(diff: HWND, view: &mut DiffView, previous: i32) {
    let axis = usize::from(view.stacked);
    if previous == view.split[axis] { return; }
    unsafe {
        let owner = GetParent(diff);
        let app = &*(GetWindowLongPtrW(owner, GWLP_USERDATA) as *const App);
        if !persist_option(owner, app, &[KEYS[axis]]) { apply(diff, view, previous); }
    }
}

const SPLIT_TIMER: usize = 1;

unsafe fn flush_split(hwnd: HWND, diff: HWND, view: &mut DiffView) {
    unsafe {
        KillTimer(hwnd, SPLIT_TIMER);
        if let Some(value) = view.pending_split.take() { apply(diff, view, value); }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let diff = GetParent(hwnd);
        let Some(view) = (GetWindowLongPtrW(diff, GWLP_USERDATA) as *mut DiffView).as_mut() else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        let axis = usize::from(view.stacked);
        match msg {
            WM_GETDLGCODE => DLGC_WANTARROWS as LRESULT,
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(std::ptr::null_mut(), if view.stacked { IDC_SIZENS } else { IDC_SIZEWE }));
                1
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                InvalidateRect(hwnd, std::ptr::null(), 1);
                0
            }
            WM_LBUTTONDOWN => {
                SetFocus(hwnd);
                let p = mouse_point(lparam);
                view.split_drag = Some((view.split[axis], if view.stacked { p.y } else { p.x }));
                SetCapture(hwnd);
                0
            }
            WM_MOUSEMOVE if GetCapture() == hwnd => {
                if let Some((_, offset)) = view.split_drag {
                    let mut p = mouse_point(lparam);
                    ClientToScreen(hwnd, &mut p);
                    ScreenToClient(diff, &mut p);
                    let mut r = RECT::default();
                    GetClientRect(diff, &mut r);
                    let extent = if view.stacked { r.bottom - view.bar_height } else { r.right };
                    let available = (extent - scale(5, view.dpi)).max(1);
                    let position = if view.stacked { p.y } else { p.x };
                    let value = ((i64::from(position - offset) * 1000) / i64::from(available)) as i32;
                    if view.line_mode == LineMode::Wrap && !view.stacked {
                        if view.pending_split.replace(value).is_none() && SetTimer(hwnd, SPLIT_TIMER, 60, None) == 0 {
                            flush_split(hwnd, diff, view);
                        }
                    } else {
                        apply(diff, view, value);
                    }
                }
                0
            }
            WM_LBUTTONUP if GetCapture() == hwnd => {
                flush_split(hwnd, diff, view);
                let drag = view.split_drag.take();
                ReleaseCapture();
                if let Some((previous, _)) = drag { save(diff, view, previous); }
                0
            }
            WM_TIMER if wparam == SPLIT_TIMER => {
                flush_split(hwnd, diff, view);
                0
            }
            WM_CAPTURECHANGED => {
                KillTimer(hwnd, SPLIT_TIMER);
                view.pending_split = None;
                if let Some((previous, _)) = view.split_drag.take() { apply(diff, view, previous); }
                0
            }
            WM_KEYDOWN => {
                let (less, more) = if view.stacked { (VK_UP, VK_DOWN) } else { (VK_LEFT, VK_RIGHT) };
                let previous = view.split[axis];
                match wparam as u16 {
                    key if key == less => apply(diff, view, previous - 20),
                    key if key == more => apply(diff, view, previous + 20),
                    _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
                }
                save(diff, view, previous);
                0
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT::default();
                GetClientRect(hwnd, &mut r);
                FillRect(dc, &r, view.brushes[BR_BG]);
                if GetFocus() == hwnd {
                    FillRect(dc, &r, view.brushes[BR_SELECTED]);
                } else {
                    if view.stacked { r.top = r.bottom / 2; r.bottom = r.top + 1; }
                    else { r.left = r.right / 2; r.right = r.left + 1; }
                    FillRect(dc, &r, view.brushes[BR_SEP]);
                }
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
