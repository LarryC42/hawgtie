# Process details and safety checks

The panel under the process list describes the selected process. Drag its top edge to make it taller or shorter.

## What it shows

| Field | Meaning |
|---|---|
| **User** | The account that owns the process. |
| **Parent** | The process that started it, or "exited" if that process has gone. |
| **Child processes** | Processes it started, by name and PID. |
| **CPU** | Its share of the whole machine. |
| **Memory (working set)** | Physical memory in use now. |
| **Virtual memory** | Memory reserved. |
| **GPU engine time**, **GPU memory (dedicated)** | Graphics use. |
| **Disk I/O** | Current rate, and the total since the process started. |
| **Current directory** | The folder it is working in. |
| **Command line** | Exactly how it was started, with every option. |
| **Executable** | The full path of the program file. |

## Buttons

Hover over any button to see what it does and its shortcut.

| Button | Shortcut | What it does |
|---|---|---|
| **Open file location** | `Ctrl+O` | Opens the folder in File Explorer with the file selected. |
| **Copy command line** | `Ctrl+L` | Copies the command line. |
| **Copy path** | `Ctrl+C` | Copies the program's path. |
| **Check signature** | | Asks Windows whether the file carries a valid digital signature. |
| **Compute SHA-256** | | Works out the file's fingerprint. |
| **Look up hash on VirusTotal** | | Appears once the SHA-256 is known. Opens VirusTotal's page for that fingerprint in your browser. |
| **Search online** | `Ctrl+S` | Opens a web search for the program's name. |
| **End task** | `Alt+Delete` | Top right of the panel. |
| **End process tree** | `Alt+Shift+Delete` | Top right of the panel. |

## How the safety checks work

**Signature.** Software from established publishers is digitally signed. A valid signature means the file came from that publisher and has not been changed since. An unsigned file is not proof of anything bad, since much small and open-source software is unsigned, but it is a reason to look closer.

**SHA-256.** A fingerprint of the file's exact contents. Two files with the same fingerprint are the same file. VirusTotal keeps the verdicts of many antivirus products against each fingerprint it has seen.

**What leaves your PC.** The signature check and the fingerprint are worked out on this PC. Nothing is sent anywhere until you click **Look up hash on VirusTotal** or **Search online**, and then only the fingerprint or the program name goes to your browser. The file itself never leaves.

> [!NOTE]
> If hawgtie cannot read the file, usually because the process is protected by Windows, it says there is no file path. Run hawgtie as administrator to see more.

## See also

- [Tutorial: Is this program safe?](../tutorials/04-is-it-safe.md)
- [Privacy, limits and troubleshooting](privacy.md)
