// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum SettingsError {
    Invalid,
    TargetAppeared,
    TargetDisappeared,
    LocationChanged,
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            SettingsError::Invalid => "invalid settings",
            SettingsError::TargetAppeared => "target settings appeared",
            SettingsError::TargetDisappeared => "target settings disappeared",
            SettingsError::LocationChanged => "settings location changed",
        })
    }
}

impl std::error::Error for SettingsError {}

fn settings_error(kind: std::io::ErrorKind, e: SettingsError) -> std::io::Error {
    std::io::Error::new(kind, e)
}

pub(super) fn error_reason(e: &std::io::Error, tx: &Text) -> String {
    use std::io::ErrorKind;
    if let Some(own) = e.get_ref().and_then(|r| r.downcast_ref::<SettingsError>()) {
        return match own {
            SettingsError::Invalid => tx.err_invalid,
            SettingsError::TargetAppeared => tx.err_appeared,
            SettingsError::TargetDisappeared => tx.err_disappeared,
            SettingsError::LocationChanged => tx.err_location_changed,
        }
        .to_string();
    }
    match (e.raw_os_error(), e.kind()) {
        (Some(32 | 33), _) => tx.err_in_use,
        (Some(112 | 39), _) => tx.err_disk_full,
        (_, ErrorKind::PermissionDenied) => tx.err_access,
        (_, ErrorKind::NotFound) => tx.err_not_found,
        (_, ErrorKind::AlreadyExists) => tx.err_exists,
        (_, ErrorKind::InvalidData) => tx.err_invalid,
        (Some(code), _) => return tx.err_os.replace("{n}", &code.to_string()),
        _ => tx.err_unknown,
    }
    .to_string()
}

pub(super) fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf))
}

fn appdata_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(APP_NAME)
}

fn open_location(hwnd: HWND, dir: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW};
    if !dir.is_dir() { std::fs::create_dir_all(dir)?; }
    if !dir.metadata()?.is_dir() { return Err(std::io::ErrorKind::NotADirectory.into()); }
    let folder = dir.join("");
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let verb = wide("open");
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.hwnd = hwnd;
    info.lpFile = path.as_ptr();
    info.lpVerb = verb.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    if unsafe { ShellExecuteExW(&mut info) } == 0 { return Err(std::io::Error::last_os_error()); }
    Ok(())
}

pub(super) unsafe fn show_location(hwnd: HWND, app: &mut App) {
    let tx = app.lang.text();
    let Some(exe_dir) = exe_dir() else { return };
    let dir = app.config_dir.clone();
    let portable = dir == exe_dir;
    let rows = [format!("{}\n{}", if portable { tx.loc_portable } else { tx.loc_installed }, dir.join(CONFIG_FILE).display())];
    let buttons = [(ID_LOC_OPEN, tx.loc_open), (ID_LOC_MOVE, if portable { tx.loc_to_appdata } else { tx.loc_to_portable }), (IDCANCEL, tx.loc_close)];
    unsafe {
        let choice = loop {
            let mut failure = None;
            let choice = modal(hwnd, app.dpi, app.font, tx.loc_title, &rows, &ModalExtras::default(), &buttons, IDCANCEL, &mut |id| {
                if id == ID_LOC_OPEN {
                    failure = open_location(hwnd, &dir).err();
                    return failure.is_some();
                }
                true
            });
            let Some(error) = failure else { break choice };
            let reason = match error.kind() {
                std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::NotADirectory => tx.open_file.to_owned(),
                _ => error_reason(&error, tx),
            };
            let info = [dir.display().to_string(), reason];
            modal(hwnd, app.dpi, app.font, tx.open_failed, &info, &ModalExtras::default(), &[(IDCANCEL, tx.loc_close)], IDCANCEL, &mut |_| true);
        };
        if choice != ID_LOC_MOVE {
            return;
        }
        let target = if portable { appdata_dir() } else { exe_dir.clone() };
        let existing = match Config::settings_at(&target) {
            Ok(existing) => existing,
            Err(e) => {
                show_error(hwnd, app, tx.loc_failed.replace("{e}", &format!("{}\n{}", target.join(CONFIG_FILE).display(), error_reason(&e, tx))));
                return;
            }
        };
        let rows = if existing {
            vec![
                tx.loc_existing.replace("{p}", &target.display().to_string()),
                tx.loc_existing_choice.to_string(),
                tx.loc_restart.to_string(),
            ]
        } else {
            vec![tx.loc_copy_to.replace("{p}", &target.display().to_string())]
        };
        let (buttons, default) = if existing {
            (vec![(IDYES, tx.loc_take_current), (IDNO, tx.loc_use_existing), (IDCANCEL, tx.cancel)], IDCANCEL)
        } else {
            (vec![(IDOK, tx.loc_confirm_ok), (IDCANCEL, tx.cancel)], IDOK)
        };
        let choice = modal(hwnd, app.dpi, app.font, tx.loc_confirm_title, &rows, &ModalExtras::default(), &buttons, default, &mut |_| true);
        let copy = if existing { choice == IDYES } else { choice == IDOK };
        if !copy && !(existing && choice == IDNO) { return; }
        let body = Config::capture(app).body();
        if app.pending.borrow().is_some() {
            show_error(hwnd, app, tx.loc_failed.replace("{e}", &error_reason(&std::io::Error::from_raw_os_error(32), tx)));
            return;
        }
        EnableWindow(hwnd, 0);
        let queued = start_save(hwnd, app, || {
            std::thread::Builder::new().spawn(move || {
                switch_settings(&dir, &target, &exe_dir, portable, copy, existing, &body)
            }).map(PendingSave::Location)
        });
        if let Err(error) = queued {
            EnableWindow(hwnd, 1);
            finish_location_change(hwnd, app, Err(error));
        }
    }
}

unsafe fn finish_location_change(hwnd: HWND, app: &mut App, result: std::io::Result<()>) {
    let tx = app.lang.text();
    unsafe {
        match result {
            Ok(()) => {
                app.updates = Updates::new(app.updates.automatic);
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                GetWindowPlacement(hwnd, &mut wp);
                let r = wp.rcNormalPosition;
                let pos = format!("{},{},{},{},{}", r.left, r.top, r.right, r.bottom, (wp.showCmd == SW_SHOWMAXIMIZED as u32) as u8);
                let files = [get_text(app.left_path), get_text(app.right_path)];
                let files: &[String] = if files.iter().all(|f| f.trim().is_empty()) { &[] } else { &files };
                match std::env::current_exe().and_then(|exe| {
                    std::process::Command::new(exe).arg("--").args(files).env(RESTART_POS, pos).spawn()
                }) {
                    Ok(child) => { AllowSetForegroundWindow(child.id()); }
                    Err(error) => show_error(hwnd, app, tx.restart_failed.replace("{e}", &error_reason(&error, tx))),
                }
                DestroyWindow(hwnd);
            }
            Err(e) => show_error(hwnd, app, tx.loc_failed.replace("{e}", &error_reason(&e, tx))),
        }
    }
}

fn check_location(program: &Path, portable: bool) -> std::io::Result<()> {
    if portable::read_portable(program)? != portable {
        return Err(settings_error(std::io::ErrorKind::InvalidInput, SettingsError::LocationChanged));
    }
    Ok(())
}

fn switch_settings(from: &Path, to: &Path, program: &Path, portable: bool, copy: bool, replace: bool, body: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(from)?;
    let _source_lock = portable::lock_file(&from.join("bdiff.ini.lock"))?;
    check_location(program, portable)?;
    merge_locked(from, body, &[])?;
    std::fs::create_dir_all(to)?;
    let _target_lock = portable::lock_file(&to.join("bdiff.ini.lock"))?;
    let _marker_lock = portable::lock_file(&program.join("portable.dat.lock"))?;
    check_location(program, portable)?;
    let existing = Config::settings_at(to)?;
    if copy && existing && !replace {
        return Err(settings_error(std::io::ErrorKind::AlreadyExists, SettingsError::TargetAppeared));
    }
    if !copy && !existing {
        return Err(settings_error(std::io::ErrorKind::NotFound, SettingsError::TargetDisappeared));
    }
    if copy {
        portable::move_settings_locked(CONFIG_FILE, from, to, program, portable)?;
        crate::release_ui::carry_check(from, to);
        Ok(())
    } else {
        portable::set_own_line_unlocked(program, if portable { Some(portable::LINE_FIXED) } else { None })
    }
}

pub(super) fn take_over() -> bool {
    let Some(exe_dir) = exe_dir() else { return true };
    let Ok(bytes) = std::fs::read(exe_dir.join(portable::MARKER)) else { return true };
    if !portable::has_line(&bytes, portable::LINE_MOVING) {
        return true;
    }
    let source = exe_dir.join(CONFIG_FILE);
    let appdata = appdata_dir();
    let cfg = Config::load_in(&exe_dir).unwrap_or_default();
    let tx = cfg.lang.text();
    let ask = || {
        let question = tx.takeover_question.replace("{p}", &exe_dir.display().to_string()).replace("{t}", &appdata.display().to_string());
        let rows: Vec<String> = question.split("\n\n").map(str::to_string).collect();
        let on = theme_is_dark(cfg.theme);
        DARK.store(on, Ordering::Relaxed);
        unsafe {
            set_app_mode(on);
            let dpi = GetDpiForSystem() as i32;
            let font = make_font("Segoe UI", -(10 * dpi / 72));
            let buttons = [(IDOK, tx.takeover_ok), (IDCANCEL, tx.takeover_skip)];
            let choice = modal(std::ptr::null_mut(), dpi, font, tx.takeover_title, &rows, &ModalExtras::default(), &buttons, IDOK, &mut |_| true);
            let answer = if choice == 0 { Err(std::io::Error::last_os_error()) } else { Ok(choice == IDOK) };
            DeleteObject(font as *mut c_void);
            answer
        }
    };
    let Err(failed) = crate::takeover::run(source.is_file(), ask, |accept| take_over_in(&exe_dir, &appdata, accept)) else { return true };
    let message = failed.message(APP_NAME, &error_reason(&failed.error, tx), |de, en| if cfg.lang == Lang::De { de } else { en });
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(&message).as_ptr(), wide(APP_NAME).as_ptr(), MB_OK | MB_ICONWARNING) };
    false
}

fn take_over_in(program: &Path, appdata: &Path, accept: bool) -> std::io::Result<()> {
    let _target_lock = if accept {
        std::fs::create_dir_all(appdata)?;
        Some(portable::lock_file(&appdata.join("bdiff.ini.lock"))?)
    } else { None };
    let _marker_lock = portable::lock_file(&program.join("portable.dat.lock"))?;
    match std::fs::read(program.join(portable::MARKER)) {
        Ok(bytes) if portable::has_line(&bytes, portable::LINE_MOVING) => {}
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    if !accept {
        return portable::set_own_line_unlocked(program, Some(portable::LINE_FIXED));
    }
    let text = std::fs::read_to_string(program.join(CONFIG_FILE))?;
    Config::parse(&text).ok_or_else(invalid_config)?;
    portable::install_settings_locked(CONFIG_FILE, text.as_bytes(), appdata, program, Some(portable::LINE_FIXED), true)?;
    crate::release_ui::carry_check(program, appdata);
    Ok(())
}

#[derive(Clone)]
pub(super) struct Config {
    pub(super) ignore_case: bool,
    pub(super) ignore_all_blanks: bool,
    pub(super) ignore_leading_blanks: bool,
    pub(super) ignore_blank_amount: bool,
    pub(super) ignore_trailing_blanks: bool,
    pub(super) show_differences_only: bool,
    pub(super) stacked: bool,
    pub(super) split: [i32; 2],
    pub(super) line_mode: LineMode,
    pub(super) lang: Lang,
    pub(super) theme: Theme,
    pub(super) editor_path: Option<PathBuf>,
    pub(super) comparison_font: ComparisonFont,
    pub(super) update_auto: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            ignore_case: false,
            ignore_all_blanks: false,
            ignore_leading_blanks: false,
            ignore_blank_amount: false,
            ignore_trailing_blanks: false,
            show_differences_only: false,
            stacked: false,
            split: [500; 2],
            line_mode: LineMode::Scroll,
            lang: Lang::system(),
            theme: Theme::System,
            editor_path: None,
            comparison_font: ComparisonFont::default(),
            update_auto: false,
        }
    }
}

impl Config {
    pub(super) fn dir() -> PathBuf {
        portable::data_dir(exe_dir().as_deref(), appdata_dir())
    }

    fn settings_at(dir: &Path) -> std::io::Result<bool> {
        Ok(Self::read_in(dir)?.is_some())
    }

    pub(super) fn load_in(dir: &Path) -> std::io::Result<Self> {
        Ok(Self::read_in(dir)?.unwrap_or_default())
    }

    fn read_in(dir: &Path) -> std::io::Result<Option<Self>> {
        match std::fs::read_to_string(dir.join(CONFIG_FILE)) {
            Ok(text) => Self::parse(&text).map(Some).ok_or_else(invalid_config),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn entries(text: &str) -> impl Iterator<Item = &str> {
        text.trim_start_matches('\u{feff}').lines().map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with(';') && !line.starts_with('#'))
    }

    fn parse(text: &str) -> Option<Self> {
        let mut config = Self::default();
        let mut entries = Self::entries(text).peekable();
        entries.peek()?;
        for line in entries {
            let (key, value) = line.split_once('=')?;
            let (key, value) = (key.trim(), value.trim());
            let flag = || match value { "0" => Some(false), "1" => Some(true), _ => None };
            match key {
                "ignore_case" => config.ignore_case = flag()?,
                "ignore_all_blanks" => config.ignore_all_blanks = flag()?,
                "ignore_blank_amount" => config.ignore_blank_amount = flag()?,
                "ignore_leading_blanks" => config.ignore_leading_blanks = flag()?,
                "ignore_trailing_blanks" => config.ignore_trailing_blanks = flag()?,
                "show_differences_only" => config.show_differences_only = flag()?,
                "stacked" => config.stacked = flag()?,
                "split_side" | "split_stacked" => {
                    let position = value.parse::<i32>().ok().filter(|n| (100..=900).contains(n))?;
                    config.split[usize::from(key == "split_stacked")] = position;
                }
                "lang" => config.lang = Lang::from_code(value)?,
                "theme" => config.theme = Theme::from_code(value)?,
                "long_lines" => config.line_mode = LineMode::from_code(value)?,
                "editor_path" if editor::is_editor_path(Path::new(value)) => config.editor_path = Some(PathBuf::from(value)),
                "comparison_font" => config.comparison_font = ComparisonFont::from_config(value)?,
                "update_auto" => config.update_auto = flag()?,
                _ => return None,
            }
        }
        Some(config)
    }
}

fn invalid_config() -> std::io::Error {
    settings_error(std::io::ErrorKind::InvalidData, SettingsError::Invalid)
}

pub(super) unsafe fn save_toggle(hwnd: HWND, app: &mut App, id: i32) -> bool {
    let (control, key) = match id {
        ID_CASE => (app.c_case, "ignore_case"),
        ID_BLANKS => (app.c_blanks, "ignore_all_blanks"),
        ID_AMOUNT => (app.c_amount, "ignore_blank_amount"),
        ID_LEAD => (app.c_lead, "ignore_leading_blanks"),
        ID_TRAIL => (app.c_trail, "ignore_trailing_blanks"),
        ID_DIFFERENCES_ONLY => (app.c_differences_only, "show_differences_only"),
        _ => return false,
    };
    unsafe {
        if persist_option(hwnd, app, &[key]) { return true; }
        let previous = !is_checked(control);
        set_checked(control, previous);
        match id {
            ID_AMOUNT => app.ignore_blank_amount = previous,
            ID_LEAD => app.ignore_leading_blanks = previous,
            ID_TRAIL => app.ignore_trailing_blanks = previous,
            _ => {}
        }
        update_whitespace_checks(app);
        false
    }
}

pub(super) unsafe fn persist_option(hwnd: HWND, app: &App, keys: &[&'static str]) -> bool {
    match unsafe { save_config(app, keys) } {
        Ok(()) => true,
        Err(error) => {
            unsafe { report_save_error(hwnd, app, &error); }
            false
        }
    }
}

unsafe fn report_save_error(hwnd: HWND, app: &App, error: &std::io::Error) {
    let tx = app.lang.text();
    let message = tx.settings_save_failed.replace("{p}", &app.config_dir.join(CONFIG_FILE).display().to_string())
        .replace("{e}", &error_reason(error, tx));
    unsafe { show_error(hwnd, app, message); }
}

type SaveWorker<T> = std::thread::JoinHandle<std::io::Result<T>>;

pub(super) enum PendingSave {
    Settings(SaveWorker<std::fs::File>, Vec<&'static str>),
    Location(SaveWorker<()>),
}

fn start_save(hwnd: HWND, app: &App, start: impl FnOnce() -> std::io::Result<PendingSave>) -> std::io::Result<()> {
    if unsafe { SetTimer(hwnd, SAVE_TIMER, 40, None) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    match start() {
        Ok(job) => { app.pending.replace(Some(job)); Ok(()) }
        Err(error) => {
            unsafe { KillTimer(hwnd, SAVE_TIMER); }
            Err(error)
        }
    }
}

fn joined<T>(worker: SaveWorker<T>) -> std::io::Result<T> {
    worker.join().map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?
}

pub(super) unsafe fn finish_save(hwnd: HWND, app: &mut App) {
    unsafe {
        let Some(job) = app.pending.get_mut().take_if(|job| match job {
            PendingSave::Settings(worker, _) => worker.is_finished(),
            PendingSave::Location(worker) => worker.is_finished(),
        }) else { return };
        KillTimer(hwnd, SAVE_TIMER);
        match job {
            PendingSave::Location(worker) => {
                EnableWindow(hwnd, 1);
                finish_location_change(hwnd, app, joined(worker));
            }
            PendingSave::Settings(worker, keys) => {
                if let Err(error) = joined(worker).and_then(|_lock| store_settings(app, &keys)) {
                    if app.close_after_save {
                        app.close_after_save = false;
                        EnableWindow(hwnd, 1);
                    }
                    restore_settings(hwnd, app);
                    report_save_error(hwnd, app, &error);
                } else if app.close_after_save {
                    DestroyWindow(hwnd);
                }
            }
        }
    }
}

unsafe fn restore_settings(hwnd: HWND, app: &mut App) {
    let saved = app.saved.get_mut().clone();
    unsafe {
        let options = comparison_options(app);
        let filtered = is_checked(app.c_differences_only);
        set_checked(app.c_case, saved.ignore_case);
        set_checked(app.c_blanks, saved.ignore_all_blanks);
        set_checked(app.c_differences_only, saved.show_differences_only);
        app.ignore_leading_blanks = saved.ignore_leading_blanks;
        app.ignore_trailing_blanks = saved.ignore_trailing_blanks;
        app.ignore_blank_amount = saved.ignore_blank_amount;
        update_whitespace_checks(app);
        app.editor_path = saved.editor_path;
        app.lang = saved.lang;
        app.theme = saved.theme;
        app.line_mode = saved.line_mode;
        app.updates.automatic = saved.update_auto;
        if !saved.update_auto {
            check_if_due(hwnd, app);
        }
        let view = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
        view.line_mode = saved.line_mode;
        view.stacked = saved.stacked;
        view.split = saved.split;
        if app.comparison_font != saved.comparison_font {
            app.comparison_font = saved.comparison_font;
            replace_diff_font(app.diff, view, app.dpi, &app.comparison_font);
        }
        update_scroll(app.diff, view);
        set_text(app.arrangement, ARRANGEMENT[usize::from(saved.stacked)]);
        apply_texts(app);
        apply_theme(hwnd, app);
        relayout(hwnd, app);
        if filtered != saved.show_differences_only { filter_visible_rows(app); }
        if options != comparison_options(app) && !get_text(app.left_path).trim().is_empty() && !get_text(app.right_path).trim().is_empty() {
            do_compare(hwnd, app);
        }
    }
}

unsafe fn store_settings(app: &App, keys: &[&str]) -> std::io::Result<()> {
    let program = exe_dir().ok_or(std::io::ErrorKind::NotFound)?;
    if program != appdata_dir() {
        check_location(&program, app.config_dir == program)?;
    }
    let config = unsafe { Config::capture(app) };
    merge_locked(&app.config_dir, &config.body(), keys)?;
    app.saved.replace(config);
    Ok(())
}

pub(super) unsafe fn save_config(app: &App, keys: &[&'static str]) -> std::io::Result<()> {
    if let Some(job) = app.pending.borrow_mut().as_mut() {
        let PendingSave::Settings(_, pending) = job else { return Err(std::io::ErrorKind::WouldBlock.into()) };
        for key in keys {
            if !pending.contains(key) { pending.push(key); }
        }
        return Ok(());
    }
    std::fs::create_dir_all(&app.config_dir)?;
    let path = app.config_dir.join("bdiff.ini.lock");
    match portable::try_lock_file(&path) {
        Ok(_lock) => unsafe { store_settings(app, keys) },
        Err(error) if portable::lock_busy(&error) => start_save(unsafe { GetParent(app.compare) }, app, || {
            let worker = std::thread::Builder::new().spawn(move || portable::lock_file(&path))?;
            Ok(PendingSave::Settings(worker, keys.to_vec()))
        }),
        Err(error) => Err(error),
    }
}

impl Config {
    unsafe fn capture(app: &App) -> Self {
        unsafe {
            let view = (GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *const DiffView).as_ref();
            Self {
                ignore_case: is_checked(app.c_case),
                ignore_all_blanks: is_checked(app.c_blanks),
                ignore_blank_amount: app.ignore_blank_amount,
                ignore_leading_blanks: app.ignore_leading_blanks,
                ignore_trailing_blanks: app.ignore_trailing_blanks,
                show_differences_only: is_checked(app.c_differences_only),
                lang: app.lang,
                theme: app.theme,
                line_mode: app.line_mode,
                editor_path: app.editor_path.clone(),
                comparison_font: app.comparison_font.clone(),
                update_auto: app.updates.automatic,
                stacked: view.is_some_and(|v| v.stacked),
                split: view.map_or([500; 2], DiffView::committed_split),
            }
        }
    }

    fn body(&self) -> String {
        let mut body = format!(
            "ignore_case={}\nignore_all_blanks={}\nignore_blank_amount={}\nignore_leading_blanks={}\nignore_trailing_blanks={}\nshow_differences_only={}\nlang={}\ntheme={}\nlong_lines={}\n",
            self.ignore_case as u8,
            self.ignore_all_blanks as u8,
            self.ignore_blank_amount as u8,
            self.ignore_leading_blanks as u8,
            self.ignore_trailing_blanks as u8,
            self.show_differences_only as u8,
            self.lang.code(),
            self.theme.code(),
            self.line_mode.code()
        );
        if let Some(path) = &self.editor_path {
            body.push_str("editor_path=");
            body.push_str(&path.to_string_lossy());
            body.push('\n');
        }
        if self.comparison_font != ComparisonFont::default() {
            body.push_str(&format!("comparison_font={}:{}\n", self.comparison_font.points, self.comparison_font.face));
        }
        if self.stacked { body.push_str("stacked=1\n"); }
        if self.update_auto { body.push_str("update_auto=1\n"); }
        for (key, position) in panes::KEYS.into_iter().zip(self.split) {
            if position != 500 { body.push_str(&format!("{key}={position}\n")); }
        }
        body
    }
}

fn merge_locked(dir: &Path, body: &str, keys: &[&str]) -> std::io::Result<()> {
    let previous = match std::fs::read_to_string(dir.join(CONFIG_FILE)) {
        Ok(text) => {
            Config::parse(&text).ok_or_else(invalid_config)?;
            text
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return write_config_in(dir, body),
        Err(error) => return Err(error),
    };
    if keys.is_empty() { return Ok(()); }
    let changed = |line: &str| line.split_once('=').is_some_and(|(key, _)| keys.contains(&key.trim()));
    let mut merged = String::new();
    for line in previous.trim_start_matches('\u{feff}').lines().filter(|line| !changed(line))
        .chain(body.lines().filter(|line| changed(line))) {
        merged.push_str(line);
        merged.push('\n');
    }
    if Config::entries(&merged).next().is_none() { merged.push_str("stacked=0\n"); }
    write_config_in(dir, &merged)
}

fn write_config_in(dir: &Path, body: &str) -> std::io::Result<()> {
    Config::parse(body).ok_or_else(invalid_config)?;
    portable::write_atomic(dir, CONFIG_FILE, body.as_bytes())
}
