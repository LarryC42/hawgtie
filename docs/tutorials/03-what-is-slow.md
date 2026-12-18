# Find what is slowing your PC

**Level: intermediate · 10 minutes**

A slow PC is short of one of four things: processor time, memory, disk or network. The Performance tab tells you which, and then which program is taking it.

## 1. Find the resource under pressure

1. Press `F6` until you reach **Performance**.
2. Look down the cards on the left. Each shows a headline number and a small graph of the last two minutes.

| If you see | The PC is short of |
|---|---|
| CPU near 100% for long stretches | Processor time |
| Memory above about 90% | Memory |
| Disk graph pinned high while the PC stutters | Disk |
| Network graph flat at the top while pages crawl | Network |

A short spike is normal. A graph that stays high is the one to follow.

## 2. See who is responsible

1. Click the card for the resource under pressure, or press `Down` until it is selected.
2. Look at the coloured bar under the big graph. The whole bar is 100% of the use, and each segment is one program.
3. Hover over the widest segments to read the program's name and share.

Processes with the same name are added together. A browser running forty processes shows as one segment, which is usually what you want to know.

![The Memory section: each coloured segment of the bar is one program](../img/memory.png)

> [!TIP]
> Make the window wider. Any program at least 8 pixels wide gets its own segment, so more of the grey **Other** segment breaks out into named programs.

## 3. Jump to the program

Click a segment. hawgtie switches to **Processes** with that program's largest process selected, ready for you to inspect or end.

## 4. Read memory properly

Select **Memory** and look at the figures.

- **In use** high and **Available** low means programs really are using the memory. Close some, or the PC needs more.
- **Cached** being large is healthy. Windows keeps recently used files in spare memory and hands it back the moment a program needs it.
- **Committed** close to its limit means Windows is running out of memory to promise. Programs may start failing. This is the real warning sign.

## 5. Look at every core

Select **CPU** and press `Alt+V`.

- **All cores busy:** the PC is doing a lot of parallel work, such as a video export.
- **One core at 100%, the rest idle:** one program is working as hard as it can on a single thread. Overall CPU looks low, but that program is still stuck. Go to **Processes**, sort by **CPU %**, and you will find it at about 100 divided by your number of cores.

Press `Alt+V` again to return to the summary.

## 6. Check the hardware

Under **Hardware** in each section, hawgtie lists what is installed. Two things worth a look:

- **Memory:** each module shows its rated speed and the speed it is configured to run at. If the configured speed is much lower, the memory profile is not enabled in the PC's firmware settings.
- **Network:** the link speed. A wired connection showing 100 Mb/s on a gigabit network usually means a damaged cable.

## What you learned

- The cards tell you which resource is short.
- The bar tells you which program is taking it, and a click takes you there.
- Cached memory is good. Committed near its limit is not.
- `Alt+V` reveals a single core that is flat out.

**Next:** [Is this program safe?](04-is-it-safe.md)
