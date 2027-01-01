// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use super::*;
use windows_sys::Win32::Graphics::Gdi::{GetSysColor, GetTextExtentExPointW, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};

pub(super) const TIMER: usize = 41;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Position {
    pub row: usize,
    byte: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Selection {
    pub side: usize,
    anchor: Position,
    pub end: Position,
}

impl Selection {
    fn bounds(self) -> (Position, Position) {
        (self.anchor.min(self.end), self.anchor.max(self.end))
    }

    pub fn active(self) -> bool {
        self.anchor != self.end
    }

    fn part(self, row: usize, len: usize) -> Option<(Range<usize>, bool)> {
        let (first, last) = self.bounds();
        if row < first.row || row > last.row || first == last { return None; }
        let start = if row == first.row { first.byte } else { 0 };
        let end = if row == last.row { last.byte } else { len };
        Some((start..end, row != last.row))
    }

    pub fn text(self, rows: &[Row]) -> Option<String> {
        let (first, last) = self.bounds();
        let range = rows.get(first.row..=last.row)?;
        if !self.active() { return None; }
        let mut result = String::new();
        let mut seen = false;
        for (offset, row) in range.iter().enumerate() {
            let Some((_, text)) = row_cell(row, self.side) else { continue };
            if seen { result.push_str("\r\n"); }
            let (part, _) = self.part(first.row + offset, text.len())?;
            result.push_str(text.get(part)?);
            seen = true;
        }
        (!result.is_empty()).then_some(result)
    }
}

fn displayed_boundaries(s: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut column = 0;
    let mut unit = 0;
    std::iter::once((0, 0)).chain(s.char_indices().map(move |(byte, ch)| {
        let advance = if ch == '\t' { 8 - column % 8 } else { 1 };
        column += advance;
        unit += if ch == '\t' { advance } else { ch.len_utf16() };
        (byte + ch.len_utf8(), unit)
    }))
}

struct LineLayout {
    x: Vec<i32>,
    runs: Vec<Range<usize>>,
}

impl LineLayout {
    unsafe fn measure(dc: HDC, units: &[u16], width: Option<i32>) -> Self {
        let mut x = vec![0; units.len() + 1];
        let mut offset = 0;
        while offset < units.len() {
            let (chunk, _) = split_gdi_text(&units[offset..]);
            let previous = x[offset];
            let widths = &mut x[offset + 1..=offset + chunk.len()];
            let mut size = SIZE::default();
            let mut fit = 0;
            unsafe { GetTextExtentExPointW(dc, chunk.as_ptr(), chunk.len() as i32, i32::MAX, &mut fit, widths.as_mut_ptr(), &mut size) };
            for end in widths { *end = end.saturating_add(previous); }
            offset += chunk.len();
        }
        let mut runs = Vec::new();
        let mut start = 0;
        while start < units.len() {
            let mut end = units.len();
            if let Some(width) = width {
                let limit = x[start].saturating_add(width.max(1));
                end = start + x[start + 1..].partition_point(|&v| v <= limit);
                if end < units.len() {
                    if end > start && (0xDC00..=0xDFFF).contains(&units[end]) { end -= 1; }
                    if end == start {
                        end += if (0xD800..=0xDBFF).contains(&units[start]) { 2 } else { 1 };
                    } else if let Some(last_break) = units[start..end].iter().rposition(|&u| u == 32 || u == 45) {
                        end = start + last_break + 1;
                    }
                }
            }
            runs.push(start..end);
            start = end;
        }
        if runs.is_empty() { runs.push(0..0); }
        Self { x, runs }
    }

    fn unit_at(&self, run: &Range<usize>, x: i32) -> usize {
        let pixel = self.x[run.start].saturating_add(x);
        let right = run.start + self.x[run.start..=run.end].partition_point(|&v| v < pixel);
        if right <= run.start { return run.start; }
        if right > run.end { return run.end; }
        if pixel - self.x[right - 1] < self.x[right] - pixel { right - 1 } else { right }
    }
}

pub(super) unsafe fn wrapped_height(dc: HDC, units: &[u16], width: i32, view: &DiffView) -> i32 {
    let layout = unsafe { LineLayout::measure(dc, units, Some(width)) };
    let padding = scale(4, view.dpi);
    (layout.runs.len() as i32).saturating_mul((view.line_h - padding).max(1)).saturating_add(padding)
}

pub(super) unsafe fn draw(dc: HDC, view: &DiffView, row: usize, side: usize, bounds: RECT, original: &str, units: &[u16]) {
    let selected = view.text_selection.filter(|s| s.side == side).and_then(|s| s.part(row, original.len()));
    let wrap = view.line_mode == LineMode::Wrap;
    if !wrap && selected.is_none() {
        unsafe { draw_unwrapped_text(dc, bounds.left - view.horizontal, &bounds, units) };
        return;
    }
    let layout = unsafe { LineLayout::measure(dc, units, wrap.then_some(bounds.right - bounds.left)) };
    let selected_units = selected.map(|(bytes, newline)| {
        let mut positions = displayed_boundaries(original);
        let start = positions.find(|&(byte, _)| byte == bytes.start).unwrap().1;
        let end = if bytes.end == bytes.start { start } else { positions.find(|&(byte, _)| byte == bytes.end).unwrap().1 };
        (start..end, newline)
    });
    let height = (view.line_h - scale(4, view.dpi)).max(1);
    let x = if wrap { bounds.left } else { bounds.left - view.horizontal };
    for (index, run) in layout.runs.iter().enumerate() {
        let top = bounds.top.saturating_add((index as i32).saturating_mul(height));
        let line = RECT { top, bottom: top.saturating_add(height).min(bounds.bottom), ..bounds };
        if line.top >= line.bottom { break; }
        unsafe { draw_unwrapped_text(dc, x, &line, &units[run.clone()]) };
        let Some((sel, newline)) = &selected_units else { continue };
        let start = sel.start.max(run.start);
        let end = sel.end.min(run.end);
        if end < start { continue; }
        let mark_break = *newline && end == units.len();
        if end == start && !mark_break { continue; }
        let left = x.saturating_add(layout.x[start] - layout.x[run.start]).max(bounds.left);
        let right = x.saturating_add(layout.x[end] - layout.x[run.start])
            .saturating_add(if mark_break { view.char_w } else { 0 }).min(bounds.right);
        if left >= right { continue; }
        let mark = RECT { left, right, ..line };
        unsafe {
            let state = SaveDC(dc);
            if state == 0 { continue; }
            IntersectClipRect(dc, mark.left, mark.top, mark.right, mark.bottom);
            FillRect(dc, &mark, GetSysColorBrush(COLOR_HIGHLIGHT));
            SetTextColor(dc, GetSysColor(COLOR_HIGHLIGHTTEXT));
            draw_unwrapped_text(dc, x, &line, &units[run.clone()]);
            RestoreDC(dc, state);
        }
    }
}

unsafe fn position(hwnd: HWND, view: &DiffView, side: usize, pane: RECT, point: POINT) -> Option<Position> {
    if pane.bottom <= pane.top { return None; }
    let y = point.y.clamp(pane.top, pane.bottom - 1) - pane.top + view.top;
    let row = view.row_at(y).min(view.content.rows.len().checked_sub(1)?);
    let entry = row_cell(&view.content.rows[row], side);
    let Some((_, text)) = entry else { return Some(Position { row, byte: 0 }); };
    if y >= view.row_y(row + 1) { return Some(Position { row, byte: text.len() }); }
    let left = pane.left + view.gutter_columns * view.char_w;
    let wrap = view.line_mode == LineMode::Wrap;
    let dc = unsafe { GetDC(hwnd) };
    let old = unsafe { SelectObject(dc, view.font) };
    let mut units = Vec::new();
    display_utf16(text, &mut units);
    let layout = unsafe { LineLayout::measure(dc, &units, wrap.then_some(pane.right - left)) };
    unsafe { SelectObject(dc, old); ReleaseDC(hwnd, dc); }
    let band = (y - view.row_y(row) - scale(2, view.dpi)).max(0) / (view.line_h - scale(4, view.dpi)).max(1);
    let Some(run) = layout.runs.get(band as usize) else { return Some(Position { row, byte: text.len() }); };
    let pixel = (point.x.clamp(pane.left, pane.right.max(pane.left)) - left)
        .saturating_add(if wrap { 0 } else { view.horizontal });
    let unit = layout.unit_at(run, pixel);
    let mut prev = (0, 0);
    for current in displayed_boundaries(text) {
        if current.1 >= unit {
            let byte = if unit - prev.1 < current.1 - unit { prev.0 } else { current.0 };
            return Some(Position { row, byte });
        }
        prev = current;
    }
    Some(Position { row, byte: text.len() })
}

pub(super) unsafe fn begin(hwnd: HWND, view: &mut DiffView, point: POINT) {
    view.text_selection = None;
    unsafe {
        if let Some((_, side)) = view_cell(hwnd, view, point) {
            let pane = view_panes(hwnd, view)[side];
            if point.x >= pane.left + view.gutter_columns * view.char_w {
                if let Some(anchor) = position(hwnd, view, side, pane, point) {
                    view.text_selection = Some(Selection { side, anchor, end: anchor });
                    SetCapture(hwnd);
                    SetTimer(hwnd, TIMER, 75, None);
                }
            }
        }
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

pub(super) unsafe fn extend(hwnd: HWND, view: &mut DiffView, point: POINT, scroll: bool) {
    let Some(selected) = view.text_selection else { return };
    unsafe {
        if GetCapture() != hwnd { return; }
        let pane = view_panes(hwnd, view)[selected.side];
        if scroll {
            if point_in_rect(point, pane) { return; }
            let step = if point.y < pane.top { -view.line_h } else if point.y >= pane.bottom { view.line_h } else { 0 };
            if step != 0 { scroll_vertical(hwnd, view, view.top.saturating_add(step)); }
            if view.line_mode == LineMode::Scroll {
                let step = if point.x < pane.left { -view.char_w } else if point.x >= pane.right { view.char_w } else { 0 };
                if step != 0 { scroll_horizontal(hwnd, view, view.horizontal.saturating_add(step)); }
            }
        }
        if let Some(end) = position(hwnd, view, selected.side, pane, point) {
            if end != selected.end {
                view.text_selection = Some(Selection { end, ..selected });
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
    }
}

pub(super) unsafe fn end(hwnd: HWND) {
    unsafe {
        KillTimer(hwnd, TIMER);
        if GetCapture() == hwnd { ReleaseCapture(); }
    }
}
