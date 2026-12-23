//! Data collection. Expensive work (the full process list) only runs when the UI
//! asks for it, so an idle monitor does very little.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use sysinfo::{
    Disk, DiskKind, Disks, Networks, Pid, ProcessRefreshKind, ProcessesToUpdate, System,
    UpdateKind, Users,
};

use crate::winsys::{self, PerfInfo};

const DISK_REFRESH: Duration = Duration::from_secs(5);

/// One row of the process table.
#[derive(Clone)]
pub struct ProcRow {
    pub pid: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub path: String,
    pub cmd: String,
    pub user: String,
    pub status: String,
    /// Percent of the whole machine (0..100), not per core.
    pub cpu: f32,
    /// Working set in bytes.
    pub mem: u64,
    /// Virtual (commit) size in bytes.
    pub vmem: u64,
    /// Bytes per second.
    pub disk_read: f64,
    pub disk_write: f64,
    /// Seconds since the process started.
    pub run_time: u64,
    pub threads: u32,
    /// Share of GPU engine time (0..100), None when the GPU counters are unavailable.
    pub gpu: Option<f32>,
    /// Dedicated GPU memory in bytes.
    pub gpu_mem: Option<u64>,
    pub cwd: String,
    /// Direct child processes.
    pub children: u32,
    /// Lifetime bytes read and written from disk.
    pub total_read: u64,
    pub total_written: u64,
}

#[derive(Clone)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub kind: &'static str,
    pub total: u64,
    pub avail: u64,
}

#[derive(Clone)]
pub struct NetInfo {
    pub name: String,
    /// Bytes per second.
    pub rx: f64,
    pub tx: f64,
    pub total_rx: u64,
    pub total_tx: u64,
    pub errors: u64,
}

/// The latest readings, as the window holds them. The sampler works on a background
/// thread and hands one of these over after each pass.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub self_pid: u32,
    pub cores: usize,
    pub disk_bps: f64,
    pub cpu_total: f32,
    pub cpu_cores: Vec<f32>,
    pub cpu_brand: String,
    pub cpu_mhz: u64,
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_avail: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub perf: PerfInfo,
    pub uptime: u64,
    pub os: String,
    pub host: String,
    pub disks: Vec<DiskInfo>,
    pub nets: Vec<NetInfo>,
    /// Filled by the window from the process lists the sampler sends.
    pub procs: Vec<ProcRow>,
    pub self_cpu: f32,
    pub self_mem: u64,
}

impl Snapshot {
    /// Ends a process. With `tree`, its descendants are ended first (deepest first).
    pub fn kill(&self, pid: u32, tree: bool) -> String {
        let me = self.self_pid;
        if pid == me {
            return "Refused: that is this monitor.".into();
        }
        let mut order = vec![pid];
        if tree {
            let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
            for r in &self.procs {
                if let Some(par) = r.parent {
                    children.entry(par).or_default().push(r.pid);
                }
            }
            let mut i = 0;
            while i < order.len() {
                if let Some(kids) = children.get(&order[i]) {
                    order.extend(kids.iter().copied());
                }
                i += 1;
            }
        }
        let (mut ok, mut denied) = (0usize, 0usize);
        for &p in order.iter().rev() {
            if p == me {
                continue;
            }
            match winsys::terminate(p) {
                Some(true) => ok += 1,
                Some(false) => denied += 1,
                // Already gone.
                None => {}
            }
        }
        if denied > 0 {
            format!("Ended {ok}; {denied} could not be ended (access denied or protected).")
        } else {
            format!("Ended {ok} process(es).")
        }
    }
}

pub struct Sampler {
    sys: System,
    net_handle: Networks,
    disk_handle: Disks,
    users: Users,
    pub self_pid: Pid,
    pub cores: usize,
    last_proc: Instant,
    last_net: Instant,
    last_disk: Instant,
    disk_rate: Option<crate::winsys::DiskRate>,

    // ---- latest values, read by the UI ----
    /// System-wide disk throughput, bytes per second (reads plus writes).
    pub disk_bps: f64,
    pub cpu_total: f32,
    pub cpu_cores: Vec<f32>,
    pub cpu_brand: String,
    pub cpu_mhz: u64,
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_avail: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub perf: PerfInfo,
    pub uptime: u64,
    pub os: String,
    pub host: String,
    pub disks: Vec<DiskInfo>,
    pub nets: Vec<NetInfo>,
    pub procs: Vec<ProcRow>,
    pub self_cpu: f32,
    pub self_mem: u64,
    self_time: u64,
    self_at: Instant,
}

fn proc_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_user(UpdateKind::OnlyIfNotSet)
        .with_exe(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet)
        .with_cwd(UpdateKind::OnlyIfNotSet)
        .with_gpu_usage()
        .with_gpu_memory()
}

fn disk_info(d: &Disk) -> DiskInfo {
    DiskInfo {
        name: d.name().to_string_lossy().into_owned(),
        mount: d.mount_point().display().to_string(),
        fs: d.file_system().to_string_lossy().into_owned(),
        kind: match d.kind() {
            DiskKind::SSD => "SSD",
            DiskKind::HDD => "HDD",
            _ => "Unknown",
        },
        total: d.total_space(),
        avail: d.available_space(),
    }
}

impl Sampler {
    pub fn new() -> Self {
        let mut sys = System::new().expect("system info");
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let now = Instant::now();
        let disk_handle = Disks::new_with_refreshed_list().expect("disk list");
        let disks = disk_handle.iter().map(disk_info).collect();
        Self {
            cores: sys.cpus().len().max(1),
            cpu_brand: sys
                .cpus()
                .first()
                .map(|c| c.brand().to_string())
                .unwrap_or_default(),
            self_pid: sysinfo::get_current_pid().expect("current pid"),
            net_handle: Networks::new_with_refreshed_list().expect("network list"),
            users: Users::new_with_refreshed_list().expect("user list"),
            os: System::long_os_version().unwrap_or_default(),
            host: System::host_name().unwrap_or_default(),
            sys,
            disk_handle,
            last_proc: now,
            last_net: now,
            last_disk: now,
            disk_rate: crate::winsys::DiskRate::new(),
            disk_bps: 0.0,
            cpu_total: 0.0,
            cpu_cores: Vec::new(),
            cpu_mhz: 0,
            mem_total: 0,
            mem_used: 0,
            mem_avail: 0,
            swap_total: 0,
            swap_used: 0,
            perf: PerfInfo::default(),
            uptime: 0,
            disks,
            nets: Vec::new(),
            procs: Vec::new(),
            self_cpu: 0.0,
            self_mem: 0,
            self_time: winsys::self_times().map(|t| t.0).unwrap_or(0),
            self_at: now,
        }
    }

    /// Cheap machine-wide sample: CPU, memory, network, perf counters and our own usage.
    /// Runs every tick whatever tab is visible.
    pub fn sample_base(&mut self) {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();

        self.cpu_total = self.sys.global_cpu_usage();
        self.cpu_cores.clear();
        self.cpu_cores
            .extend(self.sys.cpus().iter().map(|c| c.usage()));
        if let Some(c0) = self.sys.cpus().first() {
            self.cpu_mhz = c0.frequency();
        }
        self.mem_total = self.sys.total_memory();
        self.mem_used = self.sys.used_memory();
        self.mem_avail = self.sys.available_memory();
        self.swap_total = self.sys.total_swap();
        self.swap_used = self.sys.used_swap();
        self.perf = winsys::perf_info().unwrap_or_default();
        self.disk_bps = self
            .disk_rate
            .as_mut()
            .and_then(|d| d.sample())
            .unwrap_or(0.0);
        self.uptime = System::uptime().unwrap_or(0);

        // Network counters are deltas since the previous refresh, so refresh every tick.
        let now = Instant::now();
        let dt = now.duration_since(self.last_net).as_secs_f64().max(1e-3);
        self.last_net = now;
        self.net_handle.refresh(true);
        self.nets.clear();
        for (name, d) in self.net_handle.iter() {
            self.nets.push(NetInfo {
                name: name.to_string_lossy().into_owned(),
                rx: d.received() as f64 / dt,
                tx: d.transmitted() as f64 / dt,
                total_rx: d.total_received(),
                total_tx: d.total_transmitted(),
                errors: d.total_errors_on_received() + d.total_errors_on_transmitted(),
            });
        }
        self.nets.sort_by(|a, b| a.name.cmp(&b.name));

        // Disk capacity changes slowly; refresh it on a longer cadence.
        if now.duration_since(self.last_disk) >= DISK_REFRESH {
            self.last_disk = now;
            self.disk_handle.refresh(true);
            self.sys.refresh_cpu_frequency();
            self.disks = self.disk_handle.iter().map(disk_info).collect();
        }

        // Our own usage for the footer, read directly from Win32 (no process enumeration).
        if let Some((total, ws)) = winsys::self_times() {
            let wall = now.duration_since(self.self_at).as_secs_f64().max(1e-3);
            let cpu_secs = total.saturating_sub(self.self_time) as f64 / 1e7;
            self.self_cpu = (cpu_secs / wall / self.cores as f64 * 100.0) as f32;
            self.self_time = total;
            self.self_at = now;
            self.self_mem = ws;
        }
    }

    /// Full process list. Expensive, so only sampled for the tabs that show it.
    pub fn sample_processes(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_proc).as_secs_f64().max(1e-3);
        self.last_proc = now;

        self.sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, proc_refresh_kind());

        let cores = self.cores as f32;
        let threads = winsys::thread_counts();
        self.procs.clear();
        for (pid, p) in self.sys.processes() {
            let du = p.disk_usage();
            let user = p
                .user_id()
                .and_then(|u| self.users.get_user_by_id(u))
                .map(|u| u.name().to_string())
                .unwrap_or_default();
            let cmd = p
                .cmd()
                .iter()
                .map(|s| s.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ");
            self.procs.push(ProcRow {
                pid: pid.as_u32(),
                parent: p.parent().map(|x| x.as_u32()),
                name: p.name().to_string_lossy().into_owned(),
                path: p.exe().map(|e| e.display().to_string()).unwrap_or_default(),
                cmd,
                user,
                status: p.status().to_string(),
                cpu: p.cpu_usage() / cores,
                mem: p.memory(),
                vmem: p.virtual_memory(),
                disk_read: du.read_bytes as f64 / dt,
                disk_write: du.written_bytes as f64 / dt,
                run_time: p.run_time(),
                threads: threads.get(&pid.as_u32()).copied().unwrap_or(0),
                gpu: p.gpu_usage(),
                gpu_mem: p.gpu_memory(),
                cwd: p.cwd().map(|c| c.display().to_string()).unwrap_or_default(),
                children: 0,
                total_read: du.total_read_bytes,
                total_written: du.total_written_bytes,
            });
        }
        let mut kids: HashMap<u32, u32> = HashMap::new();
        for r in &self.procs {
            if let Some(par) = r.parent {
                *kids.entry(par).or_insert(0) += 1;
            }
        }
        for r in &mut self.procs {
            r.children = kids.get(&r.pid).copied().unwrap_or(0);
        }
    }

    /// The latest readings without the process list, which is handed over separately.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            self_pid: self.self_pid.as_u32(),
            cores: self.cores,
            disk_bps: self.disk_bps,
            cpu_total: self.cpu_total,
            cpu_cores: self.cpu_cores.clone(),
            cpu_brand: self.cpu_brand.clone(),
            cpu_mhz: self.cpu_mhz,
            mem_total: self.mem_total,
            mem_used: self.mem_used,
            mem_avail: self.mem_avail,
            swap_total: self.swap_total,
            swap_used: self.swap_used,
            perf: self.perf,
            uptime: self.uptime,
            os: self.os.clone(),
            host: self.host.clone(),
            disks: self.disks.clone(),
            nets: self.nets.clone(),
            procs: Vec::new(),
            self_cpu: self.self_cpu,
            self_mem: self.self_mem,
        }
    }
}
