# Performance

The Performance tab shows how the PC's hardware is being used over the last two minutes or so, and which programs are responsible.

![The Performance tab: section cards on the left, the CPU graph and the program bar on the right](../img/performance.png)

## Layout

The left side lists the sections as cards: **CPU**, **Memory**, **GPU**, **Disk** and **Network**. Each card shows a headline figure and a small graph, so you can watch all five at a glance.

The right side shows the selected section in full: a large graph, a bar of the programs behind it, the hardware it runs on, and its figures.

| Key | What it does |
|---|---|
| `Up`, `Down` | Selects the previous or next section. |
| `Home`, `End` | Selects the first or last section. |
| Type in the box above the cards | Shows only sections whose name contains the text. |
| `Alt+V` | In CPU, switches between the summary graph and a graph per core. |

## The program bar

Under the big graph, the CPU, Memory and Disk sections show one bar that adds up to 100% of the use. Each coloured segment is one program. Processes with the same name are added together, so a browser with forty processes is one segment.

- **Hover** over a segment to see the program, the amount and its share.
- **Click** a segment to jump to the Processes tab with that program's largest process selected.
- **Other**, in grey, gathers the programs too small to draw. Any program at least 8 pixels wide gets its own segment, so a wider window shows more programs.

The Network bar has one segment per network adapter. Windows does not report network traffic per program, so these segments do not open a process.

## Sections

**CPU.** Use across all cores. The two buttons beside the title switch between one summary graph and a grid with a graph for every core, which scrolls if your processor has many.

**Memory.** Memory in use as a share of what is installed. The figures underneath are:

| Figure | Meaning |
|---|---|
| **In use** | Memory programs and Windows are using. |
| **Available** | Memory that can be handed out immediately. |
| **Cached** | Memory holding recently used files. Windows gives it up when programs need it. |
| **Committed** | Memory promised to programs, against the most Windows can promise. |
| **Paged pool, Non-paged pool** | Memory used by Windows itself and by drivers. |
| **Swap used** | How much of the page file is in use. |

**GPU.** Graphics use added up over all programs, and dedicated video memory in use.

**Disk.** Bytes read and written per second across all physical disks, then each volume with its free space.

**Network.** Each adapter with its download and upload rate, totals, and a graph of both.

## Reading the graph

The big graph has a scale on both sides of the story. Up the left are the values in the section's own unit: percent for CPU and GPU, gigabytes for memory, and a rate such as MB/s for disk and network. Along the bottom is the time of day under each vertical line, so you can say when a spike happened. The newest moment is at the right edge, and the lines travel left as time passes.

Disk and network graphs rescale themselves to the busiest moment on screen, rounded up to a round figure.

## Hardware

Each section lists the hardware behind it: the processor, each memory module with its speed, each graphics adapter with its driver version, each disk with its model and size, and each network adapter with its link speed. hawgtie reads this once when it starts, so it appears a few seconds after the window opens.

## See also

- [Tutorial: Find what is slowing your PC](../tutorials/03-what-is-slow.md)
- [Processes](processes.md)
