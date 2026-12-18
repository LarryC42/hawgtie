# Is this program safe?

**Level: intermediate · 10 minutes**

You have spotted a process you do not recognize. This routine takes it from "what is that?" to a confident answer, checking the cheapest evidence first.

## 1. Read what you already have

Select the process on the **Processes** tab and read the details panel.

| Look at | Reassuring | Worth a closer look |
|---|---|---|
| **Executable** | In `C:\Program Files` or `C:\Windows\System32` | In a Temp, Downloads or AppData folder with a random-looking name |
| **Parent** | A program you know started it | Started by a script host or an unknown program |
| **User** | Your account, or a system account for a system file | A system account running something from your Downloads |
| **Command line** | Plain options | Long encoded text, or a web address |

None of these proves anything alone. Plenty of honest software lives in AppData. You are building a picture.

> [!NOTE]
> A familiar name is not proof. Malware often borrows names like `svchost.exe`. The real one lives in `C:\Windows\System32`. The same name running from anywhere else is a red flag.

## 2. Check the signature

Click **Check signature** in the details panel. The check runs on your PC and takes a moment.

- **Valid:** the file came from the publisher that signed it and has not been altered since. For a well-known publisher, you can usually stop here.
- **Not signed:** common for small tools and open-source software. Keep going.
- **Invalid:** the file was changed after it was signed. Treat it as suspicious.

## 3. Compute the fingerprint

Click **Compute SHA-256**. hawgtie reads the file and shows a 64-character fingerprint. Nothing has left your PC yet.

## 4. Ask VirusTotal

A new button appears: **Look up hash on VirusTotal**. Click it. Your browser opens VirusTotal's page for that fingerprint. Only the fingerprint is sent, never the file.

- **Many engines, none flagging it:** very likely fine.
- **One or two obscure engines flagging it:** usually a false alarm, especially for unsigned tools.
- **Many engines flagging it:** believe them.
- **Never seen before:** VirusTotal has no record. That is normal for software you built yourself or that updates daily, and unusual for anything claiming to be a well-known product.

## 5. Search for the name

Press `Ctrl+S` to search the web for the file name. Look for the publisher's own site or a reputable reference, and be wary of pages that exist to sell you a "fixer".

## 6. Decide

- **Signed by a publisher you trust, clean on VirusTotal:** leave it alone.
- **Unsigned but clean, and you know why it is there:** fine.
- **Flagged, or sitting somewhere odd with no explanation:** press `Ctrl+O` to open its folder so you know where it is, end it with `Alt+Delete`, and scan the PC with your security software. Check the **Startup** tab so it does not come back.

## What you learned

- Location, parent and command line give the first clues for free.
- The signature and fingerprint are worked out locally.
- Only the fingerprint or the name leaves your PC, and only when you click.

**Next:** [Make your PC start faster](05-faster-startup.md)
