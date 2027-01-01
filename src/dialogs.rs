// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use super::*;

const SS_NOPREFIX: u32 = 0x80;

pub(super) unsafe fn show_editor_menu(hwnd: HWND, app: &App) {
    unsafe {
        if app.cancel.is_some() || !matches!(app.last, Some(Status::Diffs(_))) {
            return;
        }
        let dv = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
        let Some(block) = dv.selected else { return };
        let targets = dv.content.first_lines(block);
        let paths = dv.content.paths.clone();
        let tx = app.lang.text();
        let mut anchor = std::mem::zeroed();
        GetWindowRect(app.open_editor, &mut anchor);
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (side, id) in [ID_EDITOR_LEFT, ID_EDITOR_RIGHT].into_iter().enumerate() {
            let mut label = tx.editor_files[side].to_string();
            let flags = if let Some(line) = targets[side] {
                label.push('\t');
                label.push_str(&tx.editor_line.replace("{n}", &line.to_string()));
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            AppendMenuW(menu, flags, id as usize, wide(&label).as_ptr());
        }

        let hook = SetWindowsHookExW(WH_MSGFILTER, Some(editor_menu_keys), std::ptr::null_mut(), GetWindowThreadProcessId(hwnd, std::ptr::null_mut()));
        PostMessageW(hwnd, WM_KEYDOWN, VK_DOWN as WPARAM, 1);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN, anchor.left, anchor.bottom, 0, hwnd, std::ptr::null());
        if !hook.is_null() {
            UnhookWindowsHookEx(hook);
        }
        DestroyMenu(menu);

        let side = match cmd {
            ID_EDITOR_LEFT => 0,
            ID_EDITOR_RIGHT => 1,
            _ => return,
        };
        let Some(line) = targets[side] else { return };
        open_editor_at(hwnd, app, &paths[side], line);
    }
}

pub(super) unsafe fn open_selected_side(hwnd: HWND, app: &App, side: usize) {
    if app.cancel.is_some() || !matches!(app.last, Some(Status::Diffs(_))) {
        return;
    }
    unsafe {
        let dv = &*(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView);
        let Some(line) = dv.selected.and_then(|block| dv.content.first_lines(block)[side]) else { return };
        let path = dv.content.paths[side].clone();
        open_editor_at(hwnd, app, &path, line);
    }
}

pub(super) unsafe fn open_editor_at(hwnd: HWND, app: &App, file: &Path, line: usize) {
    let tx = app.lang.text();
    unsafe {
        let Some(program) = editor::resolve(app.editor_path.as_deref()) else {
            show_error(hwnd, app, tx.editor_missing.to_string());
            return;
        };
        if let Err(error) = editor::open(&program, file, line) {
            show_error(hwnd, app, tx.editor_failed.replace("{e}", &error_reason(&error, tx)));
        }
    }
}

unsafe fn set_editor_path(hwnd: HWND, app: &mut App, path: Option<PathBuf>) {
    let previous = std::mem::replace(&mut app.editor_path, path);
    unsafe {
        if let Err(error) = save_config(app, &["editor_path"]) {
            app.editor_path = previous;
            let tx = app.lang.text();
            show_error(hwnd, app, tx.editor_save_failed.replace("{e}", &error_reason(&error, tx)));
        }
    }
}

unsafe fn show_comparison_font(hwnd: HWND, app: &mut App) {
    let tx = app.lang.text();
    let picker = FontPicker {
        initial: &app.comparison_font,
        text: &tx.comparison_font,
        result: Cell::new(None),
    };
    let extras = ModalExtras { font_picker: Some(&picker), ..ModalExtras::default() };
    unsafe {
        modal(hwnd, app.dpi, app.font, picker.text.title, &[], &extras,
            &[(IDOK, "OK"), (IDCANCEL, tx.cancel)], IDOK, &mut |_| true);
        let Some(choice) = picker.result.take() else { return };
        if choice == app.comparison_font {
            return;
        }
        let old = std::mem::replace(&mut app.comparison_font, choice);
        if save_config(app, &["comparison_font"]).is_err() {
            app.comparison_font = old;
            show_error(hwnd, app, tx.comparison_font.save_failed.to_string());
            return;
        }
        let dv = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
        replace_diff_font(app.diff, dv, app.dpi, &app.comparison_font);
        update_scroll(app.diff, dv);
        InvalidateRect(app.diff, std::ptr::null(), 1);
    }
}

pub(super) unsafe fn show_settings(hwnd: HWND, app: &mut App) {
    let tx = app.lang.text();
    let location = wide(tx.menu_location);
    let language = wide(tx.menu_language);
    let german = wide("Deutsch");
    let english = wide("English");
    let theme_label = wide(tx.menu_theme);
    let theme_names = [wide(tx.theme_system), wide(tx.theme_light), wide(tx.theme_dark)];
    let about = wide(tx.menu_about);
    let themes_ids = [(Theme::System, ID_MENU_SYSTEM), (Theme::Light, ID_MENU_LIGHT), (Theme::Dark, ID_MENU_DARK)];
    let line_modes = [(LineMode::Clip, ID_MENU_CLIP), (LineMode::Wrap, ID_MENU_WRAP), (LineMode::Scroll, ID_MENU_SCROLL)];
    unsafe {
        let menu = CreatePopupMenu();
        let langs = CreatePopupMenu();
        let themes = CreatePopupMenu();
        let lines = CreatePopupMenu();
        let editors = CreatePopupMenu();
        AppendMenuW(langs, MF_STRING, ID_MENU_DE as usize, german.as_ptr());
        AppendMenuW(langs, MF_STRING, ID_MENU_EN as usize, english.as_ptr());
        CheckMenuRadioItem(langs, ID_MENU_DE as u32, ID_MENU_EN as u32, if app.lang == Lang::De { ID_MENU_DE } else { ID_MENU_EN } as u32, MF_BYCOMMAND);
        for ((_, id), name) in themes_ids.iter().zip(&theme_names) {
            AppendMenuW(themes, MF_STRING, *id as usize, name.as_ptr());
        }
        let theme_id = themes_ids.iter().find(|(theme, _)| *theme == app.theme).map_or(ID_MENU_SYSTEM, |(_, id)| *id);
        CheckMenuRadioItem(themes, ID_MENU_SYSTEM as u32, ID_MENU_DARK as u32, theme_id as u32, MF_BYCOMMAND);
        for ((_, id), name) in line_modes.iter().zip(tx.line_modes) {
            AppendMenuW(lines, MF_STRING, *id as usize, wide(name).as_ptr());
        }
        let mode_id = line_modes.iter().find(|(mode, _)| *mode == app.line_mode).unwrap().1;
        CheckMenuRadioItem(lines, ID_MENU_CLIP as u32, ID_MENU_SCROLL as u32, mode_id as u32, MF_BYCOMMAND);
        AppendMenuW(editors, MF_STRING, ID_EDITOR_AUTO as usize, wide(tx.editor_auto).as_ptr());
        AppendMenuW(editors, MF_STRING, ID_EDITOR_PICK as usize, wide(tx.editor_pick).as_ptr());
        if editor::resolve(app.editor_path.as_deref()).is_some() {
            let selected = if app.editor_path.is_some() { ID_EDITOR_PICK } else { ID_EDITOR_AUTO };
            CheckMenuRadioItem(editors, ID_EDITOR_AUTO as u32, ID_EDITOR_PICK as u32, selected as u32, MF_BYCOMMAND);
        }
        AppendMenuW(menu, MF_STRING, ID_MENU_FONT as usize, wide(tx.comparison_font.menu).as_ptr());
        AppendMenuW(menu, MF_POPUP, lines as usize, wide(tx.long_lines).as_ptr());
        AppendMenuW(menu, MF_POPUP, editors as usize, wide(tx.editor_settings).as_ptr());
        AppendMenuW(menu, MF_STRING, ID_MENU_LOCATION as usize, location.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_POPUP, themes as usize, theme_label.as_ptr());
        AppendMenuW(menu, MF_POPUP, langs as usize, language.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, ID_MENU_SHORTCUTS as usize, wide(tx.shortcuts.menu).as_ptr());
        let updates = update_texts(app);
        AppendMenuW(menu, MF_STRING | if app.updates.automatic { MF_CHECKED } else { MF_UNCHECKED }, ID_MENU_UPDATE_AUTO as usize, wide(updates.automatic).as_ptr());
        AppendMenuW(menu, MF_STRING, ID_MENU_UPDATE as usize, wide(updates.check).as_ptr());
        AppendMenuW(menu, MF_STRING, ID_MENU_ABOUT as usize, about.as_ptr());

        let mut rc: RECT = std::mem::zeroed();
        GetWindowRect(app.settings, &mut rc);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_TOPALIGN, rc.right, rc.bottom, 0, hwnd, std::ptr::null());
        DestroyMenu(menu);

        match cmd {
            ID_MENU_LOCATION => show_location(hwnd, app),
            ID_MENU_SHORTCUTS => show_shortcuts(hwnd, app),
            ID_MENU_FONT => show_comparison_font(hwnd, app),
            ID_MENU_UPDATE_AUTO => {
                app.updates.automatic = !app.updates.automatic;
                if !persist_option(hwnd, app, &["update_auto"]) {
                    app.updates.automatic = !app.updates.automatic;
                    return;
                }
                check_if_due(hwnd, app);
            }
            ID_MENU_UPDATE => check_now(hwnd, app),
            ID_MENU_ABOUT => show_about(hwnd, app),
            ID_EDITOR_AUTO => set_editor_path(hwnd, app, None),
            ID_EDITOR_PICK => {
                if let Some(path) = pick_file(hwnd, app, tx.editor_pick_title, Some(editor::EXE)).map(PathBuf::from) {
                    if editor::is_available(&path) {
                        set_editor_path(hwnd, app, Some(path));
                    } else {
                        show_error(hwnd, app, tx.editor_invalid.to_string());
                    }
                }
            }
            ID_MENU_DE | ID_MENU_EN => {
                let previous = app.lang;
                app.lang = if cmd == ID_MENU_DE { Lang::De } else { Lang::En };
                if !persist_option(hwnd, app, &["lang"]) {
                    app.lang = previous;
                    return;
                }
                apply_texts(app);
                let mut client = RECT::default();
                GetClientRect(hwnd, &mut client);
                if !app.expanded && client.right < ComparisonBar::measure(app).compact_width() {
                    resize_main(hwnd, app);
                }
                relayout(hwnd, app);
            }
            ID_MENU_SYSTEM | ID_MENU_LIGHT | ID_MENU_DARK => {
                let previous = app.theme;
                app.theme = match cmd {
                    ID_MENU_SYSTEM => Theme::System,
                    ID_MENU_LIGHT => Theme::Light,
                    _ => Theme::Dark,
                };
                if !persist_option(hwnd, app, &["theme"]) {
                    app.theme = previous;
                    return;
                }
                apply_theme(hwnd, app);
            }
            ID_MENU_CLIP | ID_MENU_WRAP | ID_MENU_SCROLL => {
                let previous = app.line_mode;
                app.line_mode = line_modes.iter().find(|(_, id)| *id == cmd).unwrap().0;
                if !persist_option(hwnd, app, &["long_lines"]) {
                    app.line_mode = previous;
                    return;
                }
                let dv = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
                dv.line_mode = app.line_mode;
                update_scroll(app.diff, dv);
                InvalidateRect(app.diff, std::ptr::null(), 1);
            }
            _ => {}
        }
    }
}

unsafe fn show_shortcuts(hwnd: HWND, app: &App) {
    let tx = app.lang.text();
    let shortcuts = &tx.shortcuts;
    let [start, end, page_up, page_down] = shortcuts.scroll_keys;
    let keys: [&[&str]; 16] = [
        &[],
        &["W", "↑", shortcuts.shift_space],
        &["S", "↓", shortcuts.space],
        &["A", "←"],
        &["D", "→"],
        &[start, end],
        &[page_up, page_down],
        &["Q"],
        &["E"],
        &["R"],
        &["F"],
        &[shortcuts.copy_keys],
        &["Tab"],
        &[],
        &["W", "S"],
        &[shortcuts.space, "Enter"],
    ];
    let rows: Vec<String> = std::iter::once(shortcuts.comparison_heading)
        .chain(shortcuts.comparison_actions)
        .chain(std::iter::once(shortcuts.editor_heading))
        .chain(shortcuts.editor_actions)
        .map(str::to_owned)
        .collect();
    let extras = ModalExtras { shortcut_keys: &keys, ..ModalExtras::default() };
    unsafe {
        modal(hwnd, app.dpi, app.font, shortcuts.title, &rows, &extras, &[(IDCANCEL, tx.loc_close)], IDCANCEL, &mut |_| true);
    }
}

unsafe fn show_about(hwnd: HWND, app: &App) {
    let tx = app.lang.text();
    let version = env!("CARGO_PKG_VERSION");
    let version = version.strip_suffix(".0").unwrap_or(version);
    let rows = [format!("{APP_NAME} {version}"), tx.about_text.to_string(), String::new(), "\u{a9} 2027 ".to_string(), "\u{2615} ".to_string()];
    let links = [(2, tx.about_source, "https://github.com/Bolle1987/bdiff/releases"), (3, "Bolle", "https://github.com/Bolle1987"), (4, tx.about_donate, tx.donate_url)];
    unsafe {
        modal(hwnd, app.dpi, app.font, tx.menu_about, &rows, &ModalExtras { card: true, links: &links, link_text: Some(tx), ..ModalExtras::default() }, &[(IDCANCEL, tx.loc_close)], IDCANCEL, &mut |_| true);
    }
}

pub(super) unsafe fn show_error(hwnd: HWND, app: &App, text: String) {
    let tx = app.lang.text();
    unsafe {
        modal(hwnd, app.dpi, app.font, APP_NAME, &[text], &ModalExtras::default(), &[(IDCANCEL, tx.loc_close)], IDCANCEL, &mut |_| true);
    }
}

const FONT_POINTS: std::ops::RangeInclusive<i32> = 8..=36;
pub(super) const DEFAULT_COMPARISON_FACE: &str = "Consolas";

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ComparisonFont {
    pub(super) face: String,
    pub(super) points: i32,
}

impl Default for ComparisonFont {
    fn default() -> Self {
        Self { face: DEFAULT_COMPARISON_FACE.to_string(), points: 11 }
    }
}

impl ComparisonFont {
    pub(super) fn from_config(value: &str) -> Option<Self> {
        let (points, face) = value.split_once(':')?;
        let points = points.parse().ok()?;
        if FONT_POINTS.contains(&points) && is_font_face(face) {
            Some(Self { face: face.to_string(), points })
        } else {
            None
        }
    }
}

fn is_font_face(face: &str) -> bool {
    !face.is_empty() && face == face.trim() && !face.starts_with('@')
        && !face.chars().any(char::is_control) && face.encode_utf16().count() < LF_FACESIZE as usize
}

unsafe extern "system" fn collect_fixed_font(font: *const LOGFONTW, metrics: *const TEXTMETRICW, _: u32, data: LPARAM) -> i32 {
    unsafe {
        let pitch = (*metrics).tmPitchAndFamily;
        if pitch & (TMPF_FIXED_PITCH | TMPF_VECTOR) == TMPF_VECTOR && (*font).lfCharSet != SYMBOL_CHARSET {
            let name = &(*font).lfFaceName;
            let Some(len) = name.iter().position(|&unit| unit == 0) else {
                return 1;
            };
            let face = String::from_utf16(&name[..len]).unwrap_or_default();
            if is_font_face(&face) {
                (*(data as *mut Vec<String>)).push(face);
            }
        }
    }
    1
}

unsafe fn fixed_font_faces(hwnd: HWND) -> Vec<String> {
    unsafe {
        let mut faces = Vec::new();
        let filter = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
        let dc = GetDC(hwnd);
        EnumFontFamiliesExW(dc, &filter, Some(collect_fixed_font), &mut faces as *mut Vec<String> as LPARAM, 0);
        ReleaseDC(hwnd, dc);
        if faces.is_empty() {
            faces.push(DEFAULT_COMPARISON_FACE.to_string());
        }
        faces.sort_by_cached_key(|face| face.to_lowercase());
        faces.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        faces
    }
}

pub(super) struct FontPicker<'a> {
    initial: &'a ComparisonFont,
    text: &'a FontText,
    result: Cell<Option<ComparisonFont>>,
}

struct FontFields {
    face: HWND,
    size: HWND,
    preview: HWND,
    preview_font: HFONT,
    dpi: i32,
}

impl FontFields {
    unsafe fn create(dlg: HWND, picker: &FontPicker, font: HFONT, dpi: i32, x: i32, y: i32, width: i32, selected: Option<ComparisonFont>) -> Self {
        unsafe {
            let initial = selected.as_ref().unwrap_or(picker.initial);
            let label_w = scale(68, dpi);
            let field_w = width - label_w;
            let row = scale(31, dpi);
            let height = scale(22, dpi);
            let combo = |label, id, top, width| {
                let caption = create_control(dlg, "STATIC", label, SS_CENTERIMAGE, 0, 0, font);
                set_bounds(caption, x, top, label_w, height);
                let field = create_control(dlg, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, 0, id, font);
                set_bounds(field, x + label_w, top, width, scale(175, dpi));
                if is_dark_theme() {
                    set_control_theme(field, Some("DarkMode_CFD"));
                }
                field
            };
            let face = combo(picker.text.face, ID_FONT_FACE, y, field_w);
            let size = combo(picker.text.size, ID_FONT_SIZE, y + row, scale(85, dpi));
            let faces = fixed_font_faces(dlg);
            let initial_face = faces.iter().position(|name| name.eq_ignore_ascii_case(&initial.face))
                .or_else(|| faces.iter().position(|name| name == DEFAULT_COMPARISON_FACE))
                .unwrap_or(0);
            for name in &faces {
                SendMessageW(face, CB_ADDSTRING, 0, wide(name).as_ptr() as LPARAM);
            }
            SendMessageW(face, CB_SETCURSEL, initial_face, 0);
            for points in FONT_POINTS {
                SendMessageW(size, CB_ADDSTRING, 0, wide(&format!("{points} pt")).as_ptr() as LPARAM);
            }
            SendMessageW(size, CB_SETCURSEL, (initial.points - FONT_POINTS.start()) as WPARAM, 0);
            let preview = create_control(dlg, "STATIC", "Aa Äö ß €", WS_BORDER | SS_CENTER | SS_CENTERIMAGE | SS_ENDELLIPSIS, 0, 0, font);
            set_bounds(preview, x, y + 2 * row, width, scale(65, dpi));
            let mut fields = Self { face, size, preview, preview_font: std::ptr::null_mut(), dpi };
            fields.update_preview();
            fields
        }
    }

    unsafe fn selection(&self) -> Option<ComparisonFont> {
        unsafe {
            let index = SendMessageW(self.size, CB_GETCURSEL, 0, 0);
            let points = i32::try_from(index).ok()?.checked_add(*FONT_POINTS.start())?;
            let face = get_text(self.face);
            (FONT_POINTS.contains(&points) && is_font_face(&face)).then_some(ComparisonFont { face, points })
        }
    }

    unsafe fn update_preview(&mut self) {
        unsafe {
            let Some(choice) = self.selection() else { return };
            let font = make_comparison_hfont(&choice.face, choice.points, self.dpi);
            SendMessageW(self.preview, WM_SETFONT, font as WPARAM, 1);
            let old = std::mem::replace(&mut self.preview_font, font);
            if !old.is_null() {
                DeleteObject(old);
            }
        }
    }
}

impl Drop for FontFields {
    fn drop(&mut self) {
        if !self.preview_font.is_null() {
            unsafe { DeleteObject(self.preview_font) };
        }
    }
}

#[derive(Default)]
pub(super) struct ModalExtras<'a> {
    pub(super) card: bool,
    pub(super) warning: Option<&'a str>,
    pub(super) links: &'a [(usize, &'a str, &'a str)],
    pub(super) link_text: Option<&'static Text>,
    pub(super) shortcut_keys: &'a [&'a [&'a str]],
    pub(super) font_picker: Option<&'a FontPicker<'a>>,
    pub(super) wait: Option<&'a release_ui::Check>,
}

struct Modal<'a> {
    rows: &'a [String],
    extras: &'a ModalExtras<'a>,
    captions: &'a [(i32, &'a str)],
    owned_font: HFONT,
    bold: HFONT,
    icon: HICON,
    choice: i32,
    done: bool,
    buttons: Vec<i32>,
    default: i32,
    saved_focus: i32,
    links: Vec<(HWND, String)>,
    link_context: Option<(&'static Text, i32, HFONT)>,
    font_fields: Option<FontFields>,
    shortcuts: HWND,
    shortcut_rows: Vec<Range<i32>>,
}

fn link_color() -> u32 {
    match accent_color(is_dark_theme()) {
        Some([r, g, b]) => r as u32 | (g as u32) << 8 | (b as u32) << 16,
        None if is_dark_theme() => 0x00FFC24C,
        None => 0x00C06700,
    }
}

unsafe extern "system" fn link_proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    unsafe {
        let enter = |m: *const MSG| !m.is_null() && (*m).message == WM_KEYDOWN && (*m).wParam == VK_RETURN as WPARAM;
        match msg {
            WM_GETDLGCODE if enter(lparam as *const MSG) => DLGC_WANTMESSAGE as LRESULT,
            WM_KEYDOWN if wparam == VK_RETURN as WPARAM => {
                SendMessageW(GetParent(h), WM_COMMAND, GetDlgCtrlID(h) as WPARAM, h as LPARAM);
                0
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                InvalidateRect(h, std::ptr::null(), 1);
                DefSubclassProc(h, msg, wparam, lparam)
            }
            WM_PAINT => {
                let result = DefSubclassProc(h, msg, wparam, lparam);
                if GetFocus() == h {
                    let mut rc: RECT = std::mem::zeroed();
                    GetClientRect(h, &mut rc);
                    let dc = GetDC(h);
                    DrawFocusRect(dc, &rc);
                    ReleaseDC(h, dc);
                }
                result
            }
            _ => DefSubclassProc(h, msg, wparam, lparam),
        }
    }
}

fn accent_color(dark: bool) -> Option<[u8; 3]> {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent");
    let name = wide("AccentPalette");
    let mut palette = [0u8; 32];
    let mut size = palette.len() as u32;
    let st = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), palette.as_mut_ptr().cast(), &mut size) };
    if st != 0 || size < 32 {
        return None;
    }
    let i = (if dark { 1 } else { 4 }) * 4;
    Some([palette[i], palette[i + 1], palette[i + 2]])
}

fn shortcut_position(old: &[Range<i32>], new: &[Range<i32>], pos: i32, limit: i32) -> i32 {
    if pos >= limit {
        return i32::MAX;
    }
    let Some((from, to)) = old.iter().zip(new).find(|(row, _)| row.end > pos) else { return 0 };
    let height = (from.end - from.start).max(1);
    let offset = ((pos - from.start).max(0) * (to.end - to.start) + height / 2) / height;
    (to.start + offset).min(to.end - 1)
}

unsafe fn scroll_shortcuts(view: HWND, message: u32, param: WPARAM) {
    unsafe {
        let mut info = scroll_info(SIF_PAGE | SIF_POS | SIF_TRACKPOS, 0, 0, 0);
        if GetScrollInfo(view, SB_VERT, &mut info) == 0 {
            return;
        }
        let line = scale(18, GetDpiForWindow(view) as i32);
        let old = info.nPos;
        info.nPos = if message == WM_MOUSEWHEEL {
            old - (param >> 16) as i16 as i32 * 3 * line / WHEEL_DELTA as i32
        } else {
            match (param & 0xFFFF) as i32 {
                SB_LINEUP => old - line,
                SB_LINEDOWN => old + line,
                SB_PAGEUP => old - info.nPage as i32,
                SB_PAGEDOWN => old + info.nPage as i32,
                SB_TOP => 0,
                SB_BOTTOM => i32::MAX,
                SB_THUMBTRACK | SB_THUMBPOSITION => info.nTrackPos,
                _ => return,
            }
        };
        info.fMask = SIF_POS;
        let pos = SetScrollInfo(view, SB_VERT, &info, 1);
        if pos != old {
            ScrollWindow(view, 0, old - pos, std::ptr::null(), std::ptr::null());
        }
    }
}

pub(super) unsafe fn open_web_link(owner: HWND, address: &str) -> bool {
    use windows_sys::Win32::UI::Shell::{
        AssocQueryStringW, ShellExecuteExW, ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW,
    };

    let protocol = wide("https");
    let verb = wide("open");
    let mut length = 0;
    unsafe {
        if AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, protocol.as_ptr(), verb.as_ptr(), std::ptr::null_mut(), &mut length) < 0 || length <= 1 {
            return false;
        }
        let url = wide(address);
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_FLAG_NO_UI;
        info.hwnd = owner;
        info.lpVerb = verb.as_ptr();
        info.lpFile = url.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        ShellExecuteExW(&mut info) != 0
    }
}

unsafe extern "system" fn modal_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Modal;
        let is_link = |h: HWND| !p.is_null() && (&(*p).links).iter().any(|(l, _)| *l == h);
        if msg == WM_CTLCOLORSTATIC && is_link(lparam as HWND) {
            let hdc = wparam as HDC;
            SetTextColor(hdc, link_color());
            SetBkMode(hdc, TRANSPARENT as i32);
            return if is_dark_theme() { dark_brush(false) as LRESULT } else { GetSysColorBrush(COLOR_BTNFACE as i32) as LRESULT };
        }
        if msg == WM_SETCURSOR && is_link(wparam as HWND) {
            SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
            return 1;
        }
        if let Some(result) = dark_colors(hwnd, msg, wparam) {
            return result;
        }
        if msg == WM_VSCROLL && p.is_null() {
            scroll_shortcuts(hwnd, msg, wparam);
            return 0;
        }
        if p.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        match msg {
            WM_ACTIVATE => {
                if (wparam & 0xffff) == WA_INACTIVE as WPARAM {
                    let focus = GetFocus();
                    if IsChild(hwnd, focus) != 0 {
                        (*p).saved_focus = GetDlgCtrlID(focus);
                    }
                } else if (*p).saved_focus > 0 {
                    let control = GetDlgItem(hwnd, (*p).saved_focus);
                    (*p).saved_focus = 0;
                    if !control.is_null() {
                        SetFocus(control);
                        return 0;
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DPICHANGED if lparam != 0 => {
                let d = (wparam & 0xffff) as i32;
                let font = make_font("Segoe UI", -(10 * d / 72));
                if font.is_null() { return 0; }
                let pos = *(lparam as *const RECT);
                let focused = GetFocus();
                let has_focus = IsChild(hwnd, focused) != 0;
                let id = if has_focus { GetDlgCtrlID(focused) } else { (*p).saved_focus };
                let selected = (*p).font_fields.as_ref().and_then(|fields| fields.selection());
                let old_rows = std::mem::take(&mut (*p).shortcut_rows);
                let mut scroll = scroll_info(SIF_RANGE | SIF_PAGE | SIF_POS, 0, 0, 0);
                if !(*p).shortcuts.is_null() {
                    GetScrollInfo((*p).shortcuts, SB_VERT, &mut scroll);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                loop {
                    let child = GetWindow(hwnd, GW_CHILD);
                    if child.is_null() || DestroyWindow(child) == 0 { break; }
                }
                (*p).font_fields = None;
                (*p).release_graphics();
                (*p).owned_font = font;
                let primary = if (*p).buttons.contains(&id) { id } else { (*p).default };
                let fallback = layout_modal(hwnd, p, pos, d, font, Some(pos), selected, primary);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, p as isize);
                if let Some(first) = fallback {
                    let view = (*p).shortcuts;
                    if scroll.nPos > 0 && !view.is_null() {
                        let limit = scroll.nMax + 1 - scroll.nPage as i32;
                        let pos = shortcut_position(&old_rows, &(*p).shortcut_rows, scroll.nPos, limit);
                        let offset = SetScrollInfo(view, SB_VERT, &scroll_info(SIF_POS, 0, 0, pos), 1);
                        ScrollWindow(view, 0, -offset, std::ptr::null(), std::ptr::null());
                    }
                    let control = if id > 0 { GetDlgItem(hwnd, id) } else { std::ptr::null_mut() };
                    if has_focus { SetFocus(if control.is_null() { first } else { control }); }
                    RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
                } else {
                    (*p).choice = IDCANCEL;
                    (*p).done = true;
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                }
                0
            }
            WM_MOUSEWHEEL if !(*p).shortcuts.is_null() => {
                scroll_shortcuts((*p).shortcuts, msg, wparam);
                0
            }
            DM_GETDEFID => ((DC_HASDEFID as LRESULT) << 16) | (*p).default as LRESULT,
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as i32;
                let code = ((wparam >> 16) & 0xFFFF) as u32;
                if matches!(id, ID_FONT_FACE | ID_FONT_SIZE) && code == CBN_SELCHANGE {
                    if let Some(fields) = (*p).font_fields.as_mut() {
                        fields.update_preview();
                    }
                    return 0;
                }
                let link = if id >= ID_MODAL_LINK { (&(*p).links).get((id - ID_MODAL_LINK) as usize) } else { None };
                if let (Some((_, address)), Some((tx, dpi, font))) = (link, (*p).link_context) {
                    if !open_web_link(hwnd, address) {
                        let message = if address == tx.donate_url { tx.link_failed.to_owned() } else { format!("{}\n\n{address}", tx.link_failed) };
                        modal(hwnd, dpi, font, super::APP_NAME, &[message], &ModalExtras::default(), &[(IDCANCEL, tx.loc_close)], IDCANCEL, &mut |_| true);
                    }
                } else if id == IDCANCEL || (*p).buttons.contains(&id) {
                    (*p).choice = id;
                    (*p).done = true;
                }
                0
            }
            WM_CLOSE => {
                (*p).choice = IDCANCEL;
                (*p).done = true;
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

impl Modal<'_> {
    fn release_graphics(&mut self) {
        unsafe {
            if self.extras.warning.is_none() && !self.icon.is_null() { DestroyIcon(self.icon); }
            if !self.bold.is_null() { DeleteObject(self.bold); }
            if !self.owned_font.is_null() { DeleteObject(self.owned_font); }
        }
        self.icon = std::ptr::null_mut();
        self.bold = std::ptr::null_mut();
        self.owned_font = std::ptr::null_mut();
    }
}

impl Drop for Modal<'_> {
    fn drop(&mut self) { self.release_graphics(); }
}

unsafe fn layout_modal(dlg: HWND, state: *mut Modal, anchor: RECT, d: i32, font: HFONT, suggested: Option<RECT>, selected: Option<ComparisonFont>, primary: i32) -> Option<HWND> {
    let (m, gap, btn_h) = (scale(12, d), scale(8, d), scale(26, d));
    unsafe {
        let (rows, extras, buttons, default) = ((*state).rows, (*state).extras, (*state).captions, (*state).default);
        let class_name = wide("BdiffModal");
        let target = windows_sys::Win32::Graphics::Gdi::MonitorFromRect(suggested.as_ref().unwrap_or(&anchor), MONITOR_DEFAULTTONEAREST);
        let heading = |i: usize| extras.shortcut_keys.get(i).is_some_and(|keys| keys.is_empty());
        let bold = if extras.card || extras.warning.is_some() || !extras.shortcut_keys.is_empty() {
            make_font_weight("Segoe UI", -(10 * d / 72), FW_BOLD as i32)
        } else {
            std::ptr::null_mut()
        };
        let row_font = |i: usize| if (extras.card && i == 0) || heading(i) { bold } else { font };

        let screen = GetDC(std::ptr::null_mut());
        let old_font = SelectObject(screen, font);
        let extent = |s: &str| {
            let w: Vec<u16> = s.encode_utf16().collect();
            let mut size = SIZE { cx: 0, cy: 0 };
            GetTextExtentPoint32W(screen, w.as_ptr(), w.len() as i32, &mut size);
            size.cx
        };
        let btn_w: Vec<i32> = buttons.iter().map(|(_, t)| (extent(t) + scale(28, d)).max(scale(96, d))).collect();
        let buttons_w = btn_w.iter().sum::<i32>() + gap * (btn_w.len() as i32 - 1).max(0);
        let mut tm = TEXTMETRICW::default();
        GetTextMetricsW(screen, &mut tm);
        let shortcut_text_height = tm.tmHeight;
        let mut key_h = scale(21, d);
        let slash_w = scale(12, d);
        let key_widths: Vec<Vec<i32>> = extras.shortcut_keys.iter().map(|keys| {
            keys.iter().map(|key| (extent(key) + scale(10, d)).max(scale(23, d))).collect()
        }).collect();
        let key_column = key_widths.iter().map(|widths| {
            widths.iter().sum::<i32>() + slash_w * (widths.len() as i32 - 1).max(0)
        }).max().unwrap_or(0);
        let action_offset = |i: usize| if key_widths.get(i).is_some_and(|widths| !widths.is_empty()) {
            key_column + scale(14, d)
        } else { 0 };
        let mut row_gap = if extras.shortcut_keys.is_empty() { gap } else { scale(5, d) };
        let has_divider = |i| i > 0 && heading(i);
        let mut divider_margin = scale(8, d);
        let divider_height = scale(1, d);
        let mut longest = 0;
        for (i, row) in rows.iter().enumerate() {
            SelectObject(screen, row_font(i));
            let link = extras.links.iter().find(|(at, _, _)| *at == i).map_or(0, |(_, text, _)| extent(text));
            longest = longest.max(row.split('\n').map(|line| extent(line)).max().unwrap_or(0) + link + action_offset(i));
        }
        SelectObject(screen, font);
        let min_w = scale(if extras.card { 360 } else if extras.font_picker.is_some() { 350 } else { 300 }, d);
        let cw = (longest + 2 * m).clamp(min_w, scale(470, d)).max(buttons_w + 2 * m);
        let text_w = cw - 2 * m;
        let icon_px = if extras.warning.is_some() { scale(32, d) } else if extras.card { scale(48, d) } else { 0 };
        let icon_block = if icon_px > 0 { icon_px + gap } else { 0 };
        let row_h: Vec<i32> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                SelectObject(screen, row_font(i));
                let w: Vec<u16> = (if r.is_empty() { " " } else { r.as_str() }).encode_utf16().collect();
                let mut rc = RECT { left: 0, top: 0, right: text_w - action_offset(i), bottom: 0 };
                DrawTextW(screen, w.as_ptr(), w.len() as i32, &mut rc, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
                rc.bottom
            })
            .collect();
        SelectObject(screen, old_font);
        ReleaseDC(std::ptr::null_mut(), screen);
        let row_height = |i, text_height, key_height: i32| if action_offset(i) > 0 { key_height.max(text_height) } else { text_height };
        let content_height = |key_height| row_h.iter().enumerate().map(|(i, &rh)| row_height(i, rh, key_height)).sum::<i32>();
        let dividers = (1..rows.len()).filter(|&i| has_divider(i)).count() as i32;
        let fields_h = if extras.font_picker.is_some() { scale(138, d) } else { 0 };
        let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let work = (GetMonitorInfoW(target, &mut monitor) != 0).then_some(monitor.rcWork);
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let mut frame = RECT::default();
        AdjustWindowRectExForDpi(&mut frame, style, 0, WS_EX_DLGMODALFRAME, d as u32);
        let max_height = work.filter(|_| !extras.shortcut_keys.is_empty())
            .map_or(i32::MAX, |r| (r.bottom - r.top - (frame.bottom - frame.top)).max(1));
        let mut margin_y = m;
        let base_height = |key_height, margin_y, divider_margin| 2 * margin_y + icon_block + content_height(key_height)
            + (2 * divider_margin + divider_height) * dividers + fields_h + scale(4, d) + btn_h;
        if base_height(key_h, margin_y, divider_margin) > max_height {
            margin_y = scale(4, d);
            divider_margin = scale(2, d);
            key_h = shortcut_text_height + 2;
        }
        let base = base_height(key_h, margin_y, divider_margin);
        let gaps = rows.len() as i32 - dividers;
        if gaps > 0 {
            row_gap = row_gap.min(((max_height - base) / gaps).max(0));
        }
        let divider_extra = 2 * divider_margin + divider_height - row_gap;
        let full_height = base + row_gap * gaps;
        let ch = full_height.min(max_height);
        let mut rc = RECT { left: 0, top: 0, right: cw, bottom: ch };
        AdjustWindowRectExForDpi(&mut rc, style, 0, WS_EX_DLGMODALFRAME, d as u32);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        let bounds = suggested.unwrap_or(anchor);
        let (mut x, mut y) = (bounds.left, bounds.top);
        if suggested.is_none() {
            x += (bounds.right - bounds.left - w) / 2;
            y += (bounds.bottom - bounds.top - h) / 2;
        }
        if let Some(area) = work {
            x = x.clamp(area.left, (area.right - w).max(area.left));
            y = y.clamp(area.top, (area.bottom - h).max(area.top));
        }
        SetWindowPos(dlg, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let f = font;
        let icon = if extras.warning.is_some() {
            LoadImageW(std::ptr::null_mut(), super::IDI_WARNING, IMAGE_ICON, icon_px, icon_px, LR_SHARED)
        } else if extras.card {
            LoadImageW(hinstance(), 1 as *const u16, IMAGE_ICON, icon_px, icon_px, LR_DEFAULTCOLOR)
        } else {
            std::ptr::null_mut()
        };
        if !icon.is_null() {
            let picture = create_control(dlg, "STATIC", "", SS_ICON, 0, 0, f);
            SendMessageW(picture, STM_SETICON, icon as WPARAM, 0);
            let left = if extras.warning.is_some() { m } else { (cw - icon_px) / 2 };
            set_bounds(picture, left, m, icon_px, icon_px);
        }
        if let Some(heading) = extras.warning {
            let left = m + icon_px + gap;
            let label = create_control(dlg, "STATIC", heading, SS_NOPREFIX | SS_CENTERIMAGE, 0, 0, if bold.is_null() { f } else { bold });
            set_bounds(label, left, m, cw - left - m, icon_px);
        }
        let shortcuts = if ch < full_height {
            let page = (ch - 2 * margin_y - btn_h - scale(4, d)).max(1);
            let view = CreateWindowExW(0, class_name.as_ptr(), std::ptr::null(), WS_CHILD | WS_VISIBLE | WS_VSCROLL,
                0, margin_y, cw, page, dlg, std::ptr::null_mut(), hinstance(), std::ptr::null());
            if view.is_null() {
                (*state).bold = bold;
                (*state).icon = icon;
                return None;
            }
            SetScrollInfo(view, SB_VERT, &scroll_info(SIF_RANGE | SIF_PAGE, page + full_height - ch, page, 0), 1);
            view
        } else {
            std::ptr::null_mut()
        };
        let mut ty = margin_y + icon_block;
        let mut links = Vec::new();
        let (content, inset) = if shortcuts.is_null() {
            (dlg, m)
        } else {
            ty = 0;
            (shortcuts, m - GetSystemMetricsForDpi(SM_CXVSCROLL, d as u32) / 2)
        };
        for (i, (row, rh)) in rows.iter().zip(&row_h).enumerate() {
            if has_divider(i) {
                let divider = create_control(content, "STATIC", "", SS_ETCHEDHORZ, 0, 0, f);
                set_bounds(divider, inset, ty - row_gap + divider_margin, text_w, divider_height);
                ty += divider_extra;
            }
            let height = row_height(i, *rh, key_h);
            let label_y = ty + (height - rh) / 2;
            if !shortcuts.is_null() {
                (*state).shortcut_rows.push(label_y..label_y + rh);
            }
            if let Some((keys, widths)) = extras.shortcut_keys.get(i).zip(key_widths.get(i)) {
                let mut x = inset;
                let y = ty + (height - key_h) / 2;
                for (index, (&key, &width)) in keys.iter().zip(widths).enumerate() {
                    if index > 0 {
                        let slash = create_control(content, "STATIC", "/", SS_CENTER | SS_CENTERIMAGE, 0, 0, f);
                        set_bounds(slash, x, y, slash_w, key_h);
                        x += slash_w;
                    }
                    let keycap = create_control(content, "STATIC", key, WS_BORDER | SS_CENTER | SS_CENTERIMAGE, 0, 0, f);
                    set_bounds(keycap, x, y, width, key_h);
                    x += width;
                }
            }
            let label = create_control(content, "STATIC", row, SS_NOPREFIX | if extras.card { SS_CENTER } else { 0 }, 0, 0, row_font(i));
            match extras.links.iter().position(|(at, _, _)| *at == i) {
                Some(n) => {
                    let (_, text, address) = extras.links[n];
                    let link = create_control(content, "STATIC", text, SS_NOPREFIX | SS_NOTIFY | WS_TABSTOP, 0, ID_MODAL_LINK + n as i32, f);
                    SetWindowSubclass(link, Some(link_proc), 1, 0);
                    let (row_w, link_w) = (text_width(label, row_font(i)), text_width(link, f));
                    let x = if extras.card { (cw - row_w - link_w) / 2 } else { m };
                    set_bounds(label, x, ty, row_w, *rh);
                    set_bounds(link, x + row_w, ty, link_w, *rh);
                    links.push((link, address.to_string()));
                }
                None => set_bounds(label, inset + action_offset(i), label_y, text_w - action_offset(i), *rh),
            }
            ty += height + row_gap;
        }
        let font_fields = extras.font_picker.map(|picker| FontFields::create(dlg, picker, f, d, m, ty, text_w, selected));
        let by = ch - margin_y - btn_h;
        let mut bx = if extras.card { (cw - buttons_w) / 2 } else { cw - m - buttons_w };
        let mut handles = Vec::new();
        for ((id, text), bw) in buttons.iter().zip(&btn_w) {
            let kind = if *id == primary { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON };
            let b = create_control(dlg, "BUTTON", text, WS_TABSTOP | kind, 0, *id, f);
            set_bounds(b, bx, by, *bw, btn_h);
            bx += bw + gap;
            handles.push((*id, b));
        }
        if is_dark_theme() {
            theme_window(dlg, true);
            for (_, b) in &handles {
                set_control_theme(*b, Some("DarkMode_Explorer"));
            }
        }

        (*state).bold = bold;
        (*state).icon = icon;
        (*state).links = links;
        (*state).link_context = extras.link_text.map(|tx| (tx, d, font));
        (*state).shortcuts = shortcuts;
        let focus = font_fields.as_ref().map(|fields| fields.face)
            .or_else(|| handles.iter().find(|(id, _)| *id == default).or(handles.first()).map(|(_, h)| *h))
            .unwrap_or(std::ptr::null_mut());
        (*state).font_fields = font_fields;
        Some(focus)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn modal(owner: HWND, dpi: i32, font: HFONT, title: &str, rows: &[String], extras: &ModalExtras, buttons: &[(i32, &str)], default: i32, on_click: &mut dyn FnMut(i32) -> bool) -> i32 {
    let d = dpi;
    unsafe {
        let class_name = wide("BdiffModal");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(modal_proc);
        wc.hInstance = hinstance();
        wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        wc.hbrBackground = (COLOR_BTNFACE + 1) as usize as *mut c_void;
        wc.lpszClassName = class_name.as_ptr();
        RegisterClassW(&wc); // fails harmlessly when the class already exists

        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let mut orc: RECT = std::mem::zeroed();
        if owner.is_null() {
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut orc as *mut RECT).cast(), 0);
        } else {
            GetWindowRect(owner, &mut orc);
            if IsIconic(owner) != 0 {
                let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0 {
                    orc = monitor.rcWork;
                }
            }
        }
        let title_w = wide(title);
        let dlg = CreateWindowExW(WS_EX_DLGMODALFRAME, class_name.as_ptr(), title_w.as_ptr(), style, orc.left, orc.top, orc.right - orc.left, orc.bottom - orc.top, owner, std::ptr::null_mut(), hinstance(), std::ptr::null());
        if dlg.is_null() {
            return 0;
        }
        if owner.is_null() {
            let big = LoadImageW(hinstance(), 1 as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED);
            SendMessageW(dlg, WM_SETICON, ICON_BIG as WPARAM, big as LPARAM);
        }
        let state = Box::into_raw(Box::new(Modal {
            rows, extras, captions: buttons,
            owned_font: std::ptr::null_mut(),
            bold: std::ptr::null_mut(),
            icon: std::ptr::null_mut(),
            choice: if extras.wait.is_some() { IDOK } else { IDCANCEL },
            done: false,
            buttons: buttons.iter().map(|(id, _)| *id).collect(),
            default,
            saved_focus: 0,
            links: Vec::new(),
            link_context: None,
            font_fields: None,
            shortcuts: std::ptr::null_mut(),
            shortcut_rows: Vec::new(),
        }));
        let Some(focus) = layout_modal(dlg, state, orc, d, font, None, None, default) else {
            DestroyWindow(dlg);
            drop(Box::from_raw(state));
            return 0;
        };
        SetWindowLongPtrW(dlg, GWLP_USERDATA, state as isize);
        let disable_owner = !owner.is_null() && IsWindowEnabled(owner) != 0;
        if disable_owner {
            EnableWindow(owner, 0);
        }
        ShowWindow(dlg, SW_SHOW);
        if owner.is_null() {
            SetForegroundWindow(dlg);
        }
        if !focus.is_null() { SetFocus(focus); }

        let mut msg = std::mem::zeroed::<MSG>();
        loop {
            while !(*state).done && !extras.wait.is_some_and(release_ui::Check::is_finished) {
                if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                    PostQuitMessage(msg.wParam as i32);
                    (*state).choice = IDCANCEL;
                    break;
                }
                let shortcuts = (*state).shortcuts;
                if !shortcuts.is_null() && msg.message == WM_KEYDOWN {
                    let command = match msg.wParam as u16 {
                        VK_UP => Some(SB_LINEUP),
                        VK_DOWN => Some(SB_LINEDOWN),
                        VK_HOME => Some(SB_TOP),
                        VK_END => Some(SB_BOTTOM),
                        VK_PRIOR => Some(SB_PAGEUP),
                        VK_NEXT => Some(SB_PAGEDOWN),
                        _ => None,
                    };
                    if let Some(command) = command {
                        scroll_shortcuts(shortcuts, WM_VSCROLL, command as WPARAM);
                        continue;
                    }
                }
                if IsDialogMessageW(dlg, &mut msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if !(*state).done || (*state).choice == IDCANCEL || on_click((*state).choice) {
                break;
            }
            (*state).done = false;
        }
        if (*state).choice == IDOK {
            if let (Some(picker), Some(fields)) = (extras.font_picker, (*state).font_fields.as_ref()) {
                picker.result.set(fields.selection());
            }
        }
        if disable_owner {
            EnableWindow(owner, 1);
        }
        SetWindowLongPtrW(dlg, GWLP_USERDATA, 0);
        DestroyWindow(dlg);
        let state = Box::from_raw(state);
        state.choice
    }
}

const IID_IFILEDIALOG: GUID = GUID::from_u128(0x42f85136_db7e_439c_85f1_e4075d135fc8);
const DIALOG_SHOW: usize = 3;
const DIALOG_SET_FILE_TYPES: usize = 4;
const DIALOG_SET_OPTIONS: usize = 9;
const DIALOG_GET_OPTIONS: usize = 10;
const DIALOG_SET_TITLE: usize = 17;
const DIALOG_GET_RESULT: usize = 20;
const ITEM_GET_DISPLAY_NAME: usize = 5;
const COM_RELEASE: usize = 2;

struct ComPtr(*mut c_void);
impl ComPtr {
    fn from_call(status: HRESULT, pointer: *mut c_void) -> Option<ComPtr> {
        (status >= 0 && !pointer.is_null()).then(|| ComPtr(pointer))
    }
    unsafe fn method<F: Copy>(&self, index: usize) -> F {
        unsafe {
            let vtable = *self.0.cast::<*const *const c_void>();
            std::mem::transmute_copy(&*vtable.add(index))
        }
    }
}
impl Drop for ComPtr {
    fn drop(&mut self) {
        unsafe { self.method::<unsafe extern "system" fn(*mut c_void) -> u32>(COM_RELEASE)(self.0) };
    }
}

pub(super) unsafe fn pick_file(owner: HWND, app: &App, title: &str, file_name: Option<&str>) -> Option<String> {
    let file_name = file_name.map(wide);
    unsafe {
        let mut pointer = std::ptr::null_mut();
        let status = CoCreateInstance(&FileOpenDialog, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_IFILEDIALOG, &mut pointer);
        let dialog = ComPtr::from_call(status, pointer)?;
        if let Some(name) = &file_name {
            let filter = COMDLG_FILTERSPEC { pszName: name.as_ptr(), pszSpec: name.as_ptr() };
            if dialog.method::<unsafe extern "system" fn(*mut c_void, u32, *const COMDLG_FILTERSPEC) -> HRESULT>(DIALOG_SET_FILE_TYPES)(dialog.0, 1, &filter) < 0 {
                return None;
            }
        }
        let mut options = 0u32;
        dialog.method::<unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT>(DIALOG_GET_OPTIONS)(dialog.0, &mut options);
        dialog.method::<unsafe extern "system" fn(*mut c_void, u32) -> HRESULT>(DIALOG_SET_OPTIONS)(dialog.0, options | FOS_FILEMUSTEXIST | FOS_DONTADDTORECENT);
        let title = wide(title);
        dialog.method::<unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT>(DIALOG_SET_TITLE)(dialog.0, title.as_ptr());
        if dialog.method::<unsafe extern "system" fn(*mut c_void, HWND) -> HRESULT>(DIALOG_SHOW)(dialog.0, owner) < 0 {
            return None;
        }
        let mut item_ptr = std::ptr::null_mut();
        let item = ComPtr::from_call(dialog.method::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT>(DIALOG_GET_RESULT)(dialog.0, &mut item_ptr), item_ptr)?;
        let mut text: PWSTR = std::ptr::null_mut();
        let st = item.method::<unsafe extern "system" fn(*mut c_void, i32, *mut PWSTR) -> HRESULT>(ITEM_GET_DISPLAY_NAME)(item.0, SIGDN_FILESYSPATH, &mut text);
        if st < 0 || text.is_null() {
            return None;
        }
        let path = wide_ptr_checked(text);
        CoTaskMemFree(text.cast());
        match path {
            Ok(path) => Some(path),
            Err(_) => {
                show_error(owner, app, app.lang.text().invalid_path.to_string());
                None
            }
        }
    }
}
