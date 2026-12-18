# Work without the mouse

**Level: advanced · 10 minutes**

hawgtie is designed so that your hands never have to leave the keyboard. Put the mouse aside for this one.

## The three ideas

1. **A filter box always has the keyboard.** On every list, you can type at any moment.
2. **Arrows always move the selection.** They work from inside the filter box.
3. **`Esc` always resets.** It clears the filters, or closes whatever is open.

Everything else builds on those.

## Drill 1: find and inspect, in four keystrokes

Goal: look at the details of a program without touching the mouse.

1. Type the first few letters of its name, for example `expl`.
2. Press `Down` until the right row is highlighted.
3. Read the details panel.
4. Press `Esc` to reset.

## Drill 2: combine filters

Goal: find a process by its PID.

1. Press `Tab`. The cursor moves under **PID**.
2. Type part of the number.
3. Press `Shift+Tab` to go back under **Name** and type a few letters to narrow further. Both filters apply together.
4. Press `Esc`. Both clear, and the cursor returns under **Name**.

When you move into a filter box that already has text, the text is selected. Type to replace it, or press `End` to add to it.

## Drill 3: act on the selection

With a process selected, try each of these and watch the message above the list.

| Press | Result |
|---|---|
| `Ctrl+C` | Its path is on the clipboard. |
| `Ctrl+L` | Its full command line is on the clipboard. |
| `Ctrl+O` | File Explorer opens with the file selected. |
| `Ctrl+S` | Your browser searches for its name. |

`Alt+Delete` ends the task and `Alt+Shift+Delete` ends its whole tree. Plain `Delete` only edits the filter, so you cannot end a process by accident while correcting a typo.

## Drill 4: shape the list

1. Press `Alt+M`. Only your own processes show. Press it again for all of them.
2. Press `Alt+C`. The Columns list opens.
3. Press `Down` to reach **Path** and press `Space` to switch it on.
4. Press `Esc`. The cursor returns to the filter you were in.

## Drill 5: tour the PC

1. Press `F6` for **Performance**. Press `Down` to step through the sections.
2. On **CPU**, press `Alt+V` to see every core, and `Alt+V` again to go back.
3. Press `F6` for **Services**. Type `audio`, then press `Tab` to try another column.
4. Press `F6` for **Startup**. Select a running entry and press `Enter` to jump to its process.
5. Press `Alt+S` a few times and watch the update speed in the title bar change.

## Drill 6: start something

1. Press `Ctrl+N`.
2. Type `notepad` and press `Enter`.
3. Type `notepad` in the filter to find it, then press `Alt+Delete` to end it.

You have just started a program, found it and ended it without the mouse.

## A daily routine

Once these are in your fingers, a health check takes seconds:

1. `F6` to Performance, glance at the five cards.
2. `Down` to the one that looks busy, read the bar.
3. `Shift+F6` back to Processes, type the name, decide.

## What you learned

- Type, arrow, `Esc`: the same three moves work on every list.
- `Tab` moves between filters and they combine.
- `F6` and `Shift+F6` move between tabs, `Alt+S` changes the speed, `F1` opens help.

**Next:** [Let Claude use hawgtie](08-claude-mcp.md)
