<h1 align="center">
  <img src="hawgtie.ico" width="56" alt=""><br>
  hawgtie
</h1>

<p align="center"><b>Every runaway program, roped and tied.</b><br>
A Windows Task Manager replacement that shows more, asks less of your PC, and looks like it enjoys its job.</p>

![The Overview tab: a live 3D map of every running program around the PC's core, with cards for CPU, cores, GPU, network, memory, disk, services and startup](docs/img/readme/overview.png)

hawgtie is one small executable written in Rust with [egui](https://github.com/emilk/egui). It needs no installer and no background service, and nothing leaves your PC unless you press a button that says so.

## What you get

| Tab | What it is for |
|---|---|
| **Overview** | The whole PC on one screen. Every program is a body in a live 3D map: size is memory, colour is CPU, and its electrons speed up as it works. |
| **Processes** | Every process, with far more columns than Task Manager, a details panel, and local safety checks. |
| **Performance** | CPU, memory, GPU, disk and network graphs with real scales and the time of day on every grid line. |
| **Services** | Every Windows service: start, stop, restart, and jump to the process that hosts it. |
| **Startup** | Everything that starts when you sign in, from the registry, the Startup folders and scheduled tasks. |

## Overview

- **Type to filter.** The filter box is ready the moment the tab opens. Only matching programs stay on the map.
- **Arrow keys** move between programs. **Enter** opens the selected one in Processes with its details.
- **Point** at a program for its process count, memory and CPU. **Click** it to select, then show it in Processes or end it.
- **Drag** the map to turn it. The orbits pause while you point, so your target holds still.
- **Click a card** to open that part of the PC: CPU, each core, GPU, network, memory, disk, services or startup.

## Performance

![The Performance tab: a CPU graph with a percent scale and clock times, a bar of the programs using the CPU, and thumbnails for memory, GPU, disk and network](docs/img/readme/performance.png)

- Values up the side in the section's own unit: percent, gigabytes, or a rate such as MB/s.
- The time of day under each grid line, so you can say when a spike happened.
- A bar under the CPU, memory and disk graphs showing which programs are using that resource. Click a segment to go to the program.
- One graph per logical core, memory broken down by kind, and the model of each processor, disk, graphics card and network adapter.

## Processes

![The Processes tab: a sortable process list with a details panel underneath](docs/img/processes.png)

- Sort by any column, filter by name, path, command line or PID, and switch between your own processes and everyone's.
- Optional columns for threads, GPU use, GPU memory, disk rate, owner and more.
- A details panel for the selected process: command line, executable, parent and children.
- **Is this program safe?** Check the publisher's signature and compute the SHA-256 on your own PC. A VirusTotal lookup or a web search happens only when you press its button.
- **Freeze** (`Alt+F`) holds the list still while you read it.
- End a task with `Alt+Delete`, or right-click for a radial menu: end task, end the whole tree, open the file's folder, copy the path.
- The selected row stays where it is on screen while the list updates around it.

## Services and Startup

| | |
|---|---|
| ![The Services tab](docs/img/services.png) | ![The Startup tab](docs/img/startup.png) |

- **Services:** state, start type, account and hosting process for every service. Right-click to start, stop or restart one.
- **Startup:** enable or disable an entry, start or stop its program now, or open its location. A rocket in the process list marks programs that started at sign-in.

## Built-in help

Press `F1` for the full manual inside the app: eight tutorials from first look to advanced use, and a reference page for every feature. The same pages are in this repository.

- [Welcome](docs/index.md)
- **Tutorials:** [first five minutes](docs/tutorials/01-first-look.md) · [stop a runaway program](docs/tutorials/02-runaway-program.md) · [find what is slowing your PC](docs/tutorials/03-what-is-slow.md) · [is this program safe?](docs/tutorials/04-is-it-safe.md) · [faster startup](docs/tutorials/05-faster-startup.md) · [services](docs/tutorials/06-services.md) · [keyboard only](docs/tutorials/07-keyboard-only.md) · [use it from Claude](docs/tutorials/08-claude-mcp.md)
- **Reference:** [window](docs/reference/window.md) · [overview](docs/reference/overview.md) · [processes](docs/reference/processes.md) · [details and safety checks](docs/reference/details.md) · [performance](docs/reference/performance.md) · [services](docs/reference/services.md) · [startup](docs/reference/startup.md) · [shortcuts](docs/reference/shortcuts.md) · [MCP server](docs/reference/mcp.md) · [privacy and limits](docs/reference/privacy.md) · [licenses](docs/reference/licenses.md)

![The About box: a wrangler ropes a runaway program](docs/img/about.png)

## Privacy

- hawgtie makes no network connection on its own.
- Signature checks and file hashes run on your PC.
- A VirusTotal lookup sends only the file's SHA-256. A web search sends only the program's name. Each happens only when you press its button, and opens in your browser.

Details are in [privacy and limits](docs/reference/privacy.md).

## Light on resources

- It samples only at the speed you choose (0.5 s to 5 s) and collects only what the visible tab needs.
- Minimized, it stops sampling and stops drawing.
- Lists lay out only the rows on screen.
- On the test machine it uses about 110 MB of memory and under 1% of the processor, and shows its own use in the status bar so you can check.

## Build and run

You need Windows 10 or 11 and the [Rust toolchain](https://rustup.rs).

```powershell
cargo build --release
```

```powershell
.\target\release\hawgtie.exe
```

`build.cmd` does the same and copies `hawgtie.exe` to the project root.

hawgtie keeps one window open. Starting it again brings the window you already have to the front.

### Start-up options

| Option | Does |
|---|---|
| `--theme light` or `--theme dark` | Starts in that theme. |
| `--tab overview`, `processes`, `performance`, `services` or `startup` | Opens on that tab. `performance:memory` opens a section of Performance. |
| `--mcp` | Runs as an MCP server with no window. |
| `--mcp --show` | Runs as an MCP server and shows the window. |

## Use it from an AI assistant

The same executable is a read-only [MCP](https://modelcontextprotocol.io) server, so an assistant such as Claude can answer "what is using my memory?" from live data.

```powershell
.\target\release\hawgtie.exe --mcp
```

It can list processes, services and startup entries, summarise the system, and check a file's signature and hash. It cannot end a process or change a setting. See the [MCP reference](docs/reference/mcp.md).

## Limits

- Per-process network use is not shown. Windows only provides it through tracing that needs administrator rights.
- Protected system processes cannot be ended. hawgtie reports that access was denied.
- `Ctrl+Shift+Esc` still opens the built-in Task Manager. Windows reserves that shortcut.

## Credits

Built with [egui](https://github.com/emilk/egui), [sysinfo](https://github.com/GuillaumeGomez/sysinfo) and [Phosphor Icons](https://phosphoricons.com). The About box photographs were made with AI. Every component and its licence is listed in [licenses](docs/reference/licenses.md).
