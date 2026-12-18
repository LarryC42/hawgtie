//! Everything that starts automatically: Run keys, Startup folders, and
//! logon/boot scheduled tasks, with the enabled/disabled state Windows
//! keeps in StartupApproved.

use std::path::PathBuf;
use std::process::Command;

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};

#[derive(Clone)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    /// Where it is started from, e.g. "Registry Run" or "Startup folder".
    pub source: &'static str,
    /// "User" for this account, "All users" for machine-wide entries.
    pub scope: &'static str,
    pub enabled: bool,
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const APPROVED_RUN: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_FOLDER: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
const WOW_RUN: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";

/// Windows marks a disabled startup entry with a first byte of 0x03 in StartupApproved.
fn approved(hive: &RegKey, approval_key: &str, name: &str) -> bool {
    match hive.open_subkey_with_flags(approval_key, KEY_READ) {
        Ok(k) => match k.get_raw_value(name) {
            Ok(v) => v.bytes.first() != Some(&0x03),
            Err(_) => true,
        },
        Err(_) => true,
    }
}

fn registry_items() -> Vec<StartupItem> {
    let mut out = Vec::new();
    let sets = [
        (HKEY_CURRENT_USER, RUN, APPROVED_RUN, "User", "Registry Run"),
        (HKEY_CURRENT_USER, RUN_ONCE, "", "User", "Registry RunOnce"),
        (
            HKEY_LOCAL_MACHINE,
            RUN,
            APPROVED_RUN,
            "All users",
            "Registry Run",
        ),
        (
            HKEY_LOCAL_MACHINE,
            RUN_ONCE,
            "",
            "All users",
            "Registry RunOnce",
        ),
        (
            HKEY_LOCAL_MACHINE,
            WOW_RUN,
            APPROVED_RUN,
            "All users",
            "Registry Run (32-bit)",
        ),
    ];
    for (hkey, path, approval, scope, source) in sets {
        let hive = RegKey::predef(hkey);
        let Ok(key) = hive.open_subkey_with_flags(path, KEY_READ) else {
            continue;
        };
        for (name, _) in key.enum_values().flatten() {
            let command: String = key.get_value(&name).unwrap_or_default();
            let enabled = approval.is_empty() || approved(&hive, approval, &name);
            out.push(StartupItem {
                name,
                command,
                source,
                scope,
                enabled,
            });
        }
    }
    out
}

fn folder_items() -> Vec<StartupItem> {
    let mut out = Vec::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let dirs: [(Option<PathBuf>, &'static str, &RegKey); 2] = [
        (
            std::env::var_os("APPDATA")
                .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Startup")),
            "User",
            &hkcu,
        ),
        (
            std::env::var_os("ProgramData")
                .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\StartUp")),
            "All users",
            &hklm,
        ),
    ];
    for (dir, scope, hive) in dirs {
        let Some(dir) = dir else { continue };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if file.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let enabled = approved(hive, APPROVED_FOLDER, &file);
            out.push(StartupItem {
                name: file.trim_end_matches(".lnk").to_string(),
                command: e.path().display().to_string(),
                source: "Startup folder",
                scope,
                enabled,
            });
        }
    }
    out
}

/// Turns a Run-key or Startup-folder entry on or off, the way Task Manager does: a value in
/// StartupApproved (first byte 0x02 = enabled, 0x03 = disabled). Takes effect at the next sign-in.
/// Scheduled tasks and RunOnce entries have no such switch here.
pub fn set_enabled(item: &StartupItem, on: bool) -> Result<(), String> {
    let (hkey, approval) = match (item.scope, item.source) {
        ("User", "Registry Run") => (HKEY_CURRENT_USER, APPROVED_RUN),
        ("All users", "Registry Run" | "Registry Run (32-bit)") => {
            (HKEY_LOCAL_MACHINE, APPROVED_RUN)
        }
        ("User", "Startup folder") => (HKEY_CURRENT_USER, APPROVED_FOLDER),
        ("All users", "Startup folder") => (HKEY_LOCAL_MACHINE, APPROVED_FOLDER),
        _ => return Err("This kind of entry cannot be turned on or off here.".into()),
    };
    // Folder entries are keyed by file name, registry entries by value name.
    let name = if item.source == "Startup folder" {
        std::path::Path::new(&item.command)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .ok_or("No file name for this entry.")?
    } else {
        item.name.clone()
    };
    let (key, _) = RegKey::predef(hkey)
        .create_subkey(approval)
        .map_err(|e| format!("Could not open StartupApproved: {e}"))?;
    let mut bytes = vec![0u8; 12];
    bytes[0] = if on { 0x02 } else { 0x03 };
    if !on {
        // A disabled entry records when it was turned off, as a Windows FILETIME.
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let filetime = (secs + 11_644_473_600) * 10_000_000;
        bytes[4..12].copy_from_slice(&filetime.to_le_bytes());
    }
    key.set_raw_value(
        &name,
        &winreg::RegValue {
            vtype: winreg::enums::RegType::REG_BINARY,
            bytes: bytes.into(),
        },
    )
    .map_err(|e| format!("Could not write {name}: {e}"))
}

/// Registry and folder entries; cheap, so it can refresh often.
pub fn quick_items() -> Vec<StartupItem> {
    let mut v = registry_items();
    v.extend(folder_items());
    v
}

/// Scheduled tasks that start at logon or boot. Slow (runs schtasks), so the
/// caller should run it on a background thread.
#[cfg(windows)]
pub fn task_items() -> Vec<StartupItem> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(output) = Command::new("schtasks")
        .args(["/query", "/fo", "CSV", "/v"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut rows = parse_csv(&text).into_iter();
    let Some(header) = rows.next() else {
        return Vec::new();
    };
    let col = |name: &str| header.iter().position(|h| h == name);
    let (Some(ci_name), Some(ci_run), Some(ci_type), Some(ci_state)) = (
        col("TaskName"),
        col("Task To Run"),
        col("Schedule Type"),
        col("Scheduled Task State"),
    ) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for r in rows {
        let get = |i: usize| r.get(i).map(String::as_str).unwrap_or("");
        let kind = get(ci_type).to_lowercase();
        if !(kind.contains("logon") || kind.contains("startup") || kind.contains("boot")) {
            continue;
        }
        out.push(StartupItem {
            name: get(ci_name).trim_start_matches('\\').to_string(),
            command: get(ci_run).to_string(),
            source: "Scheduled task",
            scope: "User/System",
            enabled: !get(ci_state).eq_ignore_ascii_case("disabled"),
        });
    }
    out
}

#[cfg(not(windows))]
pub fn task_items() -> Vec<StartupItem> {
    Vec::new()
}

/// Minimal RFC 4180 CSV parser (quotes, doubled quotes, commas and newlines inside quotes).
fn parse_csv(s: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (true, _) => field.push(c),
            (false, '"') => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (false, _) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}
