# Task Monitor

A lightweight Windows task manager replacement written in Rust with egui (eframe, glow renderer).

## Build and run

```powershell
cargo build --release
.\target\release\taskmonitor.exe
```

## What it shows

**Processes**
- Name, PID, parent PID, status, CPU %, working set, virtual size, disk read/s and write/s, runtime, user, full path.
- Search by name, path, command line or PID. Sort by any column. Tree view shows parent/child hierarchy.
- Hover a name for its full command line. Rows at or above 20% / 50% CPU are coloured.
- Right-click or toolbar: End task, End process tree, Open file location, Copy path, Copy command line. Delete key ends the selected task.

**Performance**
- CPU: overall graph, one graph per logical core, model, base clock.
- Memory: in use, available, cached, committed / limit, paged and non-paged kernel pools, free, swap.
- Network: per-interface receive/send graphs and rates, totals, error counts.
- Disks: per-volume capacity, file system, SSD/HDD.
- System line: OS, host, uptime, process/thread/handle counts.

**Footer** on every tab: machine CPU, memory, process count, threads, handles, uptime, and this monitor's own CPU and memory.

## Resource design

- Samples only at the chosen interval (0.5 s, 1 s, 2 s, 5 s). The repaint is scheduled for the next sample, so the app is otherwise idle.
- The full process list is only collected while the Processes tab is visible.
- Minimized: no sampling and no scheduled repaints.
- Table rows are virtualised: only visible rows are laid out.
- Own CPU and memory are read with two Win32 calls, not by enumerating processes.
- Release profile: thin LTO, one codegen unit, stripped, abort on panic.
- Uses the glow (OpenGL) renderer. eframe's default wgpu backend used about 280 MB for an empty window on the test machine; glow used about 130 MB.

## Limitations

- Per-process GPU, GPU memory, network, and thread counts are not shown. The data sources (sysinfo, Win32 basics) don't expose them cheaply; they would need ETW/PDH/DXGI.
- No Services or Startup tabs yet.
- Windows reports every process status as "Runnable" through sysinfo, so that column is not very informative.
- Protected system processes cannot be ended; the app reports access denied.
- It does not replace the Ctrl+Shift+Esc shortcut. Windows binds that to the built-in Task Manager.

## Use it from an AI assistant (MCP)

The same binary runs as a headless MCP server over stdin/stdout:

```powershell
.\target\release\taskmonitor.exe --mcp          # server only, no window
.\target\release\taskmonitor.exe --mcp --show   # server and the window
```

The project's `.mcp.json` registers it for Claude Code. Tools:

- `system_summary`, `list_processes` (sort by CPU, memory, GPU, GPU memory, disk or threads), `process_details` (command line, current directory, executable, parent, children, I/O totals)
- `check_signature` and `hash_file` run locally on the executable. `hash_file` returns a VirusTotal URL but does not contact VirusTotal.
- `search_url` returns a web search URL from the file name only. Nothing is fetched.
- `list_services`, `list_startup`

The MCP server does not kill processes or change settings.

## Process and startup details (added)

- Per process: threads, child count, GPU engine %, GPU dedicated memory, current directory, lifetime disk totals. Optional columns from the Columns menu.
- Details panel for the selected process: command line, executable path, parent, children, and buttons to open the file location, check the Authenticode signature, compute SHA-256, open a VirusTotal lookup for that hash, or search the web for the program name.
- Services tab: all Windows services (read-only) with state, start type, PID, account and binary path.
- Startup tab: Run and RunOnce keys (user and machine), Startup folders, and logon/boot scheduled tasks, with the enabled state from StartupApproved.

Not available: per-process network throughput needs ETW tracing (admin), so it is not shown. Status is always "Runnable" because sysinfo does not expose the real thread state on Windows.
