//! Application state, the sampling schedule, background jobs, and the view models for the tables.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::history::History;
use crate::lookup;
use crate::sampler::{ProcRow, Sampler};
use crate::services::{self, Op, ServiceInfo};
use crate::startup::{self, StartupItem};

/// Samples kept per graph (about two minutes at the default 1 s interval).
pub const HIST: usize = 120;

/// Selectable refresh intervals: (label, milliseconds).
pub const INTERVALS: [(&str, u64); 4] =
    [("0.5 s", 500), ("1 s", 1000), ("2 s", 2000), ("5 s", 5000)];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Processes,
    Performance,
    Services,
    Startup,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Col {
    Name,
    Pid,
    Parent,
    Status,
    Threads,
    Children,
    Cpu,
    Mem,
    Vmem,
    Gpu,
    GpuMem,
    Disk,
    Runtime,
    User,
    Path,
}

/// Every process-table column, in display order.
pub const ALL_COLS: [Col; 15] = [
    Col::Name,
    Col::Pid,
    Col::Parent,
    Col::Status,
    Col::Threads,
    Col::Children,
    Col::Cpu,
    Col::Mem,
    Col::Vmem,
    Col::Gpu,
    Col::GpuMem,
    Col::Disk,
    Col::Runtime,
    Col::User,
    Col::Path,
];

/// Columns that always show, because their filter boxes are the way to find processes.
pub const LOCKED_COLS: [Col; 3] = [Col::Name, Col::Pid, Col::Status];

/// Columns with a filter box under their heading, in the order `App::pfilt` stores them.
pub const PROC_FILTERS: [Col; 3] = LOCKED_COLS;

/// Service table columns (headings), in display order. Each has a filter box.
pub const SVC_COLS: [&str; 7] = [
    "Display name",
    "Service",
    "State",
    "Start type",
    "PID",
    "Account",
    "Binary path",
];

/// Columns shown when the app starts; the rest can be turned on from the Columns menu.
pub fn default_visible() -> HashSet<Col> {
    use Col::*;
    [Name, Pid, Status, User, Threads, Cpu, Mem, Gpu, Disk, Runtime]
        .into_iter()
        .collect()
}

/// Lookups the details panel runs on a background thread.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lookup {
    Signature,
    Hash,
}

pub struct NetHist {
    pub rx: History,
    pub tx: History,
}

pub struct App {
    pub s: Sampler,
    pub tab: Tab,
    pub interval_idx: usize,
    pub primed: bool,
    last_tick: Instant,

    // Graph history.
    pub h_cpu: History,
    pub h_mem: History,
    pub h_disk: History,
    pub h_cores: Vec<History>,
    pub h_net: HashMap<String, NetHist>,
    /// Performance tab: show per-core graphs instead of the summary graph.
    pub cpu_cores_view: bool,
    pub h_gpu: History,
    /// Sum of per-process GPU engine use, percent (may exceed 100 across engines).
    pub gpu_total: f32,
    /// Sum of per-process dedicated GPU memory, bytes.
    pub gpu_mem_total: u64,
    /// Performance tab: the selected section (index into its list) and the section filter.
    pub perf_sel: usize,
    pub perf_filter: String,
    /// Right-click radial menu on a process: where it opened, and which process.
    pub proc_menu: Option<(egui::Pos2, u32)>,
    /// Columns popup open, and the highlighted row in it.
    pub show_columns: bool,
    pub cols_cursor: usize,
    /// Text of the New process dialog while it is open.
    pub new_proc: Option<String>,
    /// Set by keyboard moves so the table scrolls the new selection into view.
    pub scroll_req: Option<usize>,
    /// Index of the first row the process table showed, and how many rows fit, last frame.
    pub table_top: usize,
    pub table_vis: usize,
    /// Set when another tab picked a process: Processes then shows it mid-list.
    pub center_sel: bool,
    /// Overview map: where each program's body is now (it glides) and its orbit
    /// slot, and the chosen program.
    pub orbs: HashMap<String, (f32, f32, f32, usize)>,
    pub ov_sel: Option<String>,
    /// Overview: the filter text, the camera, the orbit clock and its pace, whether the
    /// pointer was on a body last frame, and the last frame the tab was drawn.
    pub ov_filter: String,
    pub ov_yaw: f32,
    pub ov_pitch: f32,
    pub ov_t: f32,
    pub ov_speed: f32,
    pub ov_hover: bool,
    pub ov_frame: u64,
    /// Freeze: the process list stops updating, so nothing moves while it is read.
    pub frozen: bool,
    /// Startup right-click menu: where it opened and on which row; and its pending pick.
    pub startup_menu: Option<(eframe::egui::Pos2, usize)>,
    pub startup_do: Option<crate::ui::StartPick>,
    /// Screen row the selection sits in, counted from the top of the list.
    pub table_slot: usize,
    pub center_until: f64,
    /// egui's clock at the start of this frame.
    pub now: f64,
    /// First row shown in the Services and Startup lists.
    pub svc_top: usize,
    pub startup_top: usize,

    // Process table.
    /// Filter text for Name, PID and Status (see `PROC_FILTERS`).
    pub pfilt: [String; 3],
    /// Which process filter box has focus; one of them always does.
    pub pfocus: usize,
    pub sort: Col,
    pub sort_desc: bool,
    pub tree: bool,
    /// Show only processes run by the current Windows account.
    pub mine_only: bool,
    pub visible: HashSet<Col>,
    /// Indices into `s.procs` in display order, with tree depth.
    pub view: Vec<(usize, u16)>,
    pub view_dirty: bool,
    /// Always set while there is at least one process to show.
    pub selected: Option<u32>,

    // Services.
    pub services: Vec<ServiceInfo>,
    last_services: Option<Instant>,
    /// One filter per column in `SVC_COLS`.
    pub svc_filt: [String; 7],
    pub svc_focus: usize,
    pub svc_sort: usize,
    pub svc_desc: bool,
    /// Always set while there is at least one visible service.
    pub svc_sel: Option<String>,
    /// Right-click menu on a service: where it opened, and which service it is for.
    pub svc_menu: Option<(egui::Pos2, String)>,
    svc_job: Option<(String, JoinHandle<Result<String, String>>)>,

    // Startup.
    pub startup_items: Vec<StartupItem>,
    pub startup_tasks: Vec<StartupItem>,
    tasks_job: Option<JoinHandle<Vec<StartupItem>>>,
    last_startup: Option<Instant>,
    last_tasks: Option<Instant>,
    pub startup_filt: [String; 6],
    pub startup_focus: usize,
    /// Selected startup entry, as "name|command".
    pub startup_sel: Option<String>,

    // Details-panel lookups.
    pub results: HashMap<(u32, Lookup), String>,
    jobs: Vec<(u32, Lookup, JoinHandle<String>)>,

    pub msg: String,
    /// About box open, and its icon once loaded.
    pub about_open: bool,
    /// The app icon as a texture, and whether loading it has been tried.
    pub icon_tex: Option<eframe::egui::TextureHandle>,
    pub icon_tried: bool,
    /// About box: its photographs, whether loading was tried, and when its story began.
    pub art: Option<crate::ui::Art>,
    pub art_tried: bool,
    pub about_t0: f64,
    /// Help window: open, search box wants the keyboard, chosen topic, search text, the
    /// rendered page, and which topic that page holds.
    pub help_open: bool,
    pub help_focus: bool,
    pub help_topic: usize,
    pub help_filter: String,
    pub help_view: kit_shell::markdown::MarkdownView,
    pub help_shown: Option<usize>,
    /// Counts topic changes; each gets its own scroll position.
    pub help_visit: u64,
    /// Help screenshots already turned into textures, by file name.
    pub help_pics: std::collections::HashMap<String, eframe::egui::TextureHandle>,
    /// Hardware names and specs, read once in the background at start-up.
    pub hw: crate::hardware::Hardware,
    hw_job: Option<JoinHandle<crate::hardware::Hardware>>,
    /// Title-bar state (move and resize keys) from kit-shell.
    pub chrome: kit_shell::frame::Chrome,
}

fn due(last: Option<Instant>, every: Duration) -> bool {
    last.is_none_or(|t| t.elapsed() >= every)
}

impl App {
    pub fn new() -> Self {
        Self {
            s: Sampler::new(),
            tab: Tab::Overview,
            interval_idx: 1,
            primed: false,
            last_tick: Instant::now(),
            h_cpu: History::new(HIST),
            h_mem: History::new(HIST),
            h_disk: History::new(HIST),
            h_cores: Vec::new(),
            h_net: HashMap::new(),
            cpu_cores_view: false,
            h_gpu: History::new(HIST),
            gpu_total: 0.0,
            gpu_mem_total: 0,
            perf_sel: 0,
            perf_filter: String::new(),
            proc_menu: None,
            show_columns: false,
            cols_cursor: 0,
            new_proc: None,
            scroll_req: None,
            table_top: 0,
            table_vis: 0,
            center_sel: false,
            orbs: HashMap::new(),
            ov_sel: None,
            ov_filter: String::new(),
            ov_yaw: 0.0,
            ov_pitch: 0.9,
            ov_t: 0.0,
            ov_speed: 1.0,
            ov_hover: false,
            ov_frame: 0,
            frozen: false,
            startup_menu: None,
            startup_do: None,
            table_slot: 0,
            center_until: 0.0,
            now: 0.0,
            svc_top: 0,
            startup_top: 0,
            pfilt: Default::default(),
            pfocus: 0,
            sort: Col::Name,
            sort_desc: false,
            tree: false,
            mine_only: false,
            visible: default_visible(),
            view: Vec::new(),
            view_dirty: true,
            selected: None,
            services: Vec::new(),
            last_services: None,
            svc_filt: Default::default(),
            svc_focus: 0,
            svc_sort: 0,
            svc_desc: false,
            svc_sel: None,
            svc_menu: None,
            svc_job: None,
            startup_items: Vec::new(),
            startup_tasks: Vec::new(),
            tasks_job: None,
            last_startup: None,
            last_tasks: None,
            startup_filt: Default::default(),
            startup_focus: 0,
            startup_sel: None,
            results: HashMap::new(),
            jobs: Vec::new(),
            msg: String::new(),
            about_open: false,
            icon_tex: None,
            icon_tried: false,
            art: None,
            art_tried: false,
            about_t0: -1.0,
            help_open: false,
            help_focus: false,
            help_topic: 0,
            help_filter: String::new(),
            help_view: kit_shell::markdown::MarkdownView::new(),
            help_shown: None,
            help_visit: 0,
            help_pics: std::collections::HashMap::new(),
            hw: Default::default(),
            hw_job: Some(std::thread::spawn(crate::hardware::load)),
            chrome: Default::default(),
        }
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(INTERVALS[self.interval_idx].1)
    }

    /// One sampling pass. Machine stats always; the heavier data only for the tab on screen.
    fn tick(&mut self) {
        self.s.sample_base();
        let now = Instant::now();
        match self.tab {
            // Frozen: the process list holds still. Everything else keeps updating.
            Tab::Processes if self.frozen => {}
            Tab::Processes => {
                self.s.sample_processes();
                self.view_dirty = true;
            }
            Tab::Services => {
                if due(self.last_services, Duration::from_secs(5)) {
                    self.services = services::list();
                    self.last_services = Some(now);
                }
            }
            Tab::Startup => {
                // Which entries are running is read from the process list: make sure there is one.
                if self.s.procs.is_empty() {
                    self.s.sample_processes();
                }
                if due(self.last_startup, Duration::from_secs(10)) {
                    self.startup_items = startup::quick_items();
                    self.last_startup = Some(now);
                }
                // Scheduled tasks need schtasks.exe, so they load on a background thread.
                if self.tasks_job.is_none() && due(self.last_tasks, Duration::from_secs(60)) {
                    self.tasks_job = Some(std::thread::spawn(startup::task_items));
                    self.last_tasks = Some(now);
                }
            }
            Tab::Performance => {
                self.s.sample_processes();
            }
            // The Overview shows a little of everything, each refreshed at its own pace.
            Tab::Overview => {
                if !self.frozen || self.s.procs.is_empty() {
                    self.s.sample_processes();
                }
                if due(self.last_services, Duration::from_secs(5)) {
                    self.services = services::list();
                    self.last_services = Some(now);
                }
                if due(self.last_startup, Duration::from_secs(10)) {
                    self.startup_items = startup::quick_items();
                    self.last_startup = Some(now);
                }
                if self.tasks_job.is_none() && due(self.last_tasks, Duration::from_secs(60)) {
                    self.tasks_job = Some(std::thread::spawn(startup::task_items));
                    self.last_tasks = Some(now);
                }
            }
        }
        self.poll_jobs();

        self.h_cpu.push(self.s.cpu_total);
        self.h_disk.push(self.s.disk_bps as f32);
        self.gpu_total = self.s.procs.iter().filter_map(|p| p.gpu).sum::<f32>();
        self.gpu_mem_total = self.s.procs.iter().filter_map(|p| p.gpu_mem).sum::<u64>();
        self.h_gpu.push(self.gpu_total.min(100.0));
        if self.s.mem_total > 0 {
            self.h_mem
                .push(self.s.mem_used as f32 / self.s.mem_total as f32 * 100.0);
        }
        while self.h_cores.len() < self.s.cpu_cores.len() {
            self.h_cores.push(History::new(HIST));
        }
        for (h, &v) in self.h_cores.iter_mut().zip(&self.s.cpu_cores) {
            h.push(v);
        }
        for n in &self.s.nets {
            let e = self.h_net.entry(n.name.clone()).or_insert_with(|| NetHist {
                rx: History::new(HIST),
                tx: History::new(HIST),
            });
            e.rx.push(n.rx as f32);
            e.tx.push(n.tx as f32);
        }
    }

    fn poll_jobs(&mut self) {
        if self.tasks_job.as_ref().is_some_and(|j| j.is_finished())
            && let Some(j) = self.tasks_job.take()
        {
            self.startup_tasks = j.join().unwrap_or_default();
        }
        if self.hw_job.as_ref().is_some_and(|j| j.is_finished())
            && let Some(j) = self.hw_job.take()
        {
            self.hw = j.join().unwrap_or_default();
        }
        if self.svc_job.as_ref().is_some_and(|(_, j)| j.is_finished())
            && let Some((name, j)) = self.svc_job.take()
        {
            self.msg = match j.join() {
                Ok(Ok(text)) => text,
                Ok(Err(e)) => format!("{name}: {e}"),
                Err(_) => format!("{name}: the action failed."),
            };
            // Show the new state straight away.
            self.last_services = None;
        }
        let mut i = 0;
        while i < self.jobs.len() {
            if self.jobs[i].2.is_finished() {
                let (pid, kind, h) = self.jobs.swap_remove(i);
                let text = h.join().unwrap_or_else(|_| "The lookup failed.".into());
                self.results.insert((pid, kind), text);
            } else {
                i += 1;
            }
        }
    }

    /// Runs a service action on a background thread (stopping can take seconds).
    pub fn service_op(&mut self, name: String, op: Op) {
        if self.svc_busy() {
            self.msg = "Wait for the current service action to finish.".into();
            return;
        }
        let job_name = name.clone();
        let h = std::thread::spawn(move || services::control(&job_name, op));
        self.svc_job = Some((name, h));
    }

    pub fn svc_busy(&self) -> bool {
        self.svc_job.is_some()
    }

    /// Starts a signature or hash check for a process on a background thread.
    pub fn start_lookup(&mut self, pid: u32, path: String, kind: Lookup) {
        if path.is_empty() {
            self.results.insert(
                (pid, kind),
                "No file path: the process is protected or has exited.".into(),
            );
            return;
        }
        if self.jobs.iter().any(|(p, k, _)| *p == pid && *k == kind) {
            return;
        }
        let h = std::thread::spawn(move || match kind {
            Lookup::Hash => lookup::sha256(Path::new(&path))
                .unwrap_or_else(|e| format!("Could not read the file: {e}")),
            Lookup::Signature => lookup::signature(Path::new(&path)),
        });
        self.jobs.push((pid, kind, h));
    }

    pub fn is_pending(&self, pid: u32, kind: Lookup) -> bool {
        self.jobs.iter().any(|(p, k, _)| *p == pid && *k == kind)
    }

    /// Rebuilds the filtered, sorted (or tree-ordered) process view and keeps a process selected.
    pub fn rebuild_view(&mut self) {
        self.view_dirty = false;
        let rows = &self.s.procs;
        let name_f = self.pfilt[0].trim().to_lowercase();
        let pid_f = self.pfilt[1].trim().to_string();
        let status_f = self.pfilt[2].trim().to_lowercase();
        let filtering = !(name_f.is_empty() && pid_f.is_empty() && status_f.is_empty()) || self.mine_only;
        let me = std::env::var("USERNAME").unwrap_or_default();
        let mine = self.mine_only;

        let mut idx: Vec<usize> = (0..rows.len())
            .filter(|&i| {
                let r = &rows[i];
                (name_f.is_empty() || r.name.to_lowercase().contains(&name_f))
                    && (pid_f.is_empty() || r.pid.to_string().contains(&pid_f))
                    && (status_f.is_empty() || r.status.to_lowercase().contains(&status_f))
                    && (!mine || r.user.eq_ignore_ascii_case(&me))
            })
            .collect();

        let (col, desc) = (self.sort, self.sort_desc);
        idx.sort_by(|&a, &b| {
            let o = compare(&rows[a], &rows[b], col);
            if desc { o.reverse() } else { o }
        });

        self.view.clear();
        if !self.tree || filtering {
            self.view.extend(idx.into_iter().map(|i| (i, 0)));
        } else {
            // Tree mode: children keep the sort order under their parent.
            let known: HashSet<u32> = rows.iter().map(|r| r.pid).collect();
            let mut children: HashMap<u32, Vec<usize>> = HashMap::new();
            let mut roots = Vec::new();
            for &i in &idx {
                match rows[i].parent {
                    Some(p) if p != rows[i].pid && known.contains(&p) => {
                        children.entry(p).or_default().push(i)
                    }
                    _ => roots.push(i),
                }
            }
            let mut stack: Vec<(usize, u16)> = roots.into_iter().rev().map(|i| (i, 0)).collect();
            while let Some((i, depth)) = stack.pop() {
                self.view.push((i, depth));
                if let Some(kids) = children.get(&rows[i].pid) {
                    stack.extend(kids.iter().rev().map(|&k| (k, depth + 1)));
                }
            }
        }

        // One process is always selected: keep the current one if it is still shown.
        let still_shown = self
            .selected
            .is_some_and(|p| self.view.iter().any(|&(i, _)| rows[i].pid == p));
        if !still_shown {
            self.selected = self.view.first().map(|&(i, _)| rows[i].pid);
        }
    }
}

fn compare(a: &ProcRow, b: &ProcRow, col: Col) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    match col {
        Col::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        Col::Pid => a.pid.cmp(&b.pid),
        Col::Parent => a.parent.cmp(&b.parent),
        Col::Status => a.status.cmp(&b.status),
        Col::Threads => a.threads.cmp(&b.threads),
        Col::Children => a.children.cmp(&b.children),
        Col::Cpu => a.cpu.partial_cmp(&b.cpu).unwrap_or(Equal),
        Col::Mem => a.mem.cmp(&b.mem),
        Col::Vmem => a.vmem.cmp(&b.vmem),
        Col::Gpu => a
            .gpu
            .unwrap_or(-1.0)
            .partial_cmp(&b.gpu.unwrap_or(-1.0))
            .unwrap_or(Equal),
        Col::GpuMem => a.gpu_mem.cmp(&b.gpu_mem),
        Col::Disk => (a.disk_read + a.disk_write)
            .partial_cmp(&(b.disk_read + b.disk_write))
            .unwrap_or(Equal),
        Col::Runtime => a.run_time.cmp(&b.run_time),
        Col::User => a.user.cmp(&b.user),
        Col::Path => a.path.cmp(&b.path),
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Minimized: no sampling and no scheduled repaints, so the app goes idle.
        if ctx.input(|i| i.viewport().minimized).unwrap_or(false) {
            return;
        }
        let interval = self.interval();
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick);
        if !self.primed || elapsed >= interval {
            self.tick();
            self.last_tick = now;
            self.primed = true;
            ctx.request_repaint_after(interval);
        } else {
            ctx.request_repaint_after(interval.saturating_sub(elapsed));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.view_dirty {
            self.rebuild_view();
        }
        if self.tab == Tab::Startup {
            self.startup_drops(ui);
        }
        crate::ui::draw(self, ui);
    }
}

impl App {
    /// On the Startup tab, files dropped from Explorer start at sign-in. Shows a hint while
    /// files are held over the window.
    fn startup_drops(&mut self, ui: &mut egui::Ui) {
        let (hovering, dropped) = ui.ctx().input(|i| {
            (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone())
        });
        if hovering {
            let rect = ui.max_rect();
            let p = ui.painter();
            p.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(150));
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to start at sign-in",
                egui::FontId::proportional(22.0),
                egui::Color32::WHITE,
            );
        }
        if dropped.is_empty() {
            return;
        }
        let mut added = Vec::new();
        let mut failed = Vec::new();
        for file in dropped {
            let path = file.path().to_path_buf();
            if path.as_os_str().is_empty() {
                continue;
            }
            match startup::add_to_startup(&path) {
                Ok(name) => added.push(name),
                Err(e) => failed.push(e),
            }
        }
        self.reload_startup();
        self.msg = match (added.len(), failed.first()) {
            (0, Some(e)) => e.clone(),
            (1, None) => format!("Added {} to startup.", added[0]),
            (n, None) => format!("Added {n} items to startup."),
            (n, Some(e)) => format!("Added {n} to startup. {e}"),
        };
    }
}

impl App {
    /// Switches tab and makes the next tick run right away so the new view is filled.
    /// Opens Processes with `pid` selected and shown mid-list. Filters that would hide it are
    /// cleared, so the selection is always visible.
    pub fn show_process(&mut self, pid: u32) {
        self.selected = Some(pid);
        for f in self.pfilt.iter_mut() {
            f.clear();
        }
        if self.mine_only {
            let me = std::env::var("USERNAME").unwrap_or_default();
            let mine = self.s.procs.iter().any(|p| p.pid == pid && p.user.eq_ignore_ascii_case(&me));
            self.mine_only = mine;
        }
        self.set_tab(Tab::Processes);
        self.rebuild_view();
        self.center_sel = true;
        self.center_until = self.now + 1.5;
    }

    /// Opens on a tab named on the command line, such as `services` or `performance:memory`.
    pub fn open_at(&mut self, name: &str) {
        let (tab, section) = name.split_once(':').unwrap_or((name, ""));
        // `help:performance.md` opens Help on that page.
        if tab == "about" {
            self.about_open = true;
            return;
        }
        if tab == "help" {
            self.help_open = true;
            self.help_topic = crate::help::topic_for_link(section).unwrap_or(0);
            return;
        }
        self.tab = match tab {
            "overview" => Tab::Overview,
            "performance" => Tab::Performance,
            "services" => Tab::Services,
            "startup" => Tab::Startup,
            _ => Tab::Processes,
        };
        let sections = ["cpu", "memory", "gpu", "disk", "network"];
        if let Some(i) = sections.iter().position(|s| *s == section) {
            self.perf_sel = i;
        }
    }

    pub fn set_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.primed = false;
        }
    }

    /// Moves to the next (or previous) tab, wrapping around.
    pub fn step_tab(&mut self, back: bool) {
        const ORDER: [Tab; 5] =
            [Tab::Overview, Tab::Processes, Tab::Performance, Tab::Services, Tab::Startup];
        let i = ORDER.iter().position(|t| *t == self.tab).unwrap_or(0);
        let n = ORDER.len();
        let next = if back { (i + n - 1) % n } else { (i + 1) % n };
        self.set_tab(ORDER[next]);
    }

    /// Forces the Startup tab to reload on the next tick.
    pub fn reload_startup(&mut self) {
        self.last_startup = None;
        self.last_tasks = None;
        self.primed = false;
    }

    pub fn tasks_loading(&self) -> bool {
        self.tasks_job.is_some()
    }
}
