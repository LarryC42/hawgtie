# Overview

The Overview tab shows the whole PC on one screen: every program as a glowing body on a live map, with a card for each part of the PC down both sides. It is the place to glance at, and every part of it takes you somewhere when you click.

![The Overview tab: the live process map in the middle, with cards for CPU, cores, GPU, network, memory, disk, services and startup](../img/overview.png)

## The live process map

The map is a model in three dimensions. Each body is one program, on its own tilted orbit round the core. Processes that share a name are added together, so a browser running forty processes is one body.

| What you see | What it means |
|---|---|
| **Size** | Memory in use. The largest programs are the largest bodies. |
| **Colour** | CPU use: blue when idle, violet from 1%, amber from 5%, red from 20%. |
| **Electrons** | One for each process of the program, up to six. They circle faster as the program works. |
| **Sparks on the thread** | The program is using the processor now. Faster sparks mean more work. |
| **The core** | The PC itself. The figure and the ring are total CPU use. Its electrons speed up as the load rises. |

The map shows the 36 largest programs. A program using 5% of the processor or more is shown even if it is small. Each program keeps the orbit it was first given.

**Drag** the map to turn it and look from another side. The orbits stop while you point at a body, and slow down while one is selected, so your target holds still.

## Finding a program

The **filter programs** box is ready for typing as soon as you open the tab. Type part of a name and only matching programs stay on the map. When 14 or fewer match, every one is named.

| Key | Does |
|---|---|
| Letters | Filter the map by program name. |
| `Left` `Right` `Up` `Down` | Select the next body in that direction. The first press selects the largest program. |
| `Enter` | Show the selected program in Processes, with its details. With nothing selected, shows the largest match. |
| `Esc` | Clear the filter. Press again to clear the selection. |

## Working with a program

- **Point** at a body for a card with its name, process count, memory, CPU and the PID of its largest process.
- **Click** a body to select it. Two buttons appear under the map.
- **Show in Processes** opens the Processes tab with that program's largest process selected.
- **End task** ends that process at once.

> [!WARNING]
> End task loses any unsaved work in that program.

## The cards

| Card | Shows | A click opens |
|---|---|---|
| **CPU** | Total use, with the last two minutes as a ribbon. | Performance, CPU |
| **Cores** | One tower per logical core. Its height and colour are its load. | Performance, CPU, every core |
| **GPU** | Graphics engine use. | Performance, GPU |
| **Network** | Download and upload rate of the first adapter. | Performance, Network |
| **Memory** | A ring lit for the share in use, with the amounts. | Performance, Memory |
| **Disk** | Read and write rate. | Performance, Disk |
| **Services** | A beam lit green for the share that is running, and amber for automatic services that are stopped. | Services |
| **Startup** | A beam lit for the entries that start at sign-in: brighter for those running now. | Startup |

The map and the cards never jump when new readings arrive. Bodies grow, shrink and change colour by degrees, a program that closes fades out, and the ribbons slide along as time passes.

## Freeze

`Alt+F` freezes the map as it freezes the process list. The cards keep updating.

## See also

- [Processes](processes.md)
- [Performance](performance.md)
