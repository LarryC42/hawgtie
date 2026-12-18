# Services

Services are programs Windows runs in the background, usually with no window: printing, updates, audio, networking and many more. The Services tab lists them all and lets you control them.

![The Services tab](../img/services.png)

## Finding a service

Every column has a filter box under its heading. `Tab` and `Shift+Tab` move between them, and `Esc` clears them all. The arrow keys, `Page Up`, `Page Down`, `Home` and `End` move the selection. Click a heading to sort by it.

| Column | Meaning |
|---|---|
| **Display name** | The friendly name. |
| **Service** | The short name Windows uses internally. |
| **State** | Running, Stopped, Paused, or changing between them. |
| **Start type** | **Automatic** starts with Windows, **Manual** starts when needed, **Disabled** cannot start. |
| **PID** | The process the service runs in, when it is running. |
| **Account** | The account it runs as. |
| **Binary path** | The program file and options. |

> [!TIP]
> Type `running` in the State filter and `manual` in the Start type filter to see what has been started on demand.

## Controlling a service

Select a service, then use the toolbar buttons, the shortcuts, or right-click the row for a round menu of the same actions.

| Action | Shortcut | What it does |
|---|---|---|
| **Start** | `Ctrl+Shift+S` | Starts a stopped service. |
| **Stop** | `Ctrl+Shift+X` | Stops a running service. |
| **Pause** | `Ctrl+Shift+P` | Pauses it, if the service supports pausing. |
| **Resume** | `Ctrl+Shift+R` | Continues a paused service. |
| **Restart** | `Ctrl+Shift+T` | Stops it, waits, and starts it again. |

A spinner shows while an action is in progress, since stopping a service can take several seconds. The result, or the reason it failed, appears above the list.

## Administrator rights

Windows only lets administrators control most services. If an action fails with a message about opening the service, close hawgtie and start it again with **Run as administrator**.

> [!WARNING]
> Stopping a service that other parts of Windows depend on can break features until you start it again or restart the PC. If you are not sure what a service does, search for its name first.

## Jump to the process

Press `Enter` or double-click a running service to open its process on the **Processes** tab, selected and shown in the middle of the list.

## See also

- [Tutorial: Control Windows services](../tutorials/06-services.md)
