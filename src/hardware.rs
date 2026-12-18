//! Hardware names and specs (manufacturer, model, speed), read once through WMI by a
//! PowerShell script. PowerShell takes a few seconds to start, so the caller runs `load`
//! on a background thread.

use serde_json::Value;

/// One line per device, ready to show.
#[derive(Default, Clone)]
pub struct Hardware {
    pub loaded: bool,
    pub cpu: Vec<String>,
    pub mem: Vec<String>,
    pub gpu: Vec<String>,
    pub disk: Vec<String>,
    pub net: Vec<String>,
}

const SCRIPT: &str = r#"
$c = Get-CimInstance Win32_Processor | Select-Object Name, Manufacturer, MaxClockSpeed, NumberOfCores, NumberOfLogicalProcessors
$m = Get-CimInstance Win32_PhysicalMemory | Select-Object Manufacturer, PartNumber, Capacity, Speed, ConfiguredClockSpeed
$g = Get-CimInstance Win32_VideoController | Select-Object Name, AdapterCompatibility, DriverVersion, AdapterRAM
$d = Get-CimInstance Win32_DiskDrive | Select-Object Model, Manufacturer, Size, InterfaceType, MediaType
$n = Get-CimInstance Win32_NetworkAdapter -Filter "PhysicalAdapter=True" | Select-Object Name, Manufacturer, Speed, NetConnectionID
[pscustomobject]@{ cpu = $c; mem = $m; gpu = $g; disk = $d; net = $n } | ConvertTo-Json -Depth 4 -Compress
"#;

/// Runs the WMI query and turns its answer into display lines. Empty on any failure.
pub fn load() -> Hardware {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(out) = out else {
        return Hardware::default();
    };
    let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) else {
        return Hardware::default();
    };
    let mut hw = Hardware {
        loaded: true,
        ..Default::default()
    };
    hw.cpu = devices(&v["cpu"])
        .iter()
        .map(|d| {
            format!(
                "{} · {} · {} cores, {} threads · up to {} MHz",
                text(d, "Name"),
                text(d, "Manufacturer"),
                num(d, "NumberOfCores"),
                num(d, "NumberOfLogicalProcessors"),
                num(d, "MaxClockSpeed"),
            )
        })
        .collect();
    hw.mem = devices(&v["mem"])
        .iter()
        .map(|d| {
            format!(
                "{} {} · {} · {} MT/s (configured {} MT/s)",
                text(d, "Manufacturer"),
                text(d, "PartNumber"),
                crate::ui::fmt_bytes(num(d, "Capacity")),
                num(d, "Speed"),
                num(d, "ConfiguredClockSpeed"),
            )
        })
        .collect();
    hw.gpu = devices(&v["gpu"])
        .iter()
        .map(|d| {
            format!(
                "{} · {} · driver {} · {} memory",
                text(d, "Name"),
                text(d, "AdapterCompatibility"),
                text(d, "DriverVersion"),
                crate::ui::fmt_bytes(num(d, "AdapterRAM")),
            )
        })
        .collect();
    hw.disk = devices(&v["disk"])
        .iter()
        .map(|d| {
            format!(
                "{} · {} · {} · {} {}",
                text(d, "Model"),
                text(d, "Manufacturer"),
                crate::ui::fmt_bytes(num(d, "Size")),
                text(d, "InterfaceType"),
                text(d, "MediaType"),
            )
        })
        .collect();
    hw.net = devices(&v["net"])
        .iter()
        .map(|d| {
            format!(
                "{} · {} · {} Mb/s · connection \"{}\"",
                text(d, "Name"),
                text(d, "Manufacturer"),
                num(d, "Speed") / 1_000_000,
                text(d, "NetConnectionID"),
            )
        })
        .collect();
    hw
}

/// PowerShell writes one object as an object and several as an array; normalise to a list.
fn devices(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        Value::Null => Vec::new(),
        other => vec![other],
    }
}

fn text(d: &Value, key: &str) -> String {
    d.get(key)
        .and_then(|x| x.as_str())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "-".into())
}

/// Numbers come as JSON numbers, or as strings when they are too big for one.
fn num(d: &Value, key: &str) -> u64 {
    d.get(key)
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|t| t.parse().ok())))
        .unwrap_or(0)
}
