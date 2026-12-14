# NanoMind CLI Specification

> **Status: script only — no `nanomind` binary ships.** `scripts/nanomind.sh`
> and `scripts/nanomind.cmd` send one question to the Local API and print the
> answer. They need `curl` and the Local API switch on; no build, no Python. A
> key is needed only when one was created in Settings → Local API; set
> `NANOMIND_API_KEY` to it. Measured on a real engine: `scripts/nanomind.sh "Say
> hello"` answered "Hello!" in 3 tokens.

**Purpose:** Chat with the model NanoMind already has loaded, over the local API
port (`127.0.0.1:11435`). The script inherits the model from the running app. It
does not change models, and it does not add or loosen any tool permission.

## Requirements

- NanoMind open, engine running, **Settings → Local API** switched on. The port is
  chosen when the engine starts, so restart the engine after the switch.
- `curl`. Git Bash on Windows brings it.
- Optional: `jq` or `node` to print just the answer text. Without either, the raw
  JSON response is printed.

## Configuration

| Variable | Default | Description |
|---|---|---|
| `NANOMIND_PORT` | `11435` | Port the Local API listens on (`-p PORT`) |
| `NANOMIND_MAX_TOKENS` | `256` | Tokens to generate (`-n N`) |
| `NANOMIND_EXE` | `%LOCALAPPDATA%\NanoMind\nanomind.exe` | Not used by the script; the app must already be running |

There is no serve environment variable. The older `NANOUND_SERVE` note was
written before the final design and does not exist in the code.

## Usage

```bash
scripts/nanomind.sh "Explain CRDTs in two sentences"   # Git Bash
scripts/nanomind.cmd "..."                              # cmd.exe or Explorer
echo "summarise this" | scripts/nanomind.sh
scripts/nanomind.sh -n 512 -p 11435 "..."
```

`-h` prints the same usage. The prompt is everything after the options, joined
with spaces; with no argument, it is read from stdin. An empty prompt is refused.

## Startup check

Before sending, the script polls `GET /v1/models` for up to 2 seconds. If nothing
answers, it says so and exits 2. It never starts the app for you: the app's model,
key and allowlist are its own state, and a second instance would not share them.

## Request

```json
POST http://127.0.0.1:11435/v1/chat/completions
{
  "model": "nanomind-local",
  "messages": [{ "role": "user", "content": "<prompt>" }],
  "max_tokens": 256,
  "temperature": 0,
  "stream": false,
  "chat_template_kwargs": { "enable_thinking": false }
}
```

- **`model`** — ignored by the server; the loaded model answers.
- **`chat_template_kwargs`** — the script always sends `enable_thinking: false`.
  Without it, this model writes its answer into `reasoning_content` and
  `content` comes back empty. Measured: a 24-token answer with no text, then
  "Hello!" in 3 tokens with the flag.
- **No history** — one user message per call. The app's chat history is not sent.

## Output and exit codes

The answer text comes from `.choices[0].message.content`, or
`.choices[0].delta.content` if a server ever streams. On success the text is
printed and nothing else.

| Code | Meaning |
|---|---|
| `0` | answer printed (or raw JSON when no parser is installed) |
| `1` | response had no reply text; the raw JSON went to stderr |
| `2` | bad usage, empty prompt, or no Local API at the URL |

## Not in this script

- **No model switching.** The loaded model answers. To change it, load another
  model in the app and restart the engine.
- **No tools.** `/v1/tools/*` endpoints do not exist in this build. The folder
  allowlist and the approval prompt (ADR-016) live in the app's agent loop, which
  a plain HTTP client cannot reach. Any document that lists those endpoints as
  live is wrong.
- **No MCP here.** A separate stdio MCP server exists in `mcp/` (`nanomind-mcp.exe`)
  with `chat` and `list_models`. The CLI does not use it; both call the same Local
  API.
- **No persistent session.** One request, one answer, exit.

## Quick start

```bash
# 1. NanoMind open, engine running, Settings > Local API on
# 2. Ask something:
scripts/nanomind.sh "What is a token?"
# 3. Or use a raw OpenAI client:
curl -s http://127.0.0.1:11435/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"model":"nanomind-local","messages":[{"role":"user","content":"What is a token?"}],"max_tokens":64,"chat_template_kwargs":{"enable_thinking":false}}'
```
