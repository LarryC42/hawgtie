# MCP server

hogtie can act as an MCP server. MCP, the Model Context Protocol, is how an AI assistant such as Claude uses tools. With hogtie connected, you can ask Claude what is slowing the PC, and it reads the answer from hogtie instead of guessing.

## Starting it

| Command | What it does |
|---|---|
| `hogtie.exe` | Opens the window. No server. |
| `hogtie.exe --mcp` | Runs the server only, with no window. |
| `hogtie.exe --mcp --show` | Runs the server and opens the window too. |

You do not normally run these yourself. The assistant's app starts hogtie when it needs it, from a configuration like this:

```json
{
  "mcpServers": {
    "hogtie": {
      "command": "C:/path/to/hogtie.exe",
      "args": ["--mcp"]
    }
  }
}
```

The server speaks JSON-RPC over standard input and output, one message per line.

## Tools

| Tool | What it returns |
|---|---|
| `system_summary` | CPU, memory and the PC's overall state. |
| `list_processes` | The running processes with their resource use. |
| `process_details` | Everything about one process. |
| `check_signature` | Whether a file has a valid digital signature. |
| `hash_file` | A file's SHA-256 fingerprint. |
| `search_url` | A web search address for a program name. |
| `list_services` | Windows services and their state. |
| `list_startup` | Everything set to start at sign-in. |

## What the assistant can and cannot do

Every tool reads. None of them ends a process, changes a service or switches a startup entry. Those actions stay with you, in the window.

The signature and hash tools work on this PC. `search_url` only builds an address. It does not fetch it.

## See also

- [Tutorial: Let Claude use hogtie](../tutorials/08-claude-mcp.md)
- [Privacy, limits and troubleshooting](privacy.md)
