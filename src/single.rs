//! One window at a time: a second launch brings the first window forward and exits.

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND};
use windows_sys::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, ShowWindow,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// True when this is the only window. Otherwise the window already open is restored and
/// brought to the front, and the caller should exit.
///
/// The mark is per sign-in session, so each signed-in user can have their own window.
pub fn claim() -> bool {
    let name = wide("Local\\hawgtie.single-instance");
    // SAFETY: the name is a valid NUL-terminated string. The handle is kept open on purpose
    // for the life of the process, which is what holds the mark.
    let already = unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !handle.is_null() && GetLastError() == ERROR_ALREADY_EXISTS
    };
    if !already {
        return true;
    }
    // The first window may still be opening, so look for it for a couple of seconds.
    for _ in 0..20 {
        if let Some(window) = find_window() {
            // SAFETY: `window` is a window handle that was valid a moment ago; these calls
            // fail harmlessly if it has gone.
            unsafe {
                ShowWindow(window, if IsIconic(window) != 0 { SW_RESTORE } else { SW_SHOW });
                SetForegroundWindow(window);
            }
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// The visible top-level window titled "hawgtie" that belongs to another copy of this
/// program. The title alone is not enough: a folder window can have the same one.
fn find_window() -> Option<HWND> {
    let title = wide("hawgtie");
    let me = std::env::current_exe().ok()?;
    let my_name = me.file_name()?.to_string_lossy().to_lowercase();
    let mut after: HWND = std::ptr::null_mut();
    loop {
        // SAFETY: the title is NUL-terminated, and `after` is null or a handle this
        // function returned.
        let window = unsafe { FindWindowExW(std::ptr::null_mut(), after, std::ptr::null(), title.as_ptr()) };
        if window.is_null() {
            return None;
        }
        after = window;
        let mut pid = 0u32;
        // SAFETY: `window` came from FindWindowExW and `pid` is a valid place to write.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        // SAFETY: `window` is a window handle.
        let visible = unsafe { IsWindowVisible(window) } != 0;
        if visible && pid != std::process::id() && image_name(pid).is_some_and(|n| n == my_name) {
            return Some(window);
        }
    }
}

/// The file name of a process's executable, in lower case.
fn image_name(pid: u32) -> Option<String> {
    // SAFETY: the buffer and its length are passed together, and the handle is closed.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_lowercase())
    }
}
