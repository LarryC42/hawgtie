# Privacy, limits and troubleshooting

## Privacy

hawgtie reads information about your PC and shows it to you. It has no account, no telemetry and no updater, and it makes no network connection of its own.

Two buttons open your web browser, and only when you click them:

| Button | What is sent |
|---|---|
| **Look up hash on VirusTotal** | The file's SHA-256 fingerprint. Never the file. |
| **Search online** | The program's file name. |

When hawgtie runs as an MCP server, the assistant you connected can read the same information the window shows. See [MCP server](mcp.md).

## Known limits

| Limit | Why |
|---|---|
| No network use per process | Windows only reports it through a tracing system that needs administrator rights. |
| Status is nearly always "Runnable" | Windows reports little more than that for a running process. |
| GPU figures are totals | Use is added up over programs, so on a PC with two graphics adapters you see them combined. |
| Dashes for system processes | Windows protects them. Running as administrator shows more. |
| Shortcuts show a dash for State | hawgtie does not follow a shortcut to its program. |
| Scheduled tasks cannot be switched | Use Windows Task Scheduler. |

## Troubleshooting

**A service action fails.** Most services need administrator rights. Close hawgtie, right-click it and choose **Run as administrator**.

**End task does nothing.** The process is protected or owned by another account. Run hawgtie as administrator and try again. Some security software cannot be ended at all.

**Hardware details say "Reading hardware details…".** hawgtie asks Windows for them when it starts, which takes a few seconds. If they never appear, Windows' management service did not answer, and the rest of hawgtie is unaffected.

**Enable or disable fails for a startup entry.** Entries for **All users** need administrator rights.

**The numbers differ from Task Manager.** Both sample at their own moments, and they round differently. Memory here is the working set, which is what Task Manager calls "Memory" in its Details tab.

**hawgtie itself is using CPU.** Choose a slower update speed with `Alt+S`. The status bar shows what hawgtie is using.

## See also

- [The window](window.md)
