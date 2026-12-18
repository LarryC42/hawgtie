//! Application state, the sampling schedule, background jobs, and the process-table view model.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::history::History;
use crate::lookup;
use crate::sampler::{ProcRow, Sampler};
use crate::services::{self, ServiceInfo};
use crate::startup::{self, StartupItem};

/// Samples kept per graph (about two minutes at the default 1 s interval).
pub const HIST: usize = 120;

/// Selectable refresh intervals: (label, milliseconds).
pub const INTERVALS: [(&str, u64); 4] =
    [("0.5 s", 500), ("1 s", 1000), ("2 s", 2000), ("5 s", 5000)];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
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
    DiskRead,
    DiskWrite,
    Runtime,
    User,
    Path,
}

/// Every process-table column, in display order.
pub const ALL_COLS: [Col; 16] = [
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
    Col::DiskRead,
    Col::DiskWrite,
    Col::Runtime,
    Col::User,
    Col::Path,
];

/// Columns shown when the app starts; the rest can be turned on from the Columns menu.
pub fn default_visible() -> HashSet<Col> {
    use Col::*;
    [
        Name, Pid, Status, Threads, Cpu, Mem, Gpu, DiskRead, DiskWrite, Runtime,
    ]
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
    pub h_cores: Vec<History>,
    pub h_net: HashMap<String, NetHist>,

    // Process table.
    pub filter: String,
    pub sort: Col,
    pub sort_desc: bool,
    pub tree: bool,
    pub visible: HashSet<Col>,
    /// Indices into `s.procs` in display order, with tree depth.
    pub view: Vec<(usize, u16)>,
    pub view_dirty: bool,
    pub selected: Option<u32>,

    // Services and startup.
    pub services: Vec<ServiceInfo>,
    last_services: Option<Instant>,
    pub startup_items: Vec<StartupItem>,
    pub startup_tasks: Vec<StartupItem>,
    tasks_job: Option<JoinHandle<Vec<StartupItem>>>,
    last_startup: Option<Instant>,
    last_tasks: Option<Instant>,
    /// Filter text shared by the Services and Startup tabs.
    pub list_filter: String,

    // Details-panel lookups.
    pub results: HashMap<(u32, Lookup), String>,
    jobs: Vec<(u32, Lookup, JoinHandle<String>)>,

    pub msg: String,
}

fn due(last: Option<Instant>, every: Duration) -> bool {
    last.is_none_or(|t| t.elapsed() >= every)
}

impl App {
    pub fn new() -> Self {
        Self {
            s: Sampler::new(),
            tab: Tab::Processes,
            interval_idx: 1,
            primed: false,
            last_tick: Instant::now(),
            h_cpu: History::new(HIST),
            h_mem: History::new(HIST),
            h_cores: Vec::new(),
            h_net: HashMap::new(),
            filter: String::new(),
            sort: Col::Cpu,
            sort_desc: true,
            tree: false,
            visible: default_visible(),
            view: Vec::new(),
            view_dirty: true,
            selected: None,
            services: Vec::new(),
            last_services: None,
            startup_items: Vec::new(),
            startup_tasks: Vec::new(),
            tasks_job: None,
            last_startup: None,
            last_tasks: None,
            list_filter: String::new(),
            results: HashMap::new(),
            jobs: Vec::new(),
            msg: String::new(),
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
            Tab::Performance => {}
        }
        self.poll_jobs();

        self.h_cpu.push(self.s.cpu_total);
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

    /// Rebuilds the filtered, sorted (or tree-ordered) process view.
    pub fn rebuild_view(&mut self) {
        self.view_dirty = false;
        let rows = &self.s.procs;
        let f = self.filter.trim().to_lowercase();
        let mut idx: Vec<usize> = (0..rows.len())
            .filter(|&i| f.is_empty() || matches_filter(&rows[i], &f))
            .collect();

        let (col, desc) = (self.sort, self.sort_desc);
        idx.sort_by(|&a, &b| {
            let o = compare(&rows[a], &rows[b], col);
            if desc { o.reverse() } else { o }
        });

        self.view.clear();
        if !self.tree || !f.is_empty() {
            self.view.extend(idx.into_iter().map(|i| (i, 0)));
            return;
        }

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
}

fn matches_filter(r: &ProcRow, f: &str) -> bool {
    r.name.to_lowercase().contains(f)
        || r.path.to_lowercase().contains(f)
        || r.cmd.to_lowercase().contains(f)
        || r.pid.to_string() == f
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
        Col::DiskRead => a.disk_read.partial_cmp(&b.disk_read).unwrap_or(Equal),
        Col::DiskWrite => a.disk_write.partial_cmp(&b.disk_write).unwrap_or(Equal),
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
            ctx.request_repaint_after(interval - elapsed);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.view_dirty {
            self.rebuild_view();
        }
        crate::ui::draw(self, ui);
    }
}

impl App {
    /// Switches tab and makes the next tick run right away so the new view is filled.
    pub fn set_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.primed = false;
        }
    }

    /// Forces the Startup tab to reload on the next tick.
    pub fn reload_startup(&mut self) {
        self.last_startup = None;
        self.last_tasks = None;
        self.primed = false;
    }
}

impl App {
    pub fn tasks_loading(&self) -> bool {
        self.tasks_job.is_some()
    }
}
