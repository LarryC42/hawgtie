# Startup

The Startup tab gathers everything set to start by itself when Windows starts or you sign in. Programs put themselves here to be ready sooner, and each one makes signing in a little slower.

![The Startup tab](../img/startup.png)

## Where entries come from

| Started by | What it is |
|---|---|
| **Registry Run** | The usual place programs register to start at sign-in. |
| **Registry Run (32-bit)** | The same, for 32-bit programs. |
| **Registry RunOnce** | Runs once at the next sign-in, then removes itself. Installers use it. |
| **Startup folder** | Shortcuts in the Start menu's Startup folder. |
| Scheduled tasks | Tasks set to run at sign-in or when Windows starts. |

**Scope** tells you whether an entry applies to your account only (**User**) or to everyone who uses the PC (**All users**).

To add a program, drag its file (`.exe`, `.bat`, `.cmd`, `.lnk` or `.url`) from File Explorer onto the Startup tab. A shortcut is added to your Startup folder, so it starts at your next sign-in. Shortcuts and links are copied as they are; programs and scripts get a new shortcut that runs them from their own folder.

Scheduled tasks take a few seconds to read. A spinner shows while they load, and they refresh every minute.

## Columns

| Column | Meaning |
|---|---|
| **Name** | The entry's name. |
| **State** | **Running** if its program is running now, **Stopped** if not. A dash means hawgtie cannot tell, which is the case for shortcuts. |
| **Enabled** | **Yes** if it will start at the next sign-in. |
| **Started by**, **Scope** | Where it is registered, and for whom. |
| **Command** | What it runs. |

Every column has a filter box. `Tab` moves between them and `Esc` clears them.

## Actions

Select an entry with a click or the arrow keys.

| Action | Shortcut | What it does |
|---|---|---|
| **Enable / Disable at sign-in** | `Ctrl+Shift+E` | Switches whether it starts at the next sign-in. |
| **Start now** | `Ctrl+Shift+S` | Runs its command now. |
| **Stop now** | `Ctrl+Shift+X` | Ends its running process. |
| **Open its process** | `Enter` or double-click | For a running entry, jumps to it in the Processes tab. |
| **Refresh** | `F5` | Reads everything again. |

Disabling an entry does not delete it or stop the program if it is already running. It uses the same switch as Windows Task Manager, so the two always agree, and you can turn the entry back on at any time.

## Right-click menu

Right-click an entry for a round menu with the same actions: enable or disable at sign-in, start now, stop now, show its process, and refresh the list. Actions that do not apply to that entry are greyed out, and hovering over one says why.

## What cannot be switched here

- **Scheduled tasks** and **RunOnce** entries have no on/off switch in hawgtie. Use Task Scheduler for tasks.
- **All users** entries need administrator rights. Start hawgtie with **Run as administrator** to change them.

## See also

- [Tutorial: Make your PC start faster](../tutorials/05-faster-startup.md)
