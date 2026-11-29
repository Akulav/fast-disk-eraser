//! The window's state and everything it does that isn't drawing: the erase list, jobs on worker
//! threads, updates, settings, toasts. [`super::view`] draws it.
//!
//! Idle costs nothing: a poll loop runs only while something is in flight (a job, a folder being
//! measured, an update check or download, a toast on screen, the drive list on its page) and stops
//! by itself afterwards. While a job runs the window redraws ten times a second.

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{unbounded, Receiver, Sender};
use gpui::{Context, FocusHandle, Task, Window};

use crate::app::install::{self, Offer, StartupInfo};
use crate::app::paths::Paths;
use crate::app::settings::{self, HistoryEntry, JobKind, Settings};
use crate::app::update::{self, UpdateInfo};
use crate::core::drives::{self, Drive};
use crate::core::erase::{self, EraseOptions, Failure};
use crate::core::freespace::{self, FreeSpaceOptions};
use crate::core::media::{self, MediaInfo, Strategy};
use crate::core::method::Method;
use crate::core::progress::Progress;
use crate::core::{format_bytes, format_duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Erase,
    FreeSpace,
    History,
    Settings,
}

pub struct QueueItem {
    pub path: PathBuf,
    pub is_dir: bool,
    /// (bytes, files) once measured.
    pub size: Option<(u64, u64)>,
}

pub enum UpdateState {
    None,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading { done: u64, total: u64 },
    Ready { path: PathBuf, version: String },
    Failed(String),
}

enum Msg {
    Measured(PathBuf, u64, u64),
    QueueMedia(PathBuf, MediaInfo),
    Drives(Vec<Drive>),
    UpdateChecked { result: Result<Option<UpdateInfo>, String>, manual: bool },
    UpdateProgress(u64, u64),
    UpdateDownloaded(Result<PathBuf, String>, String),
}

enum JobDone {
    Files(erase::Outcome),
    Free(Result<freespace::FreeOutcome, String>),
}

pub struct Job {
    pub kind: JobKind,
    pub method: Method,
    pub progress: Arc<Progress>,
    pub started: Instant,
    pub drive: Option<String>,
    rx: Receiver<JobDone>,
    sample: (Instant, u64),
    pub speed: f64,
}

pub struct JobResult {
    pub kind: JobKind,
    pub ok: bool,
    pub cancelled: bool,
    pub title: String,
    pub subtitle: String,
    pub stats: Vec<(String, String)>,
    pub note: Option<String>,
    pub failures: Vec<Failure>,
}

pub enum Confirm {
    Erase,
    FreeSpace(Drive),
    ClearHistory,
    Uninstall,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Info,
    Warn,
    Bad,
}

pub struct Toast {
    pub text: String,
    pub tone: Tone,
    pub glyph: &'static str,
    pub born: Instant,
}

pub const TOAST_LIFE: Duration = Duration::from_secs(5);
/// How long the confirm button has to be held.
pub const HOLD_FOR: Duration = Duration::from_millis(900);

pub struct Eraser {
    pub paths: Paths,
    pub settings: Settings,
    pub history: Vec<HistoryEntry>,
    pub page: Page,
    pub settings_tab: usize,
    pub focus: FocusHandle,

    pub queue: Vec<QueueItem>,
    /// The drive the first queued item is on (decides how the erase writes).
    pub queue_media: Option<(PathBuf, MediaInfo)>,
    pub drives: Vec<Drive>,
    drives_at: Instant,
    drives_loading: bool,
    pub selected_drive: Option<PathBuf>,

    pub job: Option<Job>,
    pub result: Option<JobResult>,
    pub show_failures: bool,
    pub confirm: Option<Confirm>,
    /// For the system drive: the extra "I understand" box in the confirm dialog.
    pub confirm_ack: bool,
    /// When the hold-to-confirm button was pressed.
    pub hold_since: Option<Instant>,

    pub update: UpdateState,
    pub show_update_dialog: bool,
    last_update_check: Option<Instant>,

    pub install_offer: Offer,
    pub install_dir: String,
    pub install_error: Option<String>,

    pub toasts: Vec<Toast>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    quit_after_job: bool,
    poller: Option<Task<()>>,
    pub dragging_files: bool,
}

impl Eraser {
    pub fn new(startup: StartupInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();
        let paths = Paths::detect().unwrap_or_else(|_| Paths { root: std::env::current_dir().unwrap_or_default() });
        let settings = Settings::load(&paths);
        let history = settings::load_history(&paths);
        let (tx, rx) = unbounded();
        let install_dir = match &startup.offer {
            Offer::Install { suggested } => suggested.display().to_string(),
            Offer::Update { root, .. } => root.display().to_string(),
            Offer::None => String::new(),
        };
        let drives = drives::list();
        let mut app = Self {
            paths,
            settings,
            history,
            page: Page::Erase,
            settings_tab: 0,
            focus,
            queue: Vec::new(),
            queue_media: None,
            selected_drive: drives.iter().find(|d| !d.system).or(drives.first()).map(|d| d.mount.clone()),
            drives,
            drives_at: Instant::now(),
            drives_loading: false,
            job: None,
            result: None,
            show_failures: false,
            confirm: None,
            confirm_ack: false,
            hold_since: None,
            update: UpdateState::None,
            show_update_dialog: false,
            last_update_check: None,
            install_offer: startup.offer.clone(),
            install_dir,
            install_error: None,
            toasts: Vec::new(),
            tx,
            rx,
            quit_after_job: false,
            poller: None,
            dragging_files: false,
        };
        if let Some(from) = &startup.updated_from {
            app.toast(Tone::Good, super::theme::ph::CHECK_CIRCLE, format!("Updated from {from} to {}", update::CURRENT_VERSION));
        } else if startup.installed {
            app.toast(Tone::Good, super::theme::ph::CHECK_CIRCLE, "Fast Disk Eraser is installed and ready");
        }
        let _ = std::fs::remove_dir_all(app.paths.root.join("cache").join("update"));
        // Fill folders left behind by a wipe that was interrupted by a crash or power loss.
        let mut removed = Vec::new();
        for d in &app.drives {
            let n: usize = drives::fill_locations(d).iter().map(|l| freespace::remove_leftovers(l)).sum();
            if n > 0 {
                removed.push(format!("Removed {n} leftover wipe folder(s) on {}", d.label));
            }
        }
        for r in removed {
            app.toast(Tone::Info, super::theme::ph::BROOM, r);
        }
        if app.settings.check_updates && install::running_installed() {
            app.check_updates(false, cx);
        }
        // Files and folders given on the command line ("Send to", dropped on the program's icon)
        // go to the erase list. Nothing is erased until the user confirms.
        let given: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| !p.to_string_lossy().starts_with("--") && std::fs::symlink_metadata(p).is_ok()).collect();
        if !given.is_empty() {
            app.add_paths(given, cx);
        }
        #[cfg(debug_assertions)]
        app.debug_start(cx);
        app.ensure_polling(cx);
        app
    }

    /// Development aid (debug builds only): `FDE_DEBUG_PAGE` opens a page or dialog straight away,
    /// so every screen can be checked without clicking through.
    #[cfg(debug_assertions)]
    fn debug_start(&mut self, cx: &mut Context<Self>) {
        match std::env::var("FDE_DEBUG_PAGE").unwrap_or_default().as_str() {
            "free" => self.page = Page::FreeSpace,
            "history" => self.page = Page::History,
            "settings" => self.page = Page::Settings,
            "settings-updates" => (self.page, self.settings_tab) = (Page::Settings, 1),
            "confirm-erase" => self.ask(Confirm::Erase, cx),
            // Erases what was given on the command line right away (scratch files only!).
            "run-erase" if !self.queue.is_empty() => {
                self.confirm = Some(Confirm::Erase);
                self.run_confirmed(cx);
            }
            "confirm-system" => {
                if let Some(d) = self.drives.iter().find(|d| d.system).cloned() {
                    self.page = Page::FreeSpace;
                    self.selected_drive = Some(d.mount.clone());
                    self.ask(Confirm::FreeSpace(d), cx);
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------------------------
    // Polling (only while something is in flight)
    // -----------------------------------------------------------------------------------------

    fn busy(&self) -> bool {
        self.job.is_some()
            || self.queue.iter().any(|q| q.size.is_none())
            || matches!(self.update, UpdateState::Checking | UpdateState::Downloading { .. })
            || !self.toasts.is_empty()
            || self.hold_since.is_some()
            || self.drives_loading
            || (self.page == Page::FreeSpace && self.job.is_none())
            || (self.queue_media.is_none() && !self.queue.is_empty())
    }

    pub fn ensure_polling(&mut self, cx: &mut Context<Self>) {
        if self.poller.is_some() || !self.busy() {
            return;
        }
        self.poller = Some(cx.spawn(async move |this, cx| loop {
            let fast = this.update(cx, |app, _| app.job.is_some() || app.hold_since.is_some()).unwrap_or(false);
            cx.background_executor().timer(Duration::from_millis(if fast { 33 } else { 150 })).await;
            let keep = this.update(cx, |app, cx| app.tick(cx)).unwrap_or(false);
            if !keep {
                break;
            }
        }));
    }

    /// One poll step. Returns whether to keep polling.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = self.handle_messages(cx);
        changed |= self.poll_job(cx);
        let before = self.toasts.len();
        self.toasts.retain(|t| t.born.elapsed() < TOAST_LIFE);
        changed |= before != self.toasts.len();
        if self.job.is_some() || self.hold_since.is_some() {
            changed = true; // progress numbers / hold ring move every tick
        }
        if let Some(since) = self.hold_since {
            if since.elapsed() >= HOLD_FOR {
                self.hold_since = None;
                self.run_confirmed(cx);
            }
        }
        if self.page == Page::FreeSpace && self.job.is_none() && self.drives_at.elapsed() > Duration::from_secs(5) {
            self.refresh_drives();
        }
        if self.settings.check_updates && install::running_installed() && self.last_update_check.is_some_and(|t| t.elapsed() > Duration::from_secs(6 * 3600)) {
            self.check_updates(false, cx);
        }
        if changed {
            cx.notify();
        }
        let keep = self.busy();
        if !keep {
            self.poller = None;
        }
        keep
    }

    // -----------------------------------------------------------------------------------------
    // Helpers
    // -----------------------------------------------------------------------------------------

    pub fn toast(&mut self, tone: Tone, glyph: &'static str, text: impl Into<String>) {
        self.toasts.push(Toast { text: text.into(), tone, glyph, born: Instant::now() });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.save(&self.paths) {
            self.toast(Tone::Bad, super::theme::ph::WARNING, format!("Could not save settings: {e:#}"));
        }
    }

    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        if page == Page::FreeSpace {
            self.refresh_drives();
        }
        self.ensure_polling(cx);
        cx.notify();
    }

    /// Folders that must never be erased (the app's own).
    pub fn protected(&self) -> Vec<PathBuf> {
        let mut v = vec![self.paths.root.clone()];
        v.extend(install::program_root());
        v
    }

    pub fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let protected = self.protected();
        let mut added = 0;
        for p in paths {
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                self.toast(Tone::Bad, super::theme::ph::WARNING, format!("Not found: {}", p.display()));
                continue;
            };
            if let Some(why) = erase::protected_reason(&p, &protected) {
                self.toast(Tone::Warn, super::theme::ph::SHIELD_WARNING, why);
                continue;
            }
            if self.queue.iter().any(|q| p.starts_with(&q.path)) {
                continue;
            }
            self.queue.retain(|q| !q.path.starts_with(&p));
            let is_dir = meta.is_dir() && !erase::is_link(&meta);
            let size = if is_dir {
                let tx = self.tx.clone();
                let path = p.clone();
                std::thread::spawn(move || {
                    let (b, f) = erase::measure(&path);
                    let _ = tx.send(Msg::Measured(path, b, f));
                });
                None
            } else {
                Some((meta.len(), 1))
            };
            self.queue.push(QueueItem { path: p, is_dir, size });
            added += 1;
        }
        if added > 0 {
            self.result = None;
            self.page = Page::Erase;
        }
        self.refresh_queue_media();
        self.ensure_polling(cx);
        cx.notify();
    }

    /// Detect (in the background) the drive the first queued item is on.
    fn refresh_queue_media(&mut self) {
        let Some(first) = self.queue.first().map(|q| q.path.clone()) else {
            self.queue_media = None;
            return;
        };
        if self.queue_media.as_ref().is_some_and(|(p, _)| *p == first) {
            return;
        }
        self.queue_media = None;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let m = media::detect(first.parent().unwrap_or(&first));
            let _ = tx.send(Msg::QueueMedia(first, m));
        });
    }

    pub fn remove_from_queue(&mut self, i: usize, cx: &mut Context<Self>) {
        if i < self.queue.len() {
            self.queue.remove(i);
        }
        self.refresh_queue_media();
        cx.notify();
    }

    pub fn clear_queue(&mut self, cx: &mut Context<Self>) {
        self.queue.clear();
        self.queue_media = None;
        cx.notify();
    }

    pub fn pick_files(&mut self, cx: &mut Context<Self>) {
        if let Some(files) = rfd::FileDialog::new().set_title("Choose files to erase").pick_files() {
            self.add_paths(files, cx);
        }
    }

    pub fn pick_folders(&mut self, cx: &mut Context<Self>) {
        if let Some(dirs) = rfd::FileDialog::new().set_title("Choose folders to erase").pick_folders() {
            self.add_paths(dirs, cx);
        }
    }

    /// Paths copied as text (one per line, quotes allowed), e.g. "Copy as path" in Explorer.
    pub fn paste_paths(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        let paths: Vec<PathBuf> = text.lines().map(|l| l.trim().trim_matches('"').trim()).filter(|l| !l.is_empty()).map(PathBuf::from).collect();
        if paths.is_empty() {
            self.toast(Tone::Info, super::theme::ph::CLIPBOARD_TEXT, "Copy a file or folder path first (in Explorer: Shift + right-click → Copy as path).");
            self.ensure_polling(cx);
            cx.notify();
            return;
        }
        self.add_paths(paths, cx);
    }

    pub fn refresh_drives(&mut self) {
        if self.drives_loading {
            return;
        }
        self.drives_loading = true;
        self.drives_at = Instant::now();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Drives(drives::list()));
        });
    }

    pub fn selected_drive(&self) -> Option<&Drive> {
        self.selected_drive.as_ref().and_then(|m| self.drives.iter().find(|d| &d.mount == m))
    }

    /// How the next erase of the queue will run.
    pub fn queue_strategy(&self) -> Option<Strategy> {
        self.queue_media.as_ref().map(|(_, m)| Strategy::for_media(m, self.settings.threads))
    }

    // -----------------------------------------------------------------------------------------
    // Confirmations and jobs
    // -----------------------------------------------------------------------------------------

    pub fn ask(&mut self, c: Confirm, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        self.confirm = Some(c);
        self.confirm_ack = false;
        self.hold_since = None;
        cx.notify();
    }

    pub fn needs_ack(&self) -> bool {
        matches!(&self.confirm, Some(Confirm::FreeSpace(d)) if d.system)
    }

    pub fn hold_applies(&self) -> bool {
        self.settings.hold_to_confirm && matches!(self.confirm, Some(Confirm::Erase | Confirm::FreeSpace(_)))
    }

    pub fn start_hold(&mut self, cx: &mut Context<Self>) {
        if self.needs_ack() && !self.confirm_ack {
            return;
        }
        self.hold_since = Some(Instant::now());
        self.ensure_polling(cx);
        cx.notify();
    }

    pub fn stop_hold(&mut self, cx: &mut Context<Self>) {
        if self.hold_since.take().is_some() {
            cx.notify();
        }
    }

    pub fn cancel_confirm(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        self.hold_since = None;
        cx.notify();
    }

    /// The confirm dialog's action (after a click or a completed hold).
    pub fn run_confirmed(&mut self, cx: &mut Context<Self>) {
        if self.needs_ack() && !self.confirm_ack {
            return;
        }
        match self.confirm.take() {
            Some(Confirm::Erase) => self.start_erase(),
            Some(Confirm::FreeSpace(d)) => self.start_free_space(d),
            Some(Confirm::ClearHistory) => {
                self.history.clear();
                settings::clear_history(&self.paths);
                self.toast(Tone::Good, super::theme::ph::CHECK_CIRCLE, "History cleared");
            }
            Some(Confirm::Uninstall) => match install::uninstall(false) {
                Ok(()) => cx.quit(),
                Err(e) => self.toast(Tone::Bad, super::theme::ph::WARNING, format!("{e:#}")),
            },
            None => {}
        }
        self.hold_since = None;
        self.ensure_polling(cx);
        cx.notify();
    }

    fn start_erase(&mut self) {
        let paths: Vec<PathBuf> = self.queue.iter().map(|q| q.path.clone()).collect();
        if paths.is_empty() {
            return;
        }
        let opts = EraseOptions { method: self.settings.method, verify: self.settings.verify, rename: self.settings.rename, threads: self.settings.threads };
        let progress = Progress::new();
        progress.set_phase("Looking at the files");
        let (tx, rx) = unbounded();
        let p = progress.clone();
        std::thread::spawn(move || {
            let scan = erase::scan(&paths);
            let _ = tx.send(JobDone::Files(erase::erase(scan, &opts, &p)));
        });
        self.job = Some(Job { kind: JobKind::Files, method: self.settings.method, progress, started: Instant::now(), drive: None, rx, sample: (Instant::now(), 0), speed: 0.0 });
        self.result = None;
        self.show_failures = false;
        self.page = Page::Erase;
    }

    fn start_free_space(&mut self, drive: Drive) {
        // The confirm dialog spelled out what wiping the system drive means (and needed a tick).
        let opts = FreeSpaceOptions { method: self.settings.free_method, clean_file_table: self.settings.clean_file_table, allow_system: drive.system };
        let progress = Progress::new();
        progress.set_phase("Preparing");
        let (tx, rx) = unbounded();
        let p = progress.clone();
        let locations = drives::fill_locations(&drive);
        let label = drive.mount.display().to_string();
        std::thread::spawn(move || {
            let free = drives::available_for(&drive.mount).unwrap_or(drive.available);
            let r = freespace::wipe(&locations, free, &opts, &p).map_err(|e| format!("{e:#}"));
            let _ = tx.send(JobDone::Free(r));
        });
        self.job = Some(Job { kind: JobKind::FreeSpace, method: self.settings.free_method, progress, started: Instant::now(), drive: Some(label), rx, sample: (Instant::now(), 0), speed: 0.0 });
        self.result = None;
        self.show_failures = false;
        self.page = Page::FreeSpace;
    }

    pub fn cancel_job(&mut self, cx: &mut Context<Self>) {
        if let Some(j) = &self.job {
            j.progress.cancel();
            cx.notify();
        }
    }

    /// Closing the window while a job runs: cancel it first (a free-space wipe must clean up).
    /// Returns whether the window may close now.
    pub fn on_close_requested(&mut self, cx: &mut Context<Self>) -> bool {
        match &self.job {
            Some(j) => {
                j.progress.cancel();
                self.quit_after_job = true;
                self.toast(Tone::Info, super::theme::ph::STOP, "Stopping and cleaning up, then closing…");
                cx.notify();
                false
            }
            None => true,
        }
    }

    fn poll_job(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(job) = &mut self.job else { return false };
        let now = Instant::now();
        let dt = now.duration_since(job.sample.0).as_secs_f64();
        if dt >= 0.5 {
            let done = job.progress.bytes_done.load(Relaxed);
            let inst = done.saturating_sub(job.sample.1) as f64 / dt;
            job.speed = if job.speed == 0.0 { inst } else { job.speed * 0.7 + inst * 0.3 };
            job.sample = (now, done);
        }
        let Ok(done) = job.rx.try_recv() else { return false };
        let job = self.job.take().unwrap();
        let elapsed = job.started.elapsed();
        let method_text = format!("{} · {}×", job.method.name(), job.method.pass_count());
        let (entry, result) = match done {
            JobDone::Files(out) => {
                if !out.cancelled {
                    self.queue.retain(|q| std::fs::symlink_metadata(&q.path).is_ok());
                    self.refresh_queue_media();
                }
                let ok = out.failures.is_empty() && !out.cancelled;
                let title = if out.cancelled {
                    "Erase cancelled".to_string()
                } else if ok {
                    format!("{} erased", plural(out.files, "file"))
                } else {
                    format!("{} erased, {} failed", plural(out.files, "file"), out.failures.len())
                };
                let subtitle = if out.cancelled {
                    "Files that were already erased are gone. The file being erased when you cancelled was partly overwritten and is still there.".into()
                } else if ok {
                    "Overwritten, renamed and deleted. There's nothing left to recover.".into()
                } else {
                    "Some items could not be erased. They are probably open in another program or you don't have permission.".into()
                };
                let mut stats = vec![("Data destroyed".into(), format_bytes(out.bytes)), ("Files".into(), out.files.to_string()), ("Folders".into(), out.folders.to_string()), ("Method".into(), method_text), ("Time".into(), format_duration(elapsed))];
                if let Some(m) = &out.media {
                    stats.push(("Drive".into(), m.kind.label().into()));
                }
                let entry = HistoryEntry {
                    when: chrono::Local::now(),
                    kind: JobKind::Files,
                    method: job.method,
                    items: out.files,
                    bytes: out.bytes,
                    seconds: elapsed.as_secs_f64(),
                    failures: out.failures.len() as u64,
                    cancelled: out.cancelled,
                    drive: None,
                };
                let note = out.strategy.as_ref().map(|s| s.note.to_string());
                (entry, JobResult { kind: JobKind::Files, ok, cancelled: out.cancelled, title, subtitle, stats, note, failures: out.failures })
            }
            JobDone::Free(r) => {
                let drive = job.drive.clone().unwrap_or_default();
                match r {
                    Ok(out) => {
                        let title = if out.cancelled { "Free-space wipe cancelled".to_string() } else { format!("Free space wiped on {drive}") };
                        let subtitle = if out.cancelled {
                            "The temporary fill files were removed; your free space is back.".into()
                        } else {
                            "Every unused block was overwritten, so files deleted earlier can't be brought back.".into()
                        };
                        let mut stats = vec![("Overwritten".into(), format_bytes(out.bytes)), ("Method".into(), method_text), ("Time".into(), format_duration(elapsed)), ("Drive".into(), out.media.kind.label().into())];
                        if out.tiny_files > 0 {
                            stats.push(("File-table records".into(), out.tiny_files.to_string()));
                        }
                        let note = match out.retrimmed {
                            Some(true) => Some("The drive was asked to TRIM the freed space, so the SSD clears those blocks now.".to_string()),
                            Some(false) => Some("Re-TRIM needs administrator rights, so it was skipped. The system trims freed space on its own schedule.".to_string()),
                            None => None,
                        };
                        let entry = HistoryEntry {
                            when: chrono::Local::now(),
                            kind: JobKind::FreeSpace,
                            method: job.method,
                            items: 0,
                            bytes: out.bytes,
                            seconds: elapsed.as_secs_f64(),
                            failures: 0,
                            cancelled: out.cancelled,
                            drive: Some(drive),
                        };
                        (entry, JobResult { kind: JobKind::FreeSpace, ok: !out.cancelled, cancelled: out.cancelled, title, subtitle, stats, note, failures: vec![] })
                    }
                    Err(e) => {
                        let entry = HistoryEntry {
                            when: chrono::Local::now(),
                            kind: JobKind::FreeSpace,
                            method: job.method,
                            items: 0,
                            bytes: job.progress.bytes_done.load(Relaxed),
                            seconds: elapsed.as_secs_f64(),
                            failures: 1,
                            cancelled: false,
                            drive: Some(drive.clone()),
                        };
                        (entry, JobResult { kind: JobKind::FreeSpace, ok: false, cancelled: false, title: format!("Could not wipe {drive}"), subtitle: e, stats: vec![], note: None, failures: vec![] })
                    }
                }
            }
        };
        if self.settings.keep_history {
            self.history.push(entry);
            if let Err(e) = settings::save_history(&self.paths, &self.history) {
                self.toast(Tone::Bad, super::theme::ph::WARNING, format!("Could not save history: {e:#}"));
            }
        }
        self.result = Some(result);
        self.refresh_drives();
        if self.quit_after_job {
            cx.quit();
        }
        true
    }

    pub fn retry_failed(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<_> = self.result.as_ref().map(|r| r.failures.iter().map(|f| f.path.clone()).filter(|p| std::fs::symlink_metadata(p).is_ok()).collect()).unwrap_or_default();
        self.result = None;
        self.queue.clear();
        self.add_paths(paths, cx);
    }

    // -----------------------------------------------------------------------------------------
    // Updates
    // -----------------------------------------------------------------------------------------

    pub fn check_updates(&mut self, manual: bool, cx: &mut Context<Self>) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Ready { .. }) {
            return;
        }
        self.update = UpdateState::Checking;
        self.last_update_check = Some(Instant::now());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = update::check().map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::UpdateChecked { result, manual });
        });
        self.ensure_polling(cx);
        cx.notify();
    }

    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Available(info) = &self.update else { return };
        let info = info.clone();
        self.update = UpdateState::Downloading { done: 0, total: 0 };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let t2 = tx.clone();
            let r = install::download_update(
                &info,
                &move |d, t| {
                    let _ = t2.send(Msg::UpdateProgress(d, t));
                },
                &|| false,
            )
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::UpdateDownloaded(r, info.version.clone()));
        });
        self.ensure_polling(cx);
        cx.notify();
    }

    pub fn apply_update(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Ready { path, .. } = &self.update else { return };
        match install::apply_update(path) {
            Ok(()) => cx.quit(),
            Err(e) => self.update = UpdateState::Failed(format!("{e:#}")),
        }
        cx.notify();
    }

    fn handle_messages(&mut self, _cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            match msg {
                Msg::Measured(path, b, f) => {
                    if let Some(q) = self.queue.iter_mut().find(|q| q.path == path) {
                        q.size = Some((b, f));
                    }
                }
                Msg::QueueMedia(path, m) => {
                    if self.queue.first().is_some_and(|q| q.path == path) {
                        self.queue_media = Some((path, m));
                    }
                }
                Msg::Drives(list) => {
                    self.drives_loading = false;
                    self.drives_at = Instant::now();
                    self.drives = list;
                    if self.selected_drive.as_ref().is_none_or(|m| !self.drives.iter().any(|d| &d.mount == m)) {
                        self.selected_drive = self.drives.iter().find(|d| !d.system).or(self.drives.first()).map(|d| d.mount.clone());
                    }
                }
                Msg::UpdateChecked { result, manual } => match result {
                    Ok(Some(info)) => {
                        self.toast(Tone::Warn, super::theme::ph::ARROW_CIRCLE_UP, format!("Version {} is available", info.version));
                        self.update = UpdateState::Available(info);
                    }
                    Ok(None) => {
                        self.update = UpdateState::UpToDate;
                        if manual {
                            self.toast(Tone::Good, super::theme::ph::CHECK_CIRCLE, "You have the latest version");
                        }
                    }
                    Err(e) => self.update = if manual { UpdateState::Failed(e) } else { UpdateState::None },
                },
                Msg::UpdateProgress(d, t) => {
                    if let UpdateState::Downloading { done, total } = &mut self.update {
                        *done = d;
                        *total = t;
                    }
                }
                Msg::UpdateDownloaded(r, version) => {
                    self.update = match r {
                        Ok(path) => UpdateState::Ready { path, version },
                        Err(e) => UpdateState::Failed(e),
                    };
                }
            }
        }
        changed
    }

    // -----------------------------------------------------------------------------------------
    // Install screen (macOS, when started from a download)
    // -----------------------------------------------------------------------------------------

    pub fn browse_install_dir(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Install Fast Disk Eraser in…").pick_folder() {
            self.install_dir = dir.display().to_string();
            self.install_error = None;
            cx.notify();
        }
    }

    pub fn run_install(&mut self, cx: &mut Context<Self>) {
        let result = match &self.install_offer {
            Offer::Install { .. } => install::parse_install_dir(&self.install_dir).and_then(|root| install::install_and_launch(&root, &["--installed"]).map_err(|e| format!("{e:#}"))),
            Offer::Update { root, installed } => {
                let from = installed.clone().unwrap_or_default();
                install::install_and_launch(root, &["--updated-from", &from]).map_err(|e| format!("{e:#}"))
            }
            Offer::None => Ok(()),
        };
        match result {
            Ok(()) => cx.quit(),
            Err(e) => self.install_error = Some(e),
        }
        cx.notify();
    }
}

pub fn plural(n: u64, word: &str) -> String {
    let w = if n == 1 {
        word.to_string()
    } else if word.ends_with('s') {
        format!("{word}es")
    } else {
        format!("{word}s")
    };
    format!("{n} {w}")
}

/// Shorten a path for display: "…/parent/name".
pub fn short_path(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    if s.chars().count() <= 64 {
        return s;
    }
    let comps: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    let tail = comps.iter().rev().take(2).rev().cloned().collect::<Vec<_>>().join(std::path::MAIN_SEPARATOR_STR);
    format!("…{}{tail}", std::path::MAIN_SEPARATOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plurals_and_paths() {
        assert_eq!(plural(1, "file"), "1 file");
        assert_eq!(plural(3, "pass"), "3 passes");
        let long = PathBuf::from("a".repeat(40)).join("b".repeat(40)).join("c.txt");
        assert!(short_path(&long).starts_with('…'));
    }
}
