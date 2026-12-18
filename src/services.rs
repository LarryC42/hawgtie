//! Windows services, read through the Service Control Manager (read-only).

#[derive(Clone)]
pub struct ServiceInfo {
    pub name: String,
    pub display: String,
    pub state: &'static str,
    pub start_type: &'static str,
    /// Process hosting the service, 0 when it is not running.
    pub pid: u32,
    pub binary: String,
    pub account: String,
}

#[cfg(windows)]
pub fn list() -> Vec<ServiceInfo> {
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, ENUM_SERVICE_STATUS_PROCESSW, EnumServicesStatusExW, OpenSCManagerW,
        SC_ENUM_PROCESS_INFO,
    };

    const SC_MANAGER_CONNECT_ENUM: u32 = 0x0001 | 0x0004;
    const SERVICE_WIN32: u32 = 0x30;
    const SERVICE_STATE_ALL: u32 = 0x3;
    const SERVICE_QUERY_CONFIG: u32 = 0x0001;
    const ERROR_MORE_DATA: u32 = 234;

    let mut out = Vec::new();
    // SAFETY: every pointer passed points to a buffer we own and sized as the API asks.
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT_ENUM);
        if scm.is_null() {
            return out;
        }

        // Enumerate, growing the buffer until the whole list fits.
        let mut size: u32 = 256 * 1024;
        let mut buf: Vec<u64>;
        let (mut needed, mut count, mut resume) = (0u32, 0u32, 0u32);
        loop {
            buf = vec![0u64; (size as usize).div_ceil(8)];
            let ok = EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr() as *mut u8,
                size,
                &mut needed,
                &mut count,
                &mut resume,
                std::ptr::null(),
            );
            if ok != 0 {
                break;
            }
            // Only "more data" is retryable; anything else means no list.
            let err = windows_sys::Win32::Foundation::GetLastError();
            if err != ERROR_MORE_DATA || needed == 0 {
                CloseServiceHandle(scm);
                return out;
            }
            size = needed + 1024;
        }

        let entries = buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
        for i in 0..count as usize {
            let e = &*entries.add(i);
            let name = wide_to_string(e.lpServiceName);
            let display = wide_to_string(e.lpDisplayName);
            let st = &e.ServiceStatusProcess;
            let (binary, start_type, account) = query_config(scm, &name, SERVICE_QUERY_CONFIG);
            out.push(ServiceInfo {
                name,
                display,
                state: state_name(st.dwCurrentState),
                start_type,
                pid: st.dwProcessId,
                binary,
                account,
            });
        }
        CloseServiceHandle(scm);
    }
    out.sort_by_key(|a| a.display.to_lowercase());
    out
}

#[cfg(windows)]
unsafe fn query_config(
    scm: windows_sys::Win32::System::Services::SC_HANDLE,
    name: &str,
    access: u32,
) -> (String, &'static str, String) {
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW,
    };
    let wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let svc = OpenServiceW(scm, wname.as_ptr(), access);
        if svc.is_null() {
            return (String::new(), "Unknown", String::new());
        }
        let mut needed = 0u32;
        QueryServiceConfigW(svc, std::ptr::null_mut(), 0, &mut needed);
        let mut buf = vec![0u64; (needed as usize).div_ceil(8).max(1)];
        let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        let result = if QueryServiceConfigW(svc, cfg, needed, &mut needed) != 0 {
            let c = &*cfg;
            (
                wide_to_string(c.lpBinaryPathName),
                start_name(c.dwStartType),
                wide_to_string(c.lpServiceStartName),
            )
        } else {
            (String::new(), "Unknown", String::new())
        };
        CloseServiceHandle(svc);
        result
    }
}

#[cfg(windows)]
unsafe fn wide_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0;
    unsafe {
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}

fn state_name(s: u32) -> &'static str {
    match s {
        1 => "Stopped",
        2 => "Start pending",
        3 => "Stop pending",
        4 => "Running",
        5 => "Continue pending",
        6 => "Pause pending",
        7 => "Paused",
        _ => "Unknown",
    }
}

fn start_name(s: u32) -> &'static str {
    match s {
        0 => "Boot",
        1 => "System",
        2 => "Automatic",
        3 => "Manual",
        4 => "Disabled",
        _ => "Unknown",
    }
}

#[cfg(not(windows))]
pub fn list() -> Vec<ServiceInfo> {
    Vec::new()
}

/// A control action on a service, from the buttons or the F-key shortcuts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Start,
    Stop,
    Pause,
    Resume,
    Restart,
}

impl Op {
    fn done(self) -> &'static str {
        match self {
            Op::Start => "Started",
            Op::Stop => "Stopped",
            Op::Pause => "Paused",
            Op::Resume => "Resumed",
            Op::Restart => "Restarted",
        }
    }
}

/// Runs a control action on one service. Most services need administrator rights.
#[cfg(windows)]
pub fn control(name: &str, op: Op) -> Result<String, String> {
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT,
        SERVICE_PAUSE_CONTINUE, SERVICE_QUERY_STATUS, SERVICE_START, SERVICE_STOP,
    };
    let wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: every handle is null-checked before use and closed on every path.
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Err(format!(
                "cannot reach the service manager ({})",
                std::io::Error::last_os_error()
            ));
        }
        let access = SERVICE_START | SERVICE_STOP | SERVICE_PAUSE_CONTINUE | SERVICE_QUERY_STATUS;
        let svc = OpenServiceW(scm, wname.as_ptr(), access);
        if svc.is_null() {
            let e = std::io::Error::last_os_error();
            CloseServiceHandle(scm);
            return Err(format!(
                "cannot open the service ({e}). Run hawgtie as administrator."
            ));
        }
        let result = run_op(svc, op);
        CloseServiceHandle(svc);
        CloseServiceHandle(scm);
        result.map(|_| format!("{} {name}.", op.done()))
    }
}

#[cfg(windows)]
unsafe fn run_op(
    svc: windows_sys::Win32::System::Services::SC_HANDLE,
    op: Op,
) -> Result<(), String> {
    use windows_sys::Win32::System::Services::{
        SERVICE_CONTROL_CONTINUE, SERVICE_CONTROL_PAUSE,
    };
    unsafe {
        match op {
            Op::Start => start(svc),
            Op::Stop => stop(svc),
            Op::Pause => send(svc, SERVICE_CONTROL_PAUSE),
            Op::Resume => send(svc, SERVICE_CONTROL_CONTINUE),
            Op::Restart => {
                stop(svc)?;
                start(svc)
            }
        }
    }
}

#[cfg(windows)]
unsafe fn send(svc: windows_sys::Win32::System::Services::SC_HANDLE, control: u32) -> Result<(), String> {
    use windows_sys::Win32::System::Services::{ControlService, SERVICE_STATUS};
    let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { ControlService(svc, control, &mut st) } == 0 {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
unsafe fn start(svc: windows_sys::Win32::System::Services::SC_HANDLE) -> Result<(), String> {
    use windows_sys::Win32::System::Services::StartServiceW;
    const ERROR_SERVICE_ALREADY_RUNNING: i32 = 1056;
    if unsafe { StartServiceW(svc, 0, std::ptr::null()) } != 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    if e.raw_os_error() == Some(ERROR_SERVICE_ALREADY_RUNNING) {
        Ok(())
    } else {
        Err(e.to_string())
    }
}

#[cfg(windows)]
unsafe fn stop(svc: windows_sys::Win32::System::Services::SC_HANDLE) -> Result<(), String> {
    use windows_sys::Win32::System::Services::{SERVICE_CONTROL_STOP, SERVICE_STOPPED};
    if unsafe { current_state(svc) } == Some(SERVICE_STOPPED) {
        return Ok(());
    }
    unsafe { send(svc, SERVICE_CONTROL_STOP)? };
    // Wait up to 30 s for the service to finish stopping.
    for _ in 0..120 {
        if unsafe { current_state(svc) } == Some(SERVICE_STOPPED) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err("it did not stop within 30 seconds".into())
}

#[cfg(windows)]
unsafe fn current_state(svc: windows_sys::Win32::System::Services::SC_HANDLE) -> Option<u32> {
    use windows_sys::Win32::System::Services::{
        QueryServiceStatusEx, SC_STATUS_PROCESS_INFO, SERVICE_STATUS_PROCESS,
    };
    let mut sp: SERVICE_STATUS_PROCESS = unsafe { std::mem::zeroed() };
    let mut needed = 0u32;
    let ok = unsafe {
        QueryServiceStatusEx(
            svc,
            SC_STATUS_PROCESS_INFO,
            &mut sp as *mut SERVICE_STATUS_PROCESS as *mut u8,
            std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut needed,
        )
    };
    (ok != 0).then_some(sp.dwCurrentState)
}

#[cfg(not(windows))]
pub fn control(_name: &str, _op: Op) -> Result<String, String> {
    Err("service control is only available on Windows".into())
}
