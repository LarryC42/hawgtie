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
    /// For a shortcut, the program it starts; empty otherwise.
    pub target: String,
}

impl StartupItem {
    /// The program to look for when judging whether the entry is running.
    pub fn program(&self) -> &str {
        if self.target.is_empty() { &self.command } else { &self.target }
    }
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
                target: String::new(),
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
                target: if file.to_lowercase().ends_with(".lnk") { lnk_target(&e.path()).unwrap_or_default() } else { String::new() },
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
            target: String::new(),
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

/// The Startup folder of this account, where Windows starts its contents at sign-in.
pub fn user_startup_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
}

/// Adds a dropped file to this account's Startup folder. Shortcuts and links are copied as they
/// are; programs and scripts get a new shortcut that runs them from their own folder. Returns the
/// name of the new entry.
#[cfg(windows)]
pub fn add_to_startup(src: &std::path::Path) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let dir = user_startup_dir().ok_or("The Startup folder could not be found.")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not open the Startup folder: {e}"))?;
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .ok_or("This item has no name.")?;
    let ext = src
        .extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    // Never overwrite an entry that is already there: "Name (2).lnk", "Name (3).lnk", ...
    let free = |ext: &str| {
        (1..)
            .map(|n| {
                if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") }
            })
            .map(|f| dir.join(f))
            .find(|p| !p.exists())
            .expect("an unused name exists")
    };

    match ext.as_str() {
        "lnk" | "url" => {
            let target = free(&ext);
            std::fs::copy(src, &target).map_err(|e| format!("Could not copy {stem}: {e}"))?;
            Ok(target.file_stem().unwrap_or_default().to_string_lossy().into_owned())
        }
        "exe" | "bat" | "cmd" => {
            let target = free("lnk");
            // Paths go through environment variables so no quoting is needed.
            let script = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:HW_LNK);\
                $s.TargetPath=$env:HW_SRC;$s.WorkingDirectory=Split-Path -Parent $env:HW_SRC;\
                $s.Save()";
            let out = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .env("HW_LNK", &target)
                .env("HW_SRC", src)
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("Could not run PowerShell: {e}"))?;
            if !out.status.success() || !target.exists() {
                return Err(format!(
                    "Could not create a shortcut for {stem}: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            Ok(target.file_stem().unwrap_or_default().to_string_lossy().into_owned())
        }
        _ => Err(format!(
            "{stem} is not a program, script or shortcut, so it cannot start at sign-in."
        )),
    }
}

#[cfg(not(windows))]
pub fn add_to_startup(_src: &std::path::Path) -> Result<String, String> {
    Err("Startup items are only supported on Windows.".into())
}

/// The program a Windows shortcut (.lnk) starts, read from its LinkInfo block: the local base
/// path followed by the common path suffix. None when the file is not a shortcut or points at
/// something with no local path (e.g. a network share).
pub fn lnk_target(path: &std::path::Path) -> Option<String> {
    let b = std::fs::read(path).ok()?;
    // Header: size 0x4C, CLSID 00021401-0000-0000-C000-000000000046.
    if b.len() < 0x4C || u32::from_le_bytes(b[0..4].try_into().ok()?) != 0x4C {
        return None;
    }
    let flags = u32::from_le_bytes(b[0x14..0x18].try_into().ok()?);
    let u32_at = |o: usize| -> Option<usize> {
        Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?) as usize)
    };
    let mut pos = 0x4C;
    if flags & 0x1 != 0 {
        // HasLinkTargetIDList: skip the item ID list.
        pos += 2 + u16::from_le_bytes(b.get(pos..pos + 2)?.try_into().ok()?) as usize;
    }
    if flags & 0x2 == 0 {
        return None;
    }
    let li = pos;
    let li_size = u32_at(li)?;
    let header = u32_at(li + 4)?;
    if u32_at(li + 8)? & 0x1 == 0 {
        return None; // no local base path
    }
    let end = li.checked_add(li_size)?;
    // Text at li+off, up to its terminator (UTF-16 or ANSI).
    let read = |off: usize, wide: bool| -> Option<String> {
        let start = li.checked_add(off)?;
        let bytes = b.get(start..end)?;
        Some(if wide {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            let s: Vec<u8> = bytes.iter().copied().take_while(|&c| c != 0).collect();
            String::from_utf8_lossy(&s).into_owned()
        })
    };
    // Header 0x24 or more carries Unicode offsets; prefer them when present.
    let (base, suffix) = if header >= 0x24 && u32_at(li + 28)? != 0 {
        let suffix_off = if u32_at(li + 32)? != 0 { u32_at(li + 32)? } else { u32_at(li + 24)? };
        (read(u32_at(li + 28)?, true)?, read(suffix_off, true).unwrap_or_default())
    } else {
        (read(u32_at(li + 16)?, false)?, read(u32_at(li + 24)?, false).unwrap_or_default())
    };
    Some(format!("{base}{suffix}"))
}
