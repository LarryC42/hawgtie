# Processes

The Processes tab lists every program running on the PC. One row is always selected, and the panel below the list shows everything hawgtie knows about it.

![The Processes tab, with a filter box under each heading and one process selected](../img/processes.png)

## Finding a process

There is a filter box under the **Name**, **PID** and **Status** headings. One of them always has the keyboard, so you can just start typing.

| Key | What it does |
|---|---|
| Type | Narrows the list to rows that contain the text. |
| `Tab`, `Shift+Tab` | Moves to the next or previous filter box. |
| `Esc` | Clears every filter and returns to the Name box. |
| `Delete`, `Backspace` | Edit the filter text as usual. |

When a filter box gets the keyboard, its text is selected, so typing replaces it.

## Moving the selection

`Up`, `Down`, `Page Up`, `Page Down`, `Home` and `End` move the selection, even while you are typing in a filter. The selected row keeps its place on screen and the list moves around it. The mouse wheel scrolls the list, and the selection follows so it is never out of view.

The highlight walks down or up the rows you can see, and the list only scrolls once it reaches the last or first full row.

The mouse wheel does the same, three rows at a notch: the highlight moves first, and the list scrolls once it reaches the edge. The selected row is always fully on screen. Click a row and it stays exactly where it is: when programs start or stop, the rows above and below it move instead.

## Freeze

Press `Alt+F`, or click the snowflake button, to freeze the list. Nothing is added, removed or re-sorted until you press it again, so you can read a busy list in peace. The status bar shows **FROZEN** while it is on. The other tabs keep updating.

A small rocket in front of a name marks a program that starts by itself when you sign in.

Click any part of a row to select it.

## Sorting

Click a column heading to sort by it. Click again to reverse the order. An arrow in the heading shows the direction. The list starts sorted by name.

## The toolbar

| Control | Shortcut | What it does |
|---|---|---|
| **Tree view** | | Shows each process under the one that started it. Filtering switches back to a flat list. |
| **All / Mine** | `Alt+M` | Switches between every process and only those run by your account. |
| **Columns** | `Alt+C` | Chooses which columns show. `Up` and `Down` move, `Space` switches a column, `Esc` closes. |
| **New process** | `Ctrl+N` | Runs a program, folder or document, the way Win+R does. |

## Columns

| Column | Meaning |
|---|---|
| **Name** | The program's file name. A green **startup** tag marks a program that a startup entry launched. |
| **PID** | The process ID Windows gave it. |
| **Parent** | The PID of the process that started it. |
| **Status** | The state Windows reports. |
| **Threads** | Threads in the process. |
| **Children** | Processes it started that are still running. |
| **CPU %** | Its share of the whole machine's processor time. |
| **Memory** | Physical memory it is using now (working set). |
| **Virtual** | Memory it has reserved, in use or not. |
| **GPU %**, **GPU memory** | Graphics processor use and dedicated video memory. |
| **Disk I/O /s** | Bytes read and written per second. |
| **Runtime** | How long it has been running. |
| **User** | The account that owns it. |
| **Path** | The full path of the program file. |

Name, PID and Status always show, because their filters are how you find things. A dash means Windows would not give hawgtie that value, which is normal for protected system processes.

## Acting on a process

Right-click a row to open a round menu of actions around the pointer. Click an action, or click the centre or press `Esc` to close it.

| Action | Shortcut |
|---|---|
| End task | `Alt+Delete` |
| End process tree | `Alt+Shift+Delete` |
| Open file location | `Ctrl+O` |
| Copy path | `Ctrl+C` |
| Copy command line | `Ctrl+L` |
| Search online | `Ctrl+S` |

**End task** closes the selected process at once, without giving it a chance to save. **End process tree** also closes every process it started.

> [!WARNING]
> Ending a task loses any unsaved work in that program. Ending a Windows system process can sign you out or restart the PC.

## See also

- [Process details and safety checks](details.md)
- [Tutorial: Stop a runaway program](../tutorials/02-runaway-program.md)
