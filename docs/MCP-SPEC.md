# NanoMind MCP (Model Context Protocol) Specification

> **Status: implemented — chat only.** Source: `mcp/` (crate `nanomind-mcp`,
> `rmcp = "=3.13.0"`, stdio only). Built binary:
> `mcp/target/release/nanomind-mcp.exe`. Measured against a real engine: `chat`
> returned "42" for "7*6", `list_models` returned `nanomind-local`, and both
> tools returned a clear `isError` result when the Local API was off.
>
> Earlier versions of this file described a custom `tools/read_file` request
> format and `/v1/tools/*` endpoints. Neither exists. File tools stay inside the
> app.

**Transport:** stdio. The client launches the binary; stdin and stdout carry
MCP JSON-RPC, one message per line, per the MCP specification. The server speaks
the stable MCP protocol through `rmcp`, so version negotiation is the SDK's job.

## What it connects to

The server is a thin client of the Local API that the running NanoMind app
exposes when **Settings → Local API** is on:

- `GET  http://127.0.0.1:11435/v1/models`
- `POST http://127.0.0.1:11435/v1/chat/completions`

No key unless Settings → Local API has one; then start the server with
`NANOMIND_API_KEY` set to a key from that list, and it sends it as a Bearer
token. The port comes from `NANOMIND_PORT`, default `11435`. The server never
starts the app itself: the app owns the model, the key and the allowlist, and a
second instance would not share them.

## Tools

| Tool | Arguments | Result |
|---|---|---|
| `chat` | `prompt` (string, required), `max_tokens` (integer 1–2048, default 256), `system` (string, optional) | The model's answer text |
| `list_models` | none | Local API address, status, and the model id the server reports |

`chat` sends exactly one user message (and an optional system message), with
`stream: false`, `temperature: 0` and
`chat_template_kwargs: { "enable_thinking": false }`. The last flag matters: without
it this model writes its answer into `reasoning_content` and `content` comes back
empty. If a reply still arrives with no text, the tool returns the reasoning with
a one-line note instead of pretending the model said nothing.

## Error behaviour

A refused request is a tool result with `isError: true` and a readable message.
The server does not exit and does not print to stdout outside the protocol. All
diagnostics go to stderr.

| Case | Result text |
|---|---|
| Local API off / wrong port | `No NanoMind Local API at http://127.0.0.1:<port>/v1: …` plus the Settings step |
| Empty `prompt` | `prompt is empty` |
| Non-2xx answer | `Local API answered <status>:` and the body |
| No `choices` in the reply | `Local API returned no choices:` and the raw body |
| Empty text (but reasoning present) | The reasoning, after `(the model wrote this as reasoning, not as an answer)` |
| Empty text, no reasoning | `The model returned no text:` and the raw body |
| Invalid JSON from the API | `Local API sent invalid JSON:` and the raw body |

## Build and install

```bash
cd mcp
cargo build --release        # -> mcp/target/release/nanomind-mcp.exe
```

There is no installer step yet. Copy the exe anywhere the client can reach.

## Claude Desktop

File: `%APPDATA%\Claude\claude_desktop_config.json` (create it if missing; keep
any existing `mcpServers` entries). Escape backslashes as `\\`:

```json
{
  "mcpServers": {
    "nanomind": {
      "command": "C:\\Users\\web\\AppData\\Local\\NanoMind\\nanomind-mcp.exe",
      "args": [],
      "env": { "NANOMIND_PORT": "11435" }
    }
  }
}
```

1. NanoMind open, engine running, **Settings → Local API** on.
2. Close Claude Desktop completely, then open it again.
3. The `chat` and `list_models` tools appear in the tools menu.

Claude Code takes the same entry in `.mcp.json` at the project root.

## VS Code

File: `.mcp.json` at the workspace root, with a top-level `mcpServers` object —
the same shape as the Claude entry, plus `"type": "stdio"`. VS Code 1.146 and
newer reads this file directly; the older `.vscode/mcp.json` (`servers`, no
`mcpServers`) is deprecated and is removed in February 2027.

```json
{
  "mcpServers": {
    "nanomind": {
      "type": "stdio",
      "command": "C:\\Users\\web\\Documents\\Dev-Website\\NanoMind\\mcp\\target\\release\\nanomind-mcp.exe",
      "args": [],
      "env": { "NANOMIND_PORT": "11435" }
    }
  }
}
```

1. NanoMind open, engine running, **Settings → Local API** on.
2. Save the file, then run **Developer: Reload Window**.
3. Open Chat and set the session to **agent mode**. Tools are not offered in
   plain ask or edit mode. If VS Code asks to start the server, allow it, and
   check that its tools are ticked under **Configure Tools**.

The `command` must be an absolute path: VS Code starts the exe itself, so a
relative path depends on how it was opened. Reload the window after you rebuild
the exe.

## Safety invariants

1. **No new capability.** The two tools can ask the loaded model a question and
   read its model id. Nothing else.
2. **No file access.** `list_files`, `read_file`, `write_file` and `make_folder`
   live in the app's agent loop, behind the folder allowlist and the approval
   click (ADR-016). They are not reachable over HTTP, so they are not reachable
   from MCP either.
3. **No cloud.** The server talks to `127.0.0.1` only.
4. **No history.** One prompt per call. The app's chats are not sent.
5. **Local trust.** While the Local API is on, any program running as the user
   can call the model. The same is true of the MCP server. Turn the switch off on
   a shared machine.

## Not included

- SSE or Streamable HTTP transport.
- Resources, prompts, sampling, elicitation.
- Streaming answers or progress notifications.
- Model switching, model loading, or starting the app.
- File tools, tool approval, audit rows.
