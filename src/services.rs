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
