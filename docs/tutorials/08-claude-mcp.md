# Let Claude use hawgtie

**Level: advanced · 15 minutes**

hawgtie can run as an MCP server, which lets an AI assistant such as Claude read what is happening on your PC. You ask a question in plain words, and Claude looks up the answer through hawgtie.

## What you need

- hawgtie on this PC.
- An app that supports MCP servers, such as Claude Code or the Claude desktop app.

## 1. Find hawgtie's path

You need the full path of `hawgtie.exe`.

1. Start hawgtie and type `hawgtie` in the filter.
2. Press `Ctrl+C`. The path is on the clipboard.

## 2. Register the server

For Claude Code, create a file named `.mcp.json` in your project folder with this content. Paste your own path, using forward slashes.

```json
{
  "mcpServers": {
    "hawgtie": {
      "command": "C:/path/to/hawgtie.exe",
      "args": ["--mcp"]
    }
  }
}
```

Other apps have a settings page for MCP servers that takes the same two things: the command and the argument `--mcp`.

With `--mcp`, hawgtie runs with no window. If you would like the window as well, so you can watch while Claude works, use `"args": ["--mcp", "--show"]`.

## 3. Check the connection

Restart the app so it reads the configuration, approve the new server if it asks, and try:

> What is using the most memory on this PC right now?

Claude calls hawgtie's `list_processes` tool and answers with real names and numbers. If it says it has no such tool, check the path in the configuration and that you restarted the app.

## 4. Ask real questions

The value comes from letting Claude combine tools and explain the result.

| Ask | What Claude does |
|---|---|
| "Why is my PC slow?" | Reads the system summary and the process list, and names the cause. |
| "What is `msmpeng.exe` and should I worry?" | Reads the process details, checks its signature, and explains. |
| "Which startup programs could I turn off?" | Reads the startup list and sorts it into safe to disable and best left alone. |
| "Is the print spooler running?" | Reads the services list. |
| "Is this file signed? Here is its path." | Checks the signature and computes the fingerprint. |

Follow up as you would with a colleague: "What started it?" or "How long has it been running?" hawgtie reports the present moment, so ask it to "check again" instead of asking about the past.

## 5. Know the boundary

Claude can look. It cannot touch.

Every tool reads information. None of them ends a process, controls a service or switches a startup entry. When Claude recommends an action, you carry it out in the hawgtie window, where you can see exactly what you are doing.

The signature and fingerprint tools work on your PC. The tool that builds a web-search address does not fetch it.

Anything Claude reads through hawgtie becomes part of your conversation with it, in the same way as anything you paste in. That includes program names, paths and command lines.

## 6. A working pattern

1. Ask Claude the open question: "Something is hammering my disk. What is it?"
2. Read its answer and ask it to verify: "Is that file signed?"
3. Act in the window: find the process, then end it or switch off its startup entry.
4. Ask Claude to confirm: "Check again. Is the disk quiet now?"

Claude does the reading and the reasoning. You keep control of every change.

## What you learned

- `hawgtie.exe --mcp` is the server, and `--show` adds the window.
- One small configuration file connects it.
- The tools only read, so an assistant can investigate freely while every action stays with you.

You have finished the tutorials. The reference pages cover every feature in detail: start from [Welcome](../index.md).
