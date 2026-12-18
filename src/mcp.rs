//! Headless MCP server (stdio, newline-delimited JSON-RPC 2.0) exposing the same
//! data as the window: processes, details, services, startup items and local checks.
//! Nothing here kills processes or changes system settings.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::lookup;
use crate::sampler::{ProcRow, Sampler};
use crate::services;
use crate::startup;
use crate::ui::{fmt_bytes, fmt_duration};

const PROTOCOL: &str = "2024-11-05";

pub fn run() {
    let mut sampler = Sampler::new();
    // One warm-up pass so CPU and disk rates have a baseline for the first call.
    sampler.sample_base();
    sampler.sample_processes();
    std::thread::sleep(Duration::from_millis(800));

    let stdin = io::stdin();
    let stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                write(
                    &stdout,
                    &json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":e.to_string()}}),
                );
                continue;
            }
        };
        let method = msg["method"].as_str().unwrap_or("");
        let id = msg.get("id").cloned();
        let reply = match method {
            "initialize" => Some(json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "taskmonitor", "version": env!("CARGO_PKG_VERSION")}
            })),
            "ping" => Some(json!({})),
            "tools/list" => Some(json!({"tools": tools()})),
            "tools/call" => Some(call(&mut sampler, &msg["params"])),
            _ => None,
        };
        // Notifications carry no id and get no reply.
        let Some(id) = id else { continue };
        let response = match reply {
            Some(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            None => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":format!("unknown method: {method}")}})
            }
        };
        write(&stdout, &response);
    }
}

fn write(stdout: &io::Stdout, v: &Value) {
    let mut out = stdout.lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn tool(name: &str, description: &str, props: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": props, "required": required}
    })
}

fn tools() -> Value {
    json!([
        tool(
            "system_summary",
            "CPU, memory, uptime and process totals for this PC.",
            json!({}),
            &[]
        ),
        tool(
            "list_processes",
            "Processes with CPU %, memory, GPU %, GPU memory, disk rates, threads, child count, user and path.",
            json!({
                "sort": {"type": "string", "enum": ["cpu", "memory", "gpu", "gpu_memory", "disk", "threads"]},
                "limit": {"type": "integer", "description": "default 50"},
                "filter": {"type": "string", "description": "matches name, path or command line"}
            }),
            &[]
        ),
        tool(
            "process_details",
            "Everything known about one process: command line, current directory, executable, parent, child processes, I/O totals.",
            json!({"pid": {"type": "integer"}}),
            &["pid"]
        ),
        tool(
            "check_signature",
            "Authenticode status and signer of a process's executable. Runs locally on this PC.",
            json!({"pid": {"type": "integer"}}),
            &["pid"]
        ),
        tool(
            "hash_file",
            "SHA-256 of a process's executable, plus the VirusTotal URL for that hash. Computed locally; VirusTotal is not contacted.",
            json!({"pid": {"type": "integer"}}),
            &["pid"]
        ),
        tool(
            "search_url",
            "Web search URL for what a program is, built from its file name only. The URL is returned, not fetched.",
            json!({"name": {"type": "string"}}),
            &["name"]
        ),
        tool(
            "list_services",
            "Windows services with state, start type, PID, account and binary path.",
            json!({"filter": {"type": "string"}}),
            &[]
        ),
        tool(
            "list_startup",
            "Autostart entries: Run keys, RunOnce, Startup folders and logon/boot scheduled tasks, with enabled state.",
            json!({"include_tasks": {"type": "boolean", "description": "default true; scheduled tasks take a few seconds"}}),
            &[]
        ),
    ])
}

fn call(sampler: &mut Sampler, params: &Value) -> Value {
    let name = params["name"].as_str().unwrap_or("");
    match dispatch(sampler, name, &params["arguments"]) {
        Ok(v) => json!({
            "content": [{"type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default()}],
            "isError": false
        }),
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

fn pid_arg(a: &Value) -> Result<u32, String> {
    a["pid"]
        .as_u64()
        .map(|p| p as u32)
        .ok_or_else(|| "pid is required".to_string())
}

fn find(s: &Sampler, pid: u32) -> Result<&ProcRow, String> {
    s.procs
        .iter()
        .find(|r| r.pid == pid)
        .ok_or_else(|| format!("no process with pid {pid}"))
}

fn dispatch(s: &mut Sampler, name: &str, a: &Value) -> Result<Value, String> {
    match name {
        "system_summary" => {
            s.sample_base();
            Ok(json!({
                "cpu_percent": s.cpu_total,
                "logical_cores": s.cores,
                "cpu": s.cpu_brand,
                "memory_used": fmt_bytes(s.mem_used),
                "memory_total": fmt_bytes(s.mem_total),
                "uptime": fmt_duration(s.uptime),
                "processes": s.perf.processes,
                "threads": s.perf.threads,
                "handles": s.perf.handles,
                "os": s.os,
                "host": s.host,
            }))
        }
        "list_processes" => {
            s.sample_base();
            s.sample_processes();
            let filter = a["filter"].as_str().unwrap_or("").to_lowercase();
            let sort = a["sort"].as_str().unwrap_or("cpu");
            let limit = a["limit"].as_u64().unwrap_or(50) as usize;
            let mut rows: Vec<&ProcRow> = s
                .procs
                .iter()
                .filter(|r| {
                    filter.is_empty()
                        || r.name.to_lowercase().contains(&filter)
                        || r.path.to_lowercase().contains(&filter)
                        || r.cmd.to_lowercase().contains(&filter)
                })
                .collect();
            rows.sort_by(|x, y| {
                let key = |r: &ProcRow| match sort {
                    "memory" => r.mem as f64,
                    "gpu" => r.gpu.unwrap_or(0.0) as f64,
                    "gpu_memory" => r.gpu_mem.unwrap_or(0) as f64,
                    "disk" => r.disk_read + r.disk_write,
                    "threads" => r.threads as f64,
                    _ => r.cpu as f64,
                };
                key(y)
                    .partial_cmp(&key(x))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            rows.truncate(limit);
            Ok(Value::Array(
                rows.into_iter().map(|r| row_json(r, false)).collect(),
            ))
        }
        "process_details" => {
            s.sample_base();
            s.sample_processes();
            let pid = pid_arg(a)?;
            let p = find(s, pid)?;
            let mut v = row_json(p, true);
            let parent = p.parent.and_then(|pp| s.procs.iter().find(|r| r.pid == pp));
            v["parent_name"] = json!(parent.map(|r| r.name.clone()));
            let kids: Vec<Value> = s
                .procs
                .iter()
                .filter(|r| r.parent == Some(pid))
                .map(|r| json!({"pid": r.pid, "name": r.name}))
                .collect();
            v["child_processes"] = Value::Array(kids);
            Ok(v)
        }
        "check_signature" => {
            s.sample_processes();
            let path = find(s, pid_arg(a)?)?.path.clone();
            if path.is_empty() {
                return Err("no executable path (protected process or exited)".into());
            }
            Ok(json!({"path": path, "signature": lookup::signature(Path::new(&path))}))
        }
        "hash_file" => {
            s.sample_processes();
            let path = find(s, pid_arg(a)?)?.path.clone();
            if path.is_empty() {
                return Err("no executable path (protected process or exited)".into());
            }
            let hash = lookup::sha256(Path::new(&path))
                .map_err(|e| format!("could not read the file: {e}"))?;
            Ok(
                json!({"path": path, "sha256": hash, "virustotal_url": lookup::virustotal_url(&hash)}),
            )
        }
        "search_url" => {
            let name = a["name"].as_str().ok_or("name is required")?;
            Ok(json!({"url": lookup::search_url(name)}))
        }
        "list_services" => {
            let filter = a["filter"].as_str().unwrap_or("").to_lowercase();
            let list: Vec<Value> = services::list()
                .into_iter()
                .filter(|s| {
                    filter.is_empty()
                        || s.name.to_lowercase().contains(&filter)
                        || s.display.to_lowercase().contains(&filter)
                        || s.binary.to_lowercase().contains(&filter)
                })
                .map(|s| {
                    json!({
                        "name": s.name,
                        "display_name": s.display,
                        "state": s.state,
                        "start_type": s.start_type,
                        "pid": if s.pid == 0 { Value::Null } else { json!(s.pid) },
                        "account": s.account,
                        "binary": s.binary,
                    })
                })
                .collect();
            Ok(Value::Array(list))
        }
        "list_startup" => {
            let mut items = startup::quick_items();
            if a["include_tasks"].as_bool().unwrap_or(true) {
                items.extend(startup::task_items());
            }
            Ok(Value::Array(
                items
                    .into_iter()
                    .map(|i| json!({"name": i.name, "enabled": i.enabled, "started_by": i.source, "scope": i.scope, "command": i.command}))
                    .collect(),
            ))
        }
        other => Err(format!("unknown tool: {other}")),
    }
}

fn row_json(p: &ProcRow, detailed: bool) -> Value {
    let mut v = json!({
        "pid": p.pid,
        "parent": p.parent,
        "name": p.name,
        "user": p.user,
        "status": p.status,
        "threads": p.threads,
        "children": p.children,
        "cpu_percent": format!("{:.1}", p.cpu).parse::<f64>().unwrap_or(0.0),
        "memory": fmt_bytes(p.mem),
        "memory_bytes": p.mem,
        "gpu_percent": p.gpu,
        "gpu_memory_bytes": p.gpu_mem,
        "disk_read_per_s": p.disk_read.round(),
        "disk_write_per_s": p.disk_write.round(),
        "runtime": fmt_duration(p.run_time),
        "path": p.path,
    });
    if detailed {
        v["command_line"] = json!(p.cmd);
        v["current_directory"] = json!(p.cwd);
        v["virtual_memory_bytes"] = json!(p.vmem);
        v["disk_read_total_bytes"] = json!(p.total_read);
        v["disk_write_total_bytes"] = json!(p.total_written);
    }
    v
}
