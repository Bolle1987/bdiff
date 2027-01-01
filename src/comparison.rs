// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

use super::*;

#[derive(Default)]
pub(super) struct DiffRows {
    pub(super) rows: Vec<Row>,
    pub(super) blocks: Vec<Range<usize>>,
    pub(super) paths: [PathBuf; 2],
    pub(super) hidden: Option<(Vec<(usize, Row)>, Vec<Range<usize>>)>,
}

impl DiffRows {
    pub(super) fn set_filtered(&mut self, filtered: bool) -> bool {
        if filtered == self.hidden.is_some() { return true; }
        let mut visible = Vec::new();
        if let Some((equal_rows, _)) = &self.hidden {
            if visible.try_reserve_exact(self.rows.len() + equal_rows.len()).is_err() { return false; }
            let (equal_rows, blocks) = self.hidden.take().unwrap();
            let mut rows = self.rows.drain(..);
            let mut equal_rows = equal_rows.into_iter().peekable();
            while equal_rows.peek().is_some() || rows.len() != 0 {
                let row = if equal_rows.peek().is_some_and(|(index, _)| *index == visible.len()) {
                    equal_rows.next().unwrap().1
                } else {
                    rows.next().unwrap()
                };
                visible.push(row);
            }
            self.blocks = blocks;
        } else {
            let count = self.rows.iter().filter(|row| row.tag == Tag::Equal).count();
            let mut equal_rows = Vec::new();
            let mut blocks = Vec::new();
            if equal_rows.try_reserve_exact(count).is_err()
                || visible.try_reserve_exact(self.rows.len() - count).is_err()
                || blocks.try_reserve_exact(self.blocks.len()).is_err() { return false; }
            for (index, row) in self.rows.drain(..).enumerate() {
                if row.tag == Tag::Equal { equal_rows.push((index, row)); } else { visible.push(row); }
            }
            let mut next = 0;
            for block in &self.blocks {
                let start = next;
                next += block.len();
                blocks.push(start..next);
            }
            self.hidden = Some((equal_rows, std::mem::replace(&mut self.blocks, blocks)));
        }
        self.rows = visible;
        true
    }

    pub(super) fn first_lines(&self, block: usize) -> [Option<usize>; 2] {
        let rows = &self.rows[self.blocks[block].clone()];
        [
            rows.iter().find_map(|row| row.left.as_ref().map(|(line, _)| *line)),
            rows.iter().find_map(|row| row.right.as_ref().map(|(line, _)| *line)),
        ]
    }

    pub(super) fn line_ranges(&self, block: usize) -> [Option<(usize, usize)>; 2] {
        let rows = &self.rows[self.blocks[block].clone()];
        [0, 1].map(|side| {
            let mut lines = rows.iter().filter_map(|row| row_cell(row, side).as_ref().map(|(number, _)| *number));
            let first = lines.next()?;
            Some((first, lines.next_back().unwrap_or(first)))
        })
    }
}

pub(super) fn row_cell(row: &Row, side: usize) -> &bdiff_core::Cell {
    if side == 0 { &row.left } else { &row.right }
}

pub(super) struct Outcome {
    pub(super) status: Status,
    pub(super) rows: DiffRows,
}

struct CompareJob {
    inputs: [String; 2],
    opts: Options,
    cancel: Arc<AtomicBool>,
    generation: u32,
    window: usize,
}

pub(super) struct Finished {
    pub(super) generation: u32,
    pub(super) outcome: Outcome,
    pub(super) files: FileSnapshot,
}

fn read_input(path: &Path, cancel: &AtomicBool) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    if cancel.load(Ordering::Relaxed) { return Ok(None); }
    let mut file = std::fs::File::open(path)?;
    let mut data = Vec::new();
    if let Ok(metadata) = file.metadata() {
        if metadata.is_file() {
            data.try_reserve_exact(metadata.len() as usize).map_err(|_| std::io::ErrorKind::OutOfMemory)?;
        }
    }
    let mut buffer = [0; 64 * 1024];
    while !cancel.load(Ordering::Relaxed) {
        let count = file.read(&mut buffer)?;
        if count == 0 { return Ok(Some(data)); }
        data.try_reserve(count).map_err(|_| std::io::ErrorKind::OutOfMemory)?;
        data.extend_from_slice(&buffer[..count]);
    }
    Ok(None)
}

pub(super) fn compute(p1: &str, p2: &str, opts: Options, cancel: &AtomicBool) -> Option<Outcome> {
    let stopped = || cancel.load(Ordering::Relaxed);
    let done = |status, rows| Some(Outcome { status, rows });
    let paths = [p1, p2].map(|path| std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path)));
    for (entered, path) in [p1, p2].into_iter().zip(&paths) {
        if stopped() { return None; }
        if path.is_dir() {
            return done(Status::Folder(entered.to_string()), DiffRows::default());
        }
    }
    let l = match read_input(&paths[0], cancel) {
        Ok(bytes) => bytes?,
        Err(e) if e.kind() == std::io::ErrorKind::OutOfMemory => return None,
        Err(e) => return done(Status::Unreadable(0, e), DiffRows::default()),
    };
    if stopped() { return None; }
    let r = match read_input(&paths[1], cancel) {
        Ok(bytes) => bytes?,
        Err(e) if e.kind() == std::io::ErrorKind::OutOfMemory => return None,
        Err(e) => return done(Status::Unreadable(1, e), DiffRows::default()),
    };
    if stopped() {
        return None;
    }
    let (lt, rt) = match (decode_cancellable(&l, cancel)?, decode_cancellable(&r, cancel)?) {
        (Decoded::Binary, _) | (_, Decoded::Binary) => return done(Status::Binary(l == r), DiffRows { paths, ..DiffRows::default() }),
        (Decoded::Invalid, _) => return done(Status::NotText(0), DiffRows::default()),
        (_, Decoded::Invalid) => return done(Status::NotText(1), DiffRows::default()),
        (Decoded::Text(lt), Decoded::Text(rt)) => (lt, rt),
    };
    let c = compare_cancellable(&lt, &rt, opts, cancel)?;
    if stopped() {
        return None;
    }
    let status = if c.identical() {
        Status::Identical
    } else {
        Status::Diffs(c.blocks.len())
    };
    done(status, DiffRows { rows: c.rows, blocks: c.blocks, paths, hidden: None })
}

pub(super) unsafe fn filter_visible_rows(app: &App) {
    unsafe {
        let view = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
        let mut rows = std::mem::take(&mut view.content);
        let selected = view.selected;
        let offset = selected.and_then(|block| view.selected_row.map(|row| row - rows.blocks[block].start));
        if !rows.set_filtered(is_checked(app.c_differences_only)) {
            set_checked(app.c_differences_only, rows.hidden.is_some());
            view.content = rows;
            show_error(GetParent(app.diff), app, app.lang.text().err_memory.to_owned());
            return;
        }
        let selected_row = selected.and_then(|block| offset.map(|offset| rows.blocks[block].start + offset));
        set_rows(app.diff, rows);
        if let Some(index) = selected {
            let view = &mut *(GetWindowLongPtrW(app.diff, GWLP_USERDATA) as *mut DiffView);
            view.selected = Some(index);
            view.selected_row = selected_row;
            let y = view.row_y(selected_row.unwrap_or(view.content.blocks[index].start));
            scroll_vertical(app.diff, view, y);
        }
        update_comparison_controls(app);
    }
}

pub(super) unsafe fn cancel_compare(app: &mut App) {
    if let Some(cancel) = app.cancel.take() {
        cancel.store(true, Ordering::Relaxed);
        app.generation += 1;
        unsafe {
            set_text(app.compare, app.lang.text().compare);
            update_comparison_controls(app);
            sync_change_notice(GetParent(app.compare), app);
        }
    }
}

pub(super) unsafe fn comparison_options(app: &App) -> Options {
    unsafe {
        Options {
            ignore_case: is_checked(app.c_case),
            ignore_all_blanks: is_checked(app.c_blanks),
            ignore_blank_amount: app.ignore_blank_amount,
            ignore_leading_blanks: app.ignore_leading_blanks,
            ignore_trailing_blanks: app.ignore_trailing_blanks,
        }
    }
}

pub(super) unsafe fn do_compare(hwnd: HWND, app: &mut App) {
    unsafe {
        cancel_compare(app);
        let (p1, p2) = (get_text(app.left_path), get_text(app.right_path));
        if p1.trim().is_empty() || p2.trim().is_empty() {
            SetFocus(if p1.trim().is_empty() { app.left_path } else { app.right_path });
            return;
        }
        let opts = comparison_options(app);
        let cancel = Arc::new(AtomicBool::new(false));
        app.cancel = Some(cancel.clone());
        app.generation += 1;
        let generation = app.generation;
        set_text(app.compare, app.lang.text().cancel);
        update_comparison_controls(app);
        sync_change_notice(hwnd, app);
        static WORKER: OnceLock<CompareQueue> = OnceLock::new();
        WORKER.get_or_init(CompareQueue::new).submit(CompareJob {
            inputs: [p1, p2], opts, cancel, generation, window: hwnd as usize,
        });
    }
}

struct CompareQueue {
    pending: Arc<std::sync::Mutex<Option<CompareJob>>>,
    wake: mpsc::SyncSender<()>,
}

impl CompareQueue {
    fn new() -> Self {
        let pending = Arc::new(std::sync::Mutex::new(None));
        let jobs = Arc::clone(&pending);
        let (wake, receiver) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut active: Vec<(Arc<AtomicBool>, std::thread::JoinHandle<()>)> = Vec::new();
            loop {
                if active.is_empty() {
                    if receiver.recv().is_err() { break; }
                } else if matches!(receiver.recv_timeout(Duration::from_millis(50)), Err(RecvTimeoutError::Disconnected)) {
                    break;
                }
                active.retain(|(_, thread)| !thread.is_finished());
                if active.len() < 2 {
                    let next: Option<CompareJob> = jobs.lock().unwrap().take();
                    if let Some(job) = next.filter(|job| !job.cancel.load(Ordering::Relaxed)) {
                        active.push((job.cancel.clone(), std::thread::spawn(move || run_compare(job))));
                    }
                }
                for (cancel, thread) in &active {
                    if cancel.load(Ordering::Relaxed) {
                        cancel_io(thread);
                    }
                }
            }
        });
        Self { pending, wake }
    }

    fn submit(&self, job: CompareJob) {
        *self.pending.lock().unwrap() = Some(job);
        let _ = self.wake.try_send(());
    }
}

fn cancel_io(thread: &std::thread::JoinHandle<()>) {
    use std::os::windows::io::AsRawHandle;
    unsafe { windows_sys::Win32::System::IO::CancelSynchronousIo(thread.as_raw_handle()); }
}

fn run_compare(job: CompareJob) {
    if job.cancel.load(Ordering::Relaxed) { return; }
    let files = FileSnapshot::new(job.inputs, job.opts);
    let outcome = compute(&files.inputs[0], &files.inputs[1], job.opts, &job.cancel)
        .unwrap_or_else(|| Outcome { status: Status::Memory, rows: DiffRows::default() });
    if job.cancel.load(Ordering::Relaxed) { return; }
    let msg = Box::into_raw(Box::new(Finished { generation: job.generation, outcome, files }));
    unsafe {
        if PostMessageW(job.window as HWND, WM_APP_COMPARED, 0, msg as LPARAM) == 0 {
            drop(Box::from_raw(msg));
        }
    }
}
