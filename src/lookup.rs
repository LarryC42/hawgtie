//! Local checks on a file plus links to outside lookup sites.
//! Nothing here sends data by itself: a hash or a search term leaves the PC only
//! when the user clicks the matching button.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use sha2::{Digest, Sha256};

/// SHA-256 of a file, read in chunks so large binaries stay cheap.
pub fn sha256(path: &Path) -> std::io::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Authenticode status and signer, run locally through PowerShell.
#[cfg(windows)]
pub fn signature(path: &Path) -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let p = path.display().to_string().replace('\'', "''");
    let script = format!(
        "$s = Get-AuthenticodeSignature -LiteralPath '{p}'; \
         Write-Output (\"{{0}} | {{1}}\" -f $s.Status, $(if ($s.SignerCertificate) {{ $s.SignerCertificate.Subject }} else {{ '(no signer)' }}))"
    );
    match Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if s.is_empty() {
                String::from_utf8_lossy(&o.stderr).trim().to_string()
            } else {
                s
            }
        }
        Err(e) => format!("Could not run PowerShell: {e}"),
    }
}

#[cfg(not(windows))]
pub fn signature(_path: &Path) -> String {
    "Signature checks are Windows only".into()
}

pub fn virustotal_url(hash: &str) -> String {
    format!("https://www.virustotal.com/gui/file/{hash}")
}

/// Web search for what a program is. Only the file name is sent, never the path.
pub fn search_url(exe_name: &str) -> String {
    let mut q = String::new();
    for b in exe_name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' => q.push(b as char),
            _ => q.push_str(&format!("%{b:02X}")),
        }
    }
    format!("https://duckduckgo.com/?q=%22{q}%22+process+windows")
}
