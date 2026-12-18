# Make your PC start faster

**Level: intermediate · 10 minutes**

Many programs set themselves to start when you sign in, so they are ready when you want them. Each one adds to the wait. Here you decide which ones earn their place.

## 1. See what starts

1. Press `F6` until you reach **Startup**.
2. Wait for the spinner to finish. Scheduled tasks take a few seconds to read.
3. Read the line above the list: how many entries there are, and how many are running now.

## 2. Find the ones that matter

Not everything here costs you anything. Narrow the list to what is enabled and actually running:

1. Press `Tab` until the cursor is under **State**, and type `run`.
2. Press `Tab` to move under **Enabled**, and type `yes`.

What remains started with Windows and is still running. These are the entries worth judging.

![The Startup tab, showing which entries are running and enabled](../img/startup.png)

## 3. Judge each entry

Select an entry and ask three questions.

1. **Do I know what it is?** The **Command** column shows the program. If not, press `Enter` to jump to its process, then `Ctrl+S` to search for it. Press `Shift+F6` to come back.
2. **Do I need it from the moment I sign in?** A cloud-sync tool, yes. A game launcher or a chat app you open twice a week, no. It will still work when you start it yourself.
3. **How much does it use?** Press `Enter` and read its memory and CPU in the details panel.

Good candidates to switch off: launchers, updaters, "quick start" helpers, and apps you open by hand anyway.

Leave alone: security software, drivers for your audio, touchpad or graphics, and anything you do not understand yet.

## 4. Switch it off

1. Select the entry.
2. Press `Ctrl+Shift+E`, or click the **Disable at sign-in** button.

The **Enabled** column changes to **No** and a message confirms it. The program keeps running for now. The change takes effect the next time you sign in.

To stop it immediately as well, press `Ctrl+Shift+X`.

> [!TIP]
> Disabling is completely reversible. Nothing is deleted. Select the entry and press `Ctrl+Shift+E` again to turn it back on. If you are unsure about an entry, switch it off, use the PC for a few days, and see whether you miss it.

## 5. Check your work

1. Press `Esc` to clear the filters.
2. Type `no` under **Enabled** to review everything you have switched off.
3. Restart the PC when convenient, and notice the difference.

## What cannot be switched here

Entries listed as scheduled tasks or **Registry RunOnce** have no switch in hawgtie. Entries with the scope **All users** need hawgtie to be started with **Run as administrator**.

## What you learned

- Filter by State and Enabled to find what is costing you.
- `Enter` jumps from an entry to its running process.
- `Ctrl+Shift+E` switches an entry off or on, and nothing is ever deleted.

**Next:** [Control Windows services](06-services.md)
