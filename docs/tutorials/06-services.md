# Control Windows services

**Level: advanced · 10 minutes**

Services are the background programs behind printing, audio, updates and much else. Restarting the right one fixes many problems without restarting the PC. This tutorial uses the print spooler, which is safe to restart.

## Before you start

Most services can only be controlled by an administrator. Close hawgtie, right-click it, and choose **Run as administrator**.

## 1. Find the service

1. Press `F6` until you reach **Services**. The cursor is under **Display name**.
2. Type `spool`. One service remains: **Print Spooler**.

The columns tell you its state now (**Running**), how it starts (**Automatic**), which process it runs in (**PID**), and the account it runs as.

![The Services tab, filtered by typing under a heading](../img/services.png)

## 2. Restart it

Press `Ctrl+Shift+T`, or right-click the row and choose **Restart** from the round menu.

A spinner appears in the toolbar while hawgtie stops the service, waits for it to finish stopping, and starts it again. A message above the list tells you the result. The **PID** changes, which shows a fresh process is running.

This is the classic fix for a print job that will not clear.

## 3. Stop and start by hand

1. Press `Ctrl+Shift+X` to stop the service. **State** changes to **Stopped** and the PID disappears.
2. Press `Ctrl+Shift+S` to start it again.

While it is stopped, nothing can print. That is the point of this exercise: stopping a service removes its feature until you start it again.

## 4. Find the service behind a process

Sometimes you find a process called `svchost.exe` using a lot of CPU and want to know which service it is.

1. On the **Processes** tab, note the **PID** of the busy process.
2. Press `F6` until you reach **Services**.
3. Press `Tab` until the cursor is under **PID**, and type the number.

The services running inside that process are listed. Several services can share one process.

## 5. Useful filters

| To see | Type |
|---|---|
| Everything running | `running` under **State** |
| Services that failed to start | `automatic` under **Start type** and `stopped` under **State** |
| Third-party services | `program files` under **Binary path** |
| What a named product installed | part of its name under **Display name** |

The second filter is a good health check. An **Automatic** service that is **Stopped** either finished its work or failed. A few always appear and are normal.

## Staying safe

- Restarting is safer than stopping. The feature comes straight back.
- hawgtie does not change a service's **Start type**, so nothing you do here survives a restart of the PC. If something goes wrong, restarting Windows puts every service back as it was.
- If you do not know what a service does, search for its short name from the **Service** column before you touch it.

## What you learned

- Filter under any column to find a service in a keystroke or two.
- `Ctrl+Shift+T` restarts. `Ctrl+Shift+X` and `Ctrl+Shift+S` stop and start.
- Filter by **PID** to find the services inside a process.

**Next:** [Work without the mouse](07-keyboard-only.md)
