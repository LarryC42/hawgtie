//! Windows-only system counters that sysinfo does not expose
//! (commit charge, cached memory, kernel pools, handle/thread counts).

/// Machine-wide counters from `GetPerformanceInfo`. Values are in bytes unless noted.
#[derive(Clone, Copy, Default)]
pub struct PerfInfo {
    pub commit_total: u64,
    pub commit_limit: u64,
    pub cached: u64,
    pub kernel_paged: u64,
    pub kernel_nonpaged: u64,
    pub handles: u32,
    pub threads: u32,
    pub processes: u32,
}

#[cfg(windows)]
pub fn perf_info() -> Option<PerfInfo> {
    use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};

    let mut pi = PERFORMANCE_INFORMATION {
        cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32,
        ..Default::default()
    };
    // SAFETY: `pi` is a valid, initialised PERFORMANCE_INFORMATION whose `cb` matches its size.
    let ok = unsafe { GetPerformanceInfo(&mut pi, pi.cb) };
    if ok == 0 {
        return None;
    }
    let page = pi.PageSize as u64;
    Some(PerfInfo {
        commit_total: pi.CommitTotal as u64 * page,
        commit_limit: pi.CommitLimit as u64 * page,
        cached: pi.SystemCache as u64 * page,
        kernel_paged: pi.KernelPaged as u64 * page,
        kernel_nonpaged: pi.KernelNonpaged as u64 * page,
        handles: pi.HandleCount,
        threads: pi.ThreadCount,
        processes: pi.ProcessCount,
    })
}

#[cfg(not(windows))]
pub fn perf_info() -> Option<PerfInfo> {
    None
}

/// Our own CPU time (100 ns units, kernel + user) and working set, read directly.
#[cfg(windows)]
pub fn self_times() -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    fn ft(f: FILETIME) -> u64 {
        ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
    }

    // SAFETY: pseudo-handle from GetCurrentProcess is always valid; out-params are initialised.
    unsafe {
        let h = GetCurrentProcess();
        let (mut c, mut e, mut k, mut u) = (
            FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
        );
        if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) == 0 {
            return None;
        }
        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let ws = if GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
            pmc.WorkingSetSize as u64
        } else {
            0
        };
        Some((ft(k) + ft(u), ws))
    }
}

#[cfg(not(windows))]
pub fn self_times() -> Option<(u64, u64)> {
    None
}

/// Ends a process. `Some(true)` when it was ended, `Some(false)` when Windows refused, and
/// `None` when there is no such process.
#[cfg(windows)]
pub fn terminate(pid: u32) -> Option<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

    // SAFETY: the handle is checked before use and closed exactly once.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return if GetLastError() == ERROR_INVALID_PARAMETER { None } else { Some(false) };
        }
        let ok = TerminateProcess(h, 1) != 0;
        CloseHandle(h);
        Some(ok)
    }
}

#[cfg(not(windows))]
pub fn terminate(_pid: u32) -> Option<bool> {
    Some(false)
}

/// Thread count per process ID, from one toolhelp snapshot of every thread.
#[cfg(windows)]
pub fn thread_counts() -> std::collections::HashMap<u32, u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };

    let mut map = std::collections::HashMap::new();
    // SAFETY: snapshot handle is checked and closed; THREADENTRY32 is initialised with its size.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return map;
        }
        let mut e: THREADENTRY32 = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        if Thread32First(snap, &mut e) != 0 {
            loop {
                *map.entry(e.th32OwnerProcessID).or_insert(0u32) += 1;
                if Thread32Next(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    map
}

#[cfg(not(windows))]
pub fn thread_counts() -> std::collections::HashMap<u32, u32> {
    Default::default()
}

/// System-wide disk throughput (reads plus writes, bytes per second) from the PDH
/// counter `PhysicalDisk(_Total)\Disk Bytes/sec`. Rate counters need two samples,
/// so the first collection only primes the query.
#[cfg(windows)]
pub struct DiskRate {
    query: usize,
    counter: usize,
}

#[cfg(windows)]
impl DiskRate {
    pub fn new() -> Option<Self> {
        use windows_sys::Win32::System::Performance::{
            PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
            PdhOpenQueryW,
        };
        let path: Vec<u16> = r"\PhysicalDisk(_Total)\Disk Bytes/sec"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: PDH writes the handles on success; the query is closed on the failure path.
        unsafe {
            let mut query: PDH_HQUERY = std::mem::zeroed();
            let mut counter: PDH_HCOUNTER = std::mem::zeroed();
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
            Some(Self {
                query: query as usize,
                counter: counter as usize,
            })
        }
    }

    /// Bytes per second since the previous call, or None when PDH has no valid data.
    pub fn sample(&mut self) -> Option<f64> {
        use windows_sys::Win32::System::Performance::{
            PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE,
            PdhCollectQueryData, PdhGetFormattedCounterValue,
        };
        // SAFETY: the query and counter are opened in `new` and closed only in `drop`.
        unsafe {
            if PdhCollectQueryData(self.query as _) != 0 {
                return None;
            }
            let mut value: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
            let mut ty = 0u32;
            if PdhGetFormattedCounterValue(self.counter as _, PDH_FMT_DOUBLE, &mut ty, &mut value)
                != 0
            {
                return None;
            }
            if value.CStatus != PDH_CSTATUS_VALID_DATA && value.CStatus != PDH_CSTATUS_NEW_DATA {
                return None;
            }
            Some(value.Anonymous.doubleValue)
        }
    }
}

#[cfg(windows)]
impl Drop for DiskRate {
    fn drop(&mut self) {
        // SAFETY: the handle came from PdhOpenQueryW and is closed exactly once.
        unsafe {
            windows_sys::Win32::System::Performance::PdhCloseQuery(self.query as _);
        }
    }
}

#[cfg(not(windows))]
pub struct DiskRate;

#[cfg(not(windows))]
impl DiskRate {
    pub fn new() -> Option<Self> {
        None
    }
    pub fn sample(&mut self) -> Option<f64> {
        None
    }
}
