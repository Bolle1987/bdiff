// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use super::*;

pub(super) struct DiffView {
    pub(super) content: DiffRows,
    pub(super) selected: Option<usize>,
    pub(super) selected_row: Option<usize>,
    pub(super) text_selection: Option<selection::Selection>,
    pub(super) stacked: bool,
    pub(super) top: i32,
    pub(super) splitter: HWND,
    pub(super) split: [i32; 2],
    pub(super) pending_split: Option<i32>,
    pub(super) split_drag: Option<(i32, i32)>,
    pub(super) horizontal_bar: HWND,
    pub(super) horizontal: i32,
    wheel_remainder: i32,
    pub(super) gutter_columns: i32,
    horizontal_limit: i32,
    horizontal_page: i32,
    pub(super) bar_height: i32,
    longest_line: Option<[i32; 2]>,
    pub(super) line_mode: LineMode,
    wrap_width: [i32; 2],
    row_offsets: Vec<i32>,
    pub(super) dpi: i32,
    pub(super) line_h: i32,
    pub(super) char_w: i32,
    pub(super) font: HFONT,
    pub(super) brushes: [HBRUSH; 7],
    pub(super) brushes_dark: bool,
}

impl DiffView {
    pub(super) fn committed_split(&self) -> [i32; 2] {
        let mut split = self.split;
        if let Some((original, _)) = self.split_drag {
            split[usize::from(self.stacked)] = original;
        }
        split
    }

    pub(super) fn row_y(&self, row: usize) -> i32 {
        if self.row_offsets.is_empty() {
            (row.min(i32::MAX as usize) as i32).saturating_mul(self.line_h)
        } else {
            self.row_offsets[row]
        }
    }

    pub(super) fn row_at(&self, y: i32) -> usize {
        if self.row_offsets.is_empty() {
            (y / self.line_h) as usize
        } else {
            self.row_offsets.partition_point(|&offset| offset <= y) - 1
        }
    }
}

fn diff_palette(dark: bool) -> [u32; 7] {
    if dark {
        [DARK_FIELD, rgb(74, 66, 28), rgb(92, 42, 42), rgb(36, 78, 40), rgb(36, 36, 36), rgb(80, 80, 80), rgb(205, 183, 94)]
    } else {
        [rgb(255, 255, 255), rgb(255, 249, 196), rgb(255, 221, 221), rgb(215, 245, 215), rgb(244, 244, 244), rgb(200, 200, 200), rgb(132, 114, 33)]
    }
}
pub(super) const BR_BG: usize = 0;
const BR_CHANGE: usize = 1;
const BR_DEL: usize = 2;
const BR_ADD: usize = 3;
const BR_EMPTY: usize = 4;
pub(super) const BR_SEP: usize = 5;
pub(super) const BR_SELECTED: usize = 6;

unsafe fn make_brushes(dark: bool) -> [HBRUSH; 7] {
    diff_palette(dark).map(|c| unsafe { CreateSolidBrush(c) })
}

unsafe fn free_brushes(brushes: [HBRUSH; 7]) {
    for b in brushes {
        unsafe { DeleteObject(b) };
    }
}

pub(super) unsafe fn set_rows(diff: HWND, rows: DiffRows) {
    unsafe {
        let ptr = GetWindowLongPtrW(diff, GWLP_USERDATA) as *mut DiffView;
        if ptr.is_null() {
            return;
        }
        let dv = &mut *ptr;
        dv.selected = (!rows.blocks.is_empty()).then_some(0);
        dv.selected_row = None;
        dv.text_selection = None;
        selection::end(diff);
        let max_line = [0, 1].into_iter().filter_map(|side| {
            rows.rows.iter().rev().find_map(|row| row_cell(row, side).as_ref().map(|(n, _)| *n))
        }).max().unwrap_or(1);
        dv.gutter_columns = (max_line.max(1).ilog10() as i32 + 2).max(7);
        dv.content = rows;
        dv.row_offsets.clear();
        dv.wrap_width = [0; 2];
        dv.longest_line = None;
        dv.top = 0;
        dv.horizontal = 0;
        update_scroll(diff, dv);
        InvalidateRect(diff, std::ptr::null(), 1);
    }
}

const MAX_GDI_TEXT_UNITS: usize = 8192;

pub(super) fn scroll_info(mask: u32, extent: i32, page: i32, position: i32) -> SCROLLINFO {
    SCROLLINFO {
        cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
        fMask: mask,
        nMin: 0,
        nMax: (extent - 1).max(0),
        nPage: page as u32,
        nPos: position,
        nTrackPos: 0,
    }
}

pub(super) fn split_gdi_text(text: &[u16]) -> (&[u16], &[u16]) {
    let mut end = text.len().min(MAX_GDI_TEXT_UNITS);
    if text.get(end).is_some_and(|unit| (0xDC00..=0xDFFF).contains(unit)) {
        end -= 1;
    }
    text.split_at(end)
}

unsafe fn text_pixel_width(dc: HDC, text: &[u16]) -> i32 {
    let mut size = SIZE { cx: 0, cy: 0 };
    unsafe { GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size) };
    size.cx
}

pub(super) fn display_utf16(line: &str, text: &mut Vec<u16>) {
    text.clear();
    if !line.contains('\t') {
        text.extend(line.encode_utf16());
        return;
    }
    let mut column = 0;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = 8 - column % 8;
            text.resize(text.len() + spaces, b' ' as u16);
            column += spaces;
        } else {
            text.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
            column += 1;
        }
    }
}

unsafe fn measure_longest_line(diff: HWND, dv: &DiffView) -> [i32; 2] {
    unsafe {
        let dc = GetDC(diff);
        let old = SelectObject(dc, dv.font);
        let mut widths = [0; 2];
        let mut text = Vec::new();
        for (side, width) in widths.iter_mut().enumerate() {
            let mut previous = None;
            for (_, s) in dv.content.rows.iter().filter_map(|row| row_cell(row, side).as_ref()) {
                if previous == Some(s) { continue; }
                previous = Some(s);
                if s.is_ascii() && !s.contains('\t') {
                    *width = (*width).max(dv.char_w.saturating_mul(s.len().min(i32::MAX as usize) as i32));
                } else {
                    display_utf16(s, &mut text);
                    let mut rest = text.as_slice();
                    let mut line_width = 0i32;
                    while !rest.is_empty() {
                        let (part, remaining) = split_gdi_text(rest);
                        line_width = line_width.saturating_add(text_pixel_width(dc, part));
                        rest = remaining;
                    }
                    *width = (*width).max(line_width);
                }
            }
        }
        SelectObject(dc, old);
        ReleaseDC(diff, dc);
        widths
    }
}

unsafe fn layout_wrapped_rows(diff: HWND, dv: &mut DiffView, widths: [i32; 2]) {
    if dv.line_mode != LineMode::Wrap {
        if !dv.row_offsets.is_empty() {
            let row = dv.row_at(dv.top);
            dv.row_offsets.clear();
            dv.wrap_width = [0; 2];
            dv.top = dv.row_y(row);
        }
        return;
    }
    if dv.wrap_width == widths {
        return;
    }
    unsafe {
        let row_at_top = dv.row_at(dv.top);
        let dc = GetDC(diff);
        let old = SelectObject(dc, dv.font);
        dv.row_offsets.clear();
        dv.row_offsets.push(0);
        let mut y = 0i32;
        let mut text = Vec::new();
        for row in &dv.content.rows {
            let mut height = dv.line_h;
            for (side, width) in widths.into_iter().enumerate() {
                let Some((_, s)) = row_cell(row, side) else { continue };
                if !s.contains('\t') && s.is_ascii() && s.len() <= (width / dv.char_w) as usize {
                    continue;
                }
                display_utf16(s, &mut text);
                height = height.max(selection::wrapped_height(dc, &text, width, dv));
            }
            y = y.saturating_add(height);
            dv.row_offsets.push(y);
        }
        SelectObject(dc, old);
        ReleaseDC(diff, dc);
        dv.wrap_width = widths;
        dv.top = dv.row_y(row_at_top.min(dv.content.rows.len()));
    }
}

pub(super) unsafe fn update_scroll(diff: HWND, dv: &mut DiffView) {
    unsafe {
        let mut rc = std::mem::zeroed::<RECT>();
        GetClientRect(diff, &mut rc);
        let widths = panes::layout(rc, dv).text.map(|pane| (pane.right - pane.left - dv.char_w * dv.gutter_columns).max(1));
        let width = widths[0].min(widths[1]);
        layout_wrapped_rows(diff, dv, widths);
        dv.horizontal_limit = if dv.line_mode == LineMode::Scroll {
            let longest = dv.longest_line.unwrap_or_else(|| measure_longest_line(diff, dv));
            dv.longest_line = Some(longest);
            (longest[0] - widths[0]).max(longest[1] - widths[1]).max(0)
        } else {
            0
        };
        let widest = width.saturating_add(dv.horizontal_limit);
        dv.horizontal_page = width;
        dv.horizontal = dv.horizontal.min(dv.horizontal_limit);
        dv.bar_height = if dv.horizontal_limit > 0 { GetSystemMetricsForDpi(SM_CYHSCROLL, dv.dpi as u32) } else { 0 };
        let layout = panes::layout(rc, dv);
        let r = layout.divider;
        set_bounds(dv.splitter, r.left, r.top, r.right - r.left, r.bottom - r.top);
        let page = layout.page_height();
        let height = dv.row_y(dv.content.rows.len());
        dv.top = dv.top.min((height - page).max(0));
        let vertical = scroll_info(SIF_RANGE | SIF_PAGE | SIF_POS, height, page, dv.top);
        let horizontal = scroll_info(SIF_RANGE | SIF_PAGE | SIF_POS, widest, width, dv.horizontal);
        SetScrollInfo(diff, SB_VERT, &vertical, 1);
        if dv.bar_height > 0 {
            set_bounds(dv.horizontal_bar, 0, (rc.bottom - dv.bar_height).max(0), rc.right, dv.bar_height);
            SetScrollInfo(dv.horizontal_bar, SB_CTL, &horizontal, 1);
            ShowWindow(dv.horizontal_bar, SW_SHOWNA);
        } else {
            ShowWindow(dv.horizontal_bar, SW_HIDE);
        }
    }
}

pub(super) unsafe fn scroll_vertical(diff: HWND, dv: &mut DiffView, position: i32) {
    unsafe {
        let page = panes::window_layout(diff, dv).page_height();
        let height = dv.row_y(dv.content.rows.len());
        dv.top = position.clamp(0, (height - page).max(0));
        SetScrollInfo(diff, SB_VERT, &scroll_info(SIF_POS, 0, 0, dv.top), 1);
        InvalidateRect(diff, std::ptr::null(), 1);
    }
}

pub(super) unsafe fn scroll_horizontal(diff: HWND, dv: &mut DiffView, position: i32) {
    let position = position.clamp(0, dv.horizontal_limit);
    if dv.horizontal != position {
        dv.horizontal = position;
        unsafe {
            SetScrollInfo(dv.horizontal_bar, SB_CTL, &scroll_info(SIF_POS, 0, 0, position), 1);
            InvalidateRect(diff, std::ptr::null(), 1);
        }
    }
}

unsafe fn scroll_track(window: HWND, bar: i32) -> i32 {
    let mut info = scroll_info(SIF_TRACKPOS, 0, 0, 0);
    unsafe { GetScrollInfo(window, bar, &mut info) };
    info.nTrackPos
}

pub(super) unsafe fn make_comparison_hfont(face: &str, points: i32, dpi: i32) -> HFONT {
    unsafe {
        CreateFontW(-(points * dpi / 72), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0,
            CLEARTYPE_QUALITY as u32, FIXED_PITCH as u32, wide(face).as_ptr())
    }
}

unsafe fn diff_font(hwnd: HWND, dpi: i32, choice: &ComparisonFont) -> (HFONT, i32, i32) {
    unsafe {
        let mut font = make_comparison_hfont(&choice.face, choice.points, dpi);
        let hdc = GetDC(hwnd);
        let old = SelectObject(hdc, font);
        if choice.face != DEFAULT_COMPARISON_FACE {
            let mut actual = [0u16; LF_FACESIZE as usize];
            let mut metrics = TEXTMETRICW::default();
            let found = GetTextFaceW(hdc, actual.len() as i32, actual.as_mut_ptr()) != 0
                && GetTextMetricsW(hdc, &mut metrics) != 0 && metrics.tmPitchAndFamily & TMPF_FIXED_PITCH == 0;
            let face = String::from_utf16_lossy(actual.split(|&unit| unit == 0).next().unwrap_or_default());
            if !found || !face.eq_ignore_ascii_case(&choice.face) {
                let fallback = make_comparison_hfont(DEFAULT_COMPARISON_FACE, choice.points, dpi);
                SelectObject(hdc, fallback);
                DeleteObject(font);
                font = fallback;
            }
        }
        let mut sz = std::mem::zeroed();
        let probe = wide("0");
        GetTextExtentPoint32W(hdc, probe.as_ptr(), 1, &mut sz);
        SelectObject(hdc, old);
        ReleaseDC(hwnd, hdc);
        (font, sz.cx.max(1), sz.cy + scale(4, dpi))
    }
}

pub(super) unsafe fn replace_diff_font(hwnd: HWND, view: &mut DiffView, dpi: i32, choice: &ComparisonFont) {
    unsafe {
        let row = view.row_at(view.top);
        let old_font = view.font;
        let old_width = view.char_w;
        (view.font, view.char_w, view.line_h) = diff_font(hwnd, dpi, choice);
        view.horizontal = (i64::from(view.horizontal) * i64::from(view.char_w) / i64::from(old_width))
            .min(i64::from(i32::MAX)) as i32;
        view.longest_line = None;
        view.wrap_width = [0; 2];
        view.top = view.row_y(row);
        view.dpi = dpi;
        DeleteObject(old_font);
    }
}

pub(super) fn register_diff_class() {
    unsafe {
        let name = wide(DIFF_CLASS);
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(diff_view_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance(),
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: name.as_ptr(),
        };
        RegisterClassW(&wc);
    }
}

unsafe extern "system" fn diff_view_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => {
                let dpi = GetDpiForWindow(hwnd) as i32;
                let params = (*(lparam as *const CREATESTRUCTW)).lpCreateParams as *const ComparisonFont;
                let (font, char_w, line_h) = diff_font(hwnd, dpi, &*params);
                let bar = wide("SCROLLBAR");
                let horizontal_bar = CreateWindowExW(0, bar.as_ptr(), std::ptr::null(), WS_CHILD | SBS_HORZ as u32,
                    0, 0, 0, 0, hwnd, std::ptr::null_mut(), hinstance(), std::ptr::null());
                let dv = Box::new(DiffView {
                    content: DiffRows::default(),
                    selected: None,
                    selected_row: None,
                    text_selection: None,
                    stacked: false,
                    top: 0,
                    splitter: panes::create(hwnd),
                    split: [500; 2],
                    pending_split: None,
                    split_drag: None,
                    horizontal_bar,
                    horizontal: 0,
                    wheel_remainder: 0,
                    gutter_columns: 7,
                    horizontal_limit: 0,
                    horizontal_page: 0,
                    bar_height: 0,
                    longest_line: None,
                    line_mode: LineMode::Scroll,
                    wrap_width: [0; 2],
                    row_offsets: Vec::new(),
                    dpi, line_h, char_w, font,
                    brushes: make_brushes(is_dark_theme()),
                    brushes_dark: is_dark_theme(),
                });
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(dv) as isize);
                0
            }
            WM_SIZE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                if !ptr.is_null() {
                    update_scroll(hwnd, &mut *ptr);
                }
                0
            }
            WM_VSCROLL => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                if ptr.is_null() {
                    return 0;
                }
                let dv = &mut *ptr;
                let page = panes::window_layout(hwnd, dv).page_height();
                let newtop = match (wparam & 0xFFFF) as i32 {
                    SB_LINEUP => dv.top - dv.line_h,
                    SB_LINEDOWN => dv.top.saturating_add(dv.line_h),
                    SB_PAGEUP => dv.top - page,
                    SB_PAGEDOWN => dv.top.saturating_add(page),
                    SB_TOP => 0,
                    SB_BOTTOM => i32::MAX,
                    SB_THUMBTRACK | SB_THUMBPOSITION => scroll_track(hwnd, SB_VERT),
                    _ => dv.top,
                };
                scroll_vertical(hwnd, dv, newtop);
                0
            }
            WM_HSCROLL => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                if ptr.is_null() {
                    return 0;
                }
                let dv = &mut *ptr;
                let position = match (wparam & 0xFFFF) as i32 {
                    SB_LINELEFT => dv.horizontal - dv.char_w,
                    SB_LINERIGHT => dv.horizontal.saturating_add(dv.char_w),
                    SB_PAGELEFT => dv.horizontal - dv.horizontal_page,
                    SB_PAGERIGHT => dv.horizontal.saturating_add(dv.horizontal_page),
                    SB_LEFT => 0,
                    SB_RIGHT => dv.horizontal_limit,
                    SB_THUMBTRACK | SB_THUMBPOSITION => scroll_track(dv.horizontal_bar, SB_CTL),
                    _ => dv.horizontal,
                };
                scroll_horizontal(hwnd, dv, position);
                0
            }
            WM_LBUTTONDOWN => {
                SetFocus(hwnd);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                if let Some(view) = ptr.as_mut() { selection::begin(hwnd, view, mouse_point(lparam)); }
                let hit = ptr.as_ref().and_then(|view| view_cell(hwnd, view, mouse_point(lparam)));
                if let Some((row, _)) = hit {
                    SendMessageW(GetParent(hwnd), WM_APP_SELECT_ROW, row, 0);
                }
                0
            }
            WM_MOUSEMOVE | WM_LBUTTONUP => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                if let Some(view) = ptr.as_mut() { selection::extend(hwnd, view, mouse_point(lparam), false); }
                if msg == WM_LBUTTONUP { selection::end(hwnd); }
                0
            }
            WM_TIMER if wparam == selection::TIMER => {
                let mut point = POINT::default();
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                if GetCursorPos(&mut point) != 0 && ScreenToClient(hwnd, &mut point) != 0 {
                    if let Some(view) = ptr.as_mut() { selection::extend(hwnd, view, point, true); }
                }
                0
            }
            WM_CAPTURECHANGED => { KillTimer(hwnd, selection::TIMER); 0 }
            WM_LBUTTONDBLCLK => {
                SendMessageW(GetParent(hwnd), WM_APP_EDIT_ROW, 0, lparam);
                0
            }
            WM_MOUSEWHEEL => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                if ptr.is_null() {
                    return 0;
                }
                let dv = &mut *ptr;
                let delta = ((wparam >> 16) & 0xFFFF) as i16 as i32;
                dv.wheel_remainder += delta;
                let ticks = dv.wheel_remainder / 120;
                dv.wheel_remainder %= 120;
                if ticks == 0 { return 0; }
                let mut lines = 3u32;
                SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&mut lines as *mut u32).cast(), 0);
                let page = panes::window_layout(hwnd, dv).page_height();
                let distance = if lines == u32::MAX { page } else {
                    dv.line_h.saturating_mul(lines.min(i32::MAX as u32) as i32).min(page)
                };
                let step = ticks.saturating_mul(distance);
                scroll_vertical(hwnd, dv, dv.top.saturating_sub(step));
                0
            }
            WM_PAINT => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !ptr.is_null() {
                    let dv = &mut *ptr;
                    if dv.brushes_dark != is_dark_theme() {
                        free_brushes(dv.brushes);
                        dv.brushes = make_brushes(is_dark_theme());
                        dv.brushes_dark = is_dark_theme();
                    }
                    paint_diff_view(hwnd, hdc, dv);
                }
                EndPaint(hwnd, &ps);
                0
            }
            WM_DESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DiffView;
                if !ptr.is_null() {
                    let dv = Box::from_raw(ptr);
                    free_brushes(dv.brushes);
                    DeleteObject(dv.font as *mut c_void);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

pub(super) unsafe fn view_panes(hwnd: HWND, view: &DiffView) -> [RECT; 2] {
    unsafe { panes::window_layout(hwnd, view).text }
}

unsafe fn paint_diff_view(hwnd: HWND, hdc: HDC, dv: &DiffView) {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        rc.bottom = (rc.bottom - dv.bar_height).max(0);
        FillRect(hdc, &rc, dv.brushes[BR_BG]);
        SelectObject(hdc, dv.font as *mut c_void);
        SetBkMode(hdc, TRANSPARENT as i32);

        let layout = panes::window_layout(hwnd, dv);
        panes::headers(hwnd, hdc, dv, layout.headers);
        let panes = layout.text;
        let gutter = dv.char_w * dv.gutter_columns;
        let first = dv.row_at(dv.top);
        let selection = dv.selected.map(|index| &dv.content.blocks[index]);
        for (side, pane) in panes.into_iter().enumerate() {
            let height = pane.bottom - pane.top;
            let last = (dv.row_at(dv.top.saturating_add(height)) + 1).min(dv.content.rows.len());
            let state = SaveDC(hdc);
            if state == 0 {
                continue;
            }
            IntersectClipRect(hdc, pane.left, pane.top, pane.right, pane.bottom);
            for i in first..last {
                let bounds = RECT {
                    top: pane.top + dv.row_y(i) - dv.top,
                    bottom: pane.top + dv.row_y(i + 1) - dv.top,
                    ..pane
                };
                draw_half(hdc, dv, bounds, i, side, gutter);
            }
            if let Some(block) = selection.filter(|_| dv.stacked) {
                frame_block(hdc, dv, block, pane, first, last);
            }
            RestoreDC(hdc, state);
        }
        if let Some(block) = selection.filter(|_| !dv.stacked) {
            let last = (dv.row_at(dv.top.saturating_add(rc.bottom)) + 1).min(dv.content.rows.len());
            let text_area = RECT { top: panes[0].top, ..rc };
            let state = SaveDC(hdc);
            IntersectClipRect(hdc, text_area.left, text_area.top, text_area.right, text_area.bottom);
            frame_block(hdc, dv, block, text_area, first, last);
            RestoreDC(hdc, state);
        }
    }
}

unsafe fn frame_block(hdc: HDC, dv: &DiffView, block: &Range<usize>, pane: RECT, first: usize, last: usize) {
    if block.start < last && first < block.end {
        let bounds = RECT {
            top: pane.top + dv.row_y(block.start) - dv.top,
            bottom: (pane.top + dv.row_y(block.end) - dv.top).min(pane.bottom + 1),
            ..pane
        };
        unsafe { FrameRect(hdc, &bounds, dv.brushes[BR_SELECTED]) };
    }
}

unsafe fn draw_half(hdc: HDC, dv: &DiffView, rect: RECT, row: usize, side: usize, gutter: i32) {
    let cell = row_cell(&dv.content.rows[row], side);
    let tag = dv.content.rows[row].tag;
    unsafe {
        let bg = match tag {
            Tag::Equal => BR_BG,
            Tag::Change => BR_CHANGE,
            Tag::Left if cell.is_some() => BR_DEL,
            Tag::Right if cell.is_some() => BR_ADD,
            Tag::Left | Tag::Right => BR_EMPTY,
        };
        FillRect(hdc, &rect, dv.brushes[bg]);
        if let Some((num, text)) = cell {
            let (num_color, text_color) = if dv.brushes_dark { (rgb(180, 180, 180), rgb(230, 230, 230)) } else { (rgb(102, 102, 102), rgb(20, 20, 20)) };
            SetTextColor(hdc, num_color);
            let ns = num.to_string();
            let nw = wide(&ns);
            let num_x = rect.left + gutter - (ns.len() as i32 + 1) * dv.char_w;
            let y = rect.top + scale(2, dv.dpi);
            let clip_num = RECT { right: (rect.left + gutter).min(rect.right), ..rect };
            ExtTextOutW(hdc, num_x, y, ETO_CLIPPED, &clip_num, nw.as_ptr(), (nw.len() - 1) as u32, std::ptr::null());
            let left = rect.left + gutter;
            if left >= rect.right {
                return;
            }
            SetTextColor(hdc, text_color);
            let mut units = Vec::new();
            display_utf16(text, &mut units);
            let bounds = RECT { left, top: y, ..rect };
            selection::draw(hdc, dv, row, side, bounds, text, &units);
        }
    }
}

pub(super) unsafe fn draw_unwrapped_text(dc: HDC, mut x: i32, bounds: &RECT, mut text: &[u16]) {
    unsafe {
        while !text.is_empty() && x < bounds.right {
            let (part, rest) = split_gdi_text(text);
            let end = if rest.is_empty() { bounds.right } else { x.saturating_add(text_pixel_width(dc, part)) };
            if end > bounds.left {
                ExtTextOutW(dc, x, bounds.top, ETO_CLIPPED, bounds, part.as_ptr(), part.len() as u32, std::ptr::null());
            }
            x = end;
            text = rest;
        }
    }
}
