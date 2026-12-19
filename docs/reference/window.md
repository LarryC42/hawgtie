# The window

## Title bar

The title bar holds the controls that apply to the whole app.

| Control | What it does |
|---|---|
| **Tabs** | Processes, Performance, Services, Startup. `F6` moves forward, `Shift+F6` moves back. |
| **Update speed** | How often hawgtie takes a new reading: 0.5, 1, 2 or 5 seconds. `Alt+S` steps through them. |
| **Help** | Opens this help. `F1` does the same. |
| **About** | The story behind the name, the version, live figures for this PC, a button to copy its details for a bug report, and the open-source licences. Click the picture to play it again. |

Drag an empty part of the title bar to move the window. Double-click it to maximize or restore. Drag any edge or corner to resize.

## One window at a time

hawgtie keeps a single window open. If you start it again, the window you already have is restored if it was minimized and brought to the front, and no second window opens. When Windows does not allow a program to take the front, the taskbar button flashes instead.

The window that `--mcp --show` opens for an assistant is separate and does not count.

## Status bar

The bar at the bottom is always visible, whichever tab you are on.

| Item | Meaning |
|---|---|
| **CPU** | How busy all processor cores are, together. |
| **Memory** | Memory in use, out of the memory installed. |
| **Processes, Threads, Handles** | Totals for the whole PC. |
| **Up** | Time since Windows started. |
| **hawgtie** | What hawgtie itself is using, so you can see it stays out of the way. |

## Update speed and resource use

A faster update speed gives smoother graphs and costs a little more CPU. 1 second is a good default. Use 5 seconds when you want to leave hawgtie open all day.

hawgtie only collects what the current tab shows. When the window is minimized it stops sampling completely.

## Light and dark

hawgtie follows the Windows app mode. Change it in Windows Settings, under Personalization, Colors.

## See also

- [Keyboard shortcuts](shortcuts.md)
- [Privacy, limits and troubleshooting](privacy.md)
