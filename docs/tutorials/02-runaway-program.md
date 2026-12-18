# Stop a runaway program

**Level: beginner · 5 minutes**

The fan is loud, everything is slow, or a window has frozen. This is how to find the cause and stop it.

## 1. Find what is busy

1. Open the **Processes** tab.
2. Click the **CPU %** heading. The busiest program moves to the top. Busy values turn orange, then red.
3. Watch for a few seconds. A program that sits at the top with a high number is your suspect. One that only flashes there for a moment is just doing its job.

If nothing is busy but the PC is still slow, click **Memory** instead. A program holding several gigabytes may be the cause.

## 2. Make sure it is the right one

Click the suspect and read the panel below the list.

- **Command line** and **Executable** show exactly what it is and where it lives.
- **Parent** shows what started it.
- **Child processes** shows what it has started.

If you do not recognize the name, press `Ctrl+S` to search for it online before you do anything else.

## 3. Try the gentle way first

If the program has a window that still responds, close it there. That gives it the chance to save your work.

## 4. End the task

When the program will not close:

1. Make sure the right row is highlighted.
2. Press `Alt+Delete`, or right-click the row and choose **End task** from the round menu.

The process disappears from the list. A message above the list confirms it.

> [!WARNING]
> End task stops the program instantly. Anything you had not saved in it is lost.

## 5. When it comes straight back

Some programs are restarted by a helper process. If your suspect reappears:

1. Tick **Tree view** in the toolbar. Each process now sits under the one that started it.
2. Find the parent at the top of that group and select it.
3. Press `Alt+Shift+Delete` to **End process tree**. That ends the parent and everything it started.

If it still returns, it may be a Windows service or a startup entry. See [Control Windows services](06-services.md) and [Make your PC start faster](05-faster-startup.md).

## What you learned

- Sort by **CPU %** or **Memory** to find the culprit.
- Read the details and search online before ending anything unfamiliar.
- `Alt+Delete` ends one process. `Alt+Shift+Delete` ends it and everything it started.

**Next:** [Find what is slowing your PC](03-what-is-slow.md)
