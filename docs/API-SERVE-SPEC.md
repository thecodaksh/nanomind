# NanoMind Local API Service Specification

> **Status: implemented** as the opt-in Local API (Settings → Local API).
> Shipped behaviour measured on a real engine: `/v1/models` lists
> `nanomind-local`; `/v1/chat/completions` answers without a key until one is
> created; and a request without `enable_thinking: false` returns its text in
> `reasoning_content` with an empty `content`.

**Endpoint:** `http://127.0.0.1:11435/v1/...` (SERVE_PORT, ADR-015)

The server is the `llama-server` child process started by the Tauri shell when
`engine.serve` is true. It is an OpenAI-compatible HTTP API that gives other
programs read-only access to the running model, without a per-session API key.

## Authentication

- **serve mode, no keys (default):** No `Authorization` header required.
  Requests are allowed when the local API opt-in is enabled in the app settings.
  This is the mode the CLI, MCP and any local program use out of the box.
- **Named keys (Settings → Local API → API keys):** a key is created in the app
  with a name, a generated value and its creation date. With at least one key
  the app starts `llama-server` with `--api-key <key1>,<key2>,…`, so every
  client must send `Authorization: Bearer <key>`. NanoMind's own chat keeps
  working because the app also passes its own per-session key. Keys take effect
  at the next engine start; adding or removing one needs a stopped engine.
- **Per-session key:** When `serve` is off (the default), the Tauri app generates
  a random session key and passes `--api-key <key>` to `llama-server`. Clients
  must then send `Authorization: Bearer <key>`, and only NanoMind can reach the
  random port.

## OpenAI‑compatible endpoints

### POST /v1/chat/completions

| Field | Type | Description |
|---|---|---|
| `model` | string | *Ignored* — the model is the one the app is already running. |
| `messages` | array<{role, content}> | Chat history. The **last** message is the user prompt. |
| `max_tokens` | integer | Maximum tokens to generate (default: 256). |
| `temperature` | number | 0–2.0 (default: 0). |
| `stream` | boolean | If true, responses are SSE‑styled (not used by the CLI). |
| `chat_template_kwargs` | object | The app's own client always sends `enable_thinking: false` (ADR-011). It is **not** forced by the server: a raw client that omits it gets the answer in `reasoning_content` and an empty `content`. |
| `tools` | array | Tool calls description (see below). |
| `tool_choice` | string/auto/required | Control tool usage. |

**Response shape** — a single JSON object, or SSE chunks when `stream` is true:

```json
{
  "id": "chatcmpl-...",
  "object": "chat.completion",
  "created": 1734758069,
  "choices": [
    {
      "index": 0,
      "message": { "role": "assistant", "content": "42" },
      "finish_reason": "stop"
    }
  ],
  "usage": {
    "prompt_tokens": 25,
    "completion_tokens": 3,
    "total_tokens": 28
  }
}
```

With `stream: true` each chunk has `"object": "chat.completion.chunk"` and a
`delta` instead of `message`, and the stream ends with `data: [DONE]`. Measured
on the real engine: `"What is 7*6?"` with `enable_thinking: false` returned
`"42"` in 3 tokens; the same prompt without the flag spent all 64 tokens in
`reasoning_content` with an empty `content`.

### POST /v1/completions

Legacy text-completion shape (not the primary path; the app uses chat).

### GET /v1/models

Returns the single model the server is running:

```json
{
  "data": [
    {
      "id": "nanomind-local",
      "object": "model",
      "created": 1797233936,
      "owned_by": "llamacpp",
      "aliases": ["nanomind-local"],
      "architecture": { "input_modalities": ["text"], "output_modalities": ["text"] }
    }
  ]
}
```

The id is the `-a nanomind-local` alias, not the model file name. The reply also
carries a legacy `models` array in Ollama's shape. Measured on the real engine.

### GET /v1/health

Simple health check, returns `200 OK` when the model is loaded and ready.

## Tool endpoints (not OpenAI-shape, gated by allowlist)

These are **not** part of the OpenAI spec; they are NanoMind‑specific RPC
endpoints on the same port, behind the same folder allowlist (ADR-016):

- `POST /v1/tools/list_files` — list files in allowlisted folders
- `POST /v1/tools/read_file` — read a file path (binary refused, folder refused,
  32 KiB / 32 KiB text limit)
- `POST /v1/tools/write_file` — write file (requires user approval per ADR-016)
- `POST /v1/tools/make_folder` — create a folder (requires user approval)
- `POST /v1/tools/tool_approve` — approve/reject a pending tool request (id from
  the approval prompt)
- `POST /v1/tools/tool_audit` — record the audit row for the request

These endpoints **do not exist** in this build. They were designed for an MCP
wrapper, but file tools stayed inside the app (folder allowlist and approval
can only run there). The MCP server in `mcp/` calls only `/v1/models` and
`/v1/chat/completions`. Treat this section as history, not as an API.

## Bearer-key flow (optional)

1. Settings → Local API → API keys: name a key and press **Create key**. The
   value is generated by the app and kept in Windows Credential Manager; the
   list shows the name, the masked value, the creation date and a copy button.
2. Stop the engine if it runs, then start it: the key list is fixed at spawn.
3. The client sends `Authorization: Bearer <key>` on every request. The server
   compares it with the accepted list before routing the request.
4. **remove** deletes the key and its credential; the next start no longer
   accepts it. The CLI (`scripts/nanomind.sh`) and the MCP server send a key
   when `NANOMIND_API_KEY` is set.

## Safety & limits

- **No model switching:** The endpoint always uses the model the app is already
  running. Changing models requires restarting the app (or toggling `serve` off/
  on with a different model loaded).
- **Tool allowlist:** The `/v1/tools/*` endpoints respect the folder allowlist
  and the three‑round approval loop (ADR-016). A dropped file or an approved
  write is the only way data leaves the sandbox.
- **No per‑request history leakage:** The cloud fallback (ADR-013) sends only the
  prompt, not the conversation history, when the user toggles "prompt only".
- **Rate‑limit / governor:** The governor samples every 30 s and can drop a tier
  or stop the engine (ADR-012). The API surface reflects the current governor
  status.

## Quick start (CLI example)

```bash
# 1. Ensure NanoMind is running with the local API opt-in
# 2. Send a chat completion:
curl -X POST http://127.0.0.1:11435/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "messages": [{"role":"user","content":"Hello"}],
    "max_tokens": 64,
    "temperature": 0
  }'

# 3. List available tools (gated by allowlist):
curl -X POST http://127.0.0.1:11435/v1/tools/list_files \
  -H "Content-Type: application/json" \
  -d '{}'
```
