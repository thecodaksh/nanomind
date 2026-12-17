# Internal API — Tauri commands and channels

**Status:** reflects the code on 8 Dec 2026. Supersedes every earlier version
of this file. If this file and `src-tauri/src/lib.rs` disagree, the code wins
and this file is the bug.

## How the bridge works

- The frontend calls `invoke` from `@tauri-apps/api/core`.
- Rust arguments are snake_case; Tauri maps the JS camelCase keys used in
  `src/lib/api.ts` (`modelId`, `conversationId`, `apiKey`, `onEvent`).
- Every command returns a Promise. A failure is a rejected promise whose value
  is a human-readable `String`. There are no numeric error codes and no error
  payload type; the UI shows the string as it is.
- Streaming uses `tauri::ipc::Channel<T>` passed as an argument. There are no
  global `emit`/`listen` events.
- **64 commands.** `invoke_handler` in `lib.rs` is the list of record.
- In a plain browser (`bun run dev:ui`) `src/lib/api.ts` answers every call from
  demo data and a canned reply, and the UI marks itself `browser demo`. No
  command below runs outside the desktop app.

## Hardware and machine

| Command | Args | Returns | Notes |
|---|---|---|---|
| `get_hardware` | — | `Hardware` | Probe result, computed once at startup. |
| `system_sample` | — | `Sample` | Live free RAM, battery/AC, CPU temp when the ACPI zone or the `_TZ.CPUZ` counter exists, and the last measured decode rate. Polled every 5 s by the UI. |

## Engine

| Command | Args | Returns | Notes |
|---|---|---|---|
| `start_engine` | — | `Status` | Spawns `llama-server` and polls `/health` for up to 60 s. Resolves only when the engine answers; rejects with the reason and the log path otherwise. Rejects before spawning when the selected catalog model belongs only to a larger tier than this machine (ADR-003), naming both tiers. |
| `stop_engine` | — | `Status` | Kills and reaps the child. |
| `engine_status` | — | `Status` | Reaps an exited child before answering, so `ready` can never outlive the process. |
| `select_model` | `{ modelId }` | `Status` | Remembers the next model to load; refused while the engine runs. Accepts a catalog id, `ollama:<name>:<tag>`, or a registered `local:<file>` id. |
| `set_local_api` | `{ on }` | `Status` | Opt-in stable endpoint for other programs on `127.0.0.1:11435` (ADR-015). No key until one is created. Refused while the engine runs; the saved preference applies at the next start. |
| `list_api_keys` | — | `ApiKey[]` | Named keys for the Local API: `{ id, name, key, created_at }`. The value is read from Credential Manager, so the list can copy it; `key` is empty when the credential is gone. |
| `create_api_key` | `{ name }` | `ApiKey[]` | Generates `nm_` + 48 hex, saves it in Credential Manager under `local-key:<id>`, and returns the new list. At most 20 keys; refused while a running engine serves the Local API. |
| `delete_api_key` | `{ id }` | `ApiKey[]` | Deletes the credential and its list entry. Refused while a running engine serves the Local API, because the accepted list is fixed at spawn. |
| `pack_status` | — | `PackStatus[]` | The optional acceleration packs (ADR-005), Vulkan and CUDA: `{ id, label, installed, active, bytes, tag }` each. `active` is false when the setting names another engine or the files are missing. |
| `install_pack` | `{ pack, onEvent }` | `PackStatus[]` | Downloads the pinned llama.cpp `b13409` archives for `pack` (`vulkan`: one win-vulkan-x64 zip; `cuda`: win-cuda-12.4-x64 engine zip plus cudart-12.4 runtime zip) from GitHub Releases, checks each SHA-256, unpacks `llama-server.exe` and root DLLs into app data `packs/<pack>/`, and refuses the pack unless `--list-devices` reports a Vulkan or CUDA device. Progress uses `ModelProgress`. Refused while the engine runs. |
| `set_engine_pack` | `{ pack }` | `PackStatus[]` | Chooses the engine: `cpu`, `vulkan` or `cuda`. Applies at the next engine start. Refused while the engine runs, and refused when the pack is not installed. |

`Status.backend` is what the sidecar reports it can use
(`llama-server --list-devices`, run once per session), and
`Status.planned_backend` is what the tier asks for. They differ when the machine
has a GPU but the active sidecar is the CPU build (the default) — the app then
serves on the CPU and says so. With a pack turned on, the probe runs against
the pack and reports `vulkan` or `cuda`. `-ngl` is only passed when a device was
seen and `-cmoe` only for a CUDA device.

`Status.error` carries the reason a crashed or failed engine is not running, and
is cleared on the next successful start.

## Chat

| Command | Args | Returns | Notes |
|---|---|---|---|
| `chat` | `{ request, onEvent }` | `null` | Streams the local reply over `Channel<ChatEvent>` and resolves when the stream ends. Measured decode rate is fed to the governor, never returned to the UI. When at least one tool root is allowed, `agent::chat` wraps this in up to three tool rounds and emits `tool` events; a `write_file` call first emits `approval` and waits for `tool_approve`. |
| `stop_chat` | — | `null` | Ends the reply that is streaming at its next chunk boundary. The partial answer stays and is saved; the engine keeps running, and the next request clears the flag. |
| `cloud_chat` | `{ request, onEvent }` | `f32` | Same event stream from the selected cloud provider (OpenRouter by default). The rate is currently ignored by `api.ts`. |

`request` is `{ messages: ChatMessage[], max_tokens?: number, temperature?: number }`
with `ChatMessage = { role, content, tool_calls?, tool_call_id? }` — the two tool
fields are set only by the agent loop, never by the UI.

`max_tokens` defaults to 1024; cloud defaults to 512.

**Context budget.** Before sending, the backend reserves the reply plus 64 tokens
of template headroom, keeps leading system messages, and drops the oldest turns
until the rest fits the engine's context window; the newest turn is always kept.
Trimming starts with headroom: it also drops the oldest kept turns until about a
quarter of the window (at most 1,200 tokens) is free, so the engine's cached
prompt prefix survives the next several messages instead of being re-read on
every one. When anything is dropped the channel emits `trimmed` first, so the UI
can say so.

## Models

| Command | Args | Returns | Notes |
|---|---|---|---|
| `model_catalog` | — | `Entry[]` | Catalog plus whether each file is on disk. |
| `ollama_models` | — | `OllamaEntry[]` | GGUF blobs Ollama already downloaded, read-only. Newest first. |
| `download_model` | `{ modelId, onEvent }` | `string` | Resumable, SHA-256 checked. Resolves with the final path only after the digest matches. Refuses entries without a 64-hex digest. |
| `delete_model` | `{ modelId }` | `null` | Removes the model and any `.part`. Refused while that model is loaded, and clears a saved default that pointed at it. |
| `hf_search` | `{ query }` | `HfRepo[]` | Public Hugging Face API, no token. GGUF repos by downloads, or matching `query`; 30 results. Rejects with the reason for 429/503. |
| `hf_files` | `{ repo }` | `HfFile[]` | `.gguf` files in a repo, smallest first, each with the LFS SHA-256. Files without a 64-hex digest are dropped. |
| `hf_download` | `{ repo, path, sha256, onEvent }` | `LocalModel` | Same resumable, verify-then-rename path as `download_model`, then registered. Refuses anything but a 64-hex digest. |
| `local_models` | — | `LocalModel[]` | GGUFs the user added, read from `local-models.json`. |
| `add_local_model` | `{ path }` | `LocalModel` | Needs a full path to a GGUF; hashes the file, records path, size and SHA-256. The file is never copied. |
| `scan_local_models` | `{ dir? }` | `Candidate[]` | GGUF files up to three folders deep in `dir` (default: Downloads), each with a `registered` flag. |
| `remove_local_model` | `{ id }` | `null` | Forgets the entry and clears a selection or default pointing at it. The file stays on disk. |

## History

Encrypted at the application layer; see `SECURITY.md`.

| Command | Args | Returns | Notes |
|---|---|---|---|
| `store_status` | — | `StoreStatus` | Path, scheme, row counts. If the keyring or database failed at startup the command rejects with that message. |
| `list_conversations` | — | `Conversation[]` | Newest first. |
| `search_history` | `{ query, limit? }` | `HistoryHit[]` | Case-insensitive substring over titles and message bodies, newest conversation first, one hit per conversation (`role` and `snippet` come from the newest matching message; `null` when only the title matched). Bodies are encrypted, so Rust decrypts rather than using SQL `LIKE`. Queries under two characters return nothing; `limit` defaults to 20 and is clamped to 50. |
| `create_conversation` | `{ title }` | `Conversation` | The UI supplies `"New chat"`. |
| `rename_conversation` | `{ id, title }` | `null` | |
| `delete_conversation` | `{ id }` | `null` | Messages cascade. |
| `conversation_messages` | `{ id }` | `StoredMessage[]` | Oldest first. |
| `append_message` | `{ conversationId, role, content }` | `StoredMessage` | Called by the UI for the user turn and the finished answer. |
| `truncate_messages` | `{ conversationId, keep }` | `null` | Deletes every message after the first `keep`, oldest first. Regenerate and edit-and-resend call it before the replacement turn, so stored history matches the screen. |
| `replace_message` | `{ id, content }` | `null` | Rewrites one stored message in place. Edit-and-resend and regenerate call it after `truncate_messages`. |
| `export_conversation` | `{ id }` | `string` | Markdown. The UI turns it into a download; nothing is written by Rust. |

## Cloud

| Command | Args | Returns | Notes |
|---|---|---|---|
| `cloud_status` | — | `CloudStatus` | Selected provider, its endpoint and model, whether a key is saved, and the preset list. The key itself never crosses IPC. |
| `cloud_set_provider` | `{ providerId, baseUrl?, model? }` | `CloudStatus` | A preset id or `custom`. A custom base URL must be https (http is accepted only for localhost). Model ids are remembered per provider. |
| `cloud_set_key` | `{ apiKey }` | `CloudStatus` | Stored in Credential Manager as `cloud-key:<id>`; the old `openrouter-key` slot is read as a fallback and removed on first save. |
| `cloud_clear_key` | — | `CloudStatus` | One button, no confirmation. |
| `cloud_set_budget` | `{ budget }` | `CloudStatus` | Monthly cap in US dollars; `0` clears it. A reached cap refuses the next `cloud_chat` before the request is sent. Rejects negative or non-finite values. |
| `cloud_price` | — | `Price \| null` | `null` means the provider publishes no price list NanoMind can read, not a failure. Only OpenRouter currently reports pricing. Fetched only when the user arms cloud, never at startup. |

## File tools

| Command | Args | Returns | Notes |
|---|---|---|---|
| `attachment_limit` | — | `number` | Bytes one attachment may have on this machine. `attach::limit`: half the served context window, counted at 2 bytes a token; 32 KiB at most and 8 KiB under 8 GB of RAM. The paperclip's tooltip shows this number. |
| `read_attachment` | `{ path }` | `Attachment` | One file the user dropped on the window, read once for the next message: UTF-8 text only, capped at `attachment_limit`. No folder allowlist applies — the drop is the permission — and nothing is stored. Refuses folders, binaries and oversized files with the reason. |
| `pick_attachment` | — | `Attachment \| null` | Opens the native file picker (paperclip in the composer) titled with the cap, then reads the chosen file with the same rules as a drop. `null` means the user cancelled. |
| `tool_roots` | — | `string[]` | Folders the model may read. Empty means the model gets no tools and `chat` is a plain reply. |
| `tool_add_root` | `{ path }` | `string[]` | The path is canonicalised and must be an existing folder; stored in the settings table. |
| `tool_remove_root` | `{ path }` | `string[]` | Clears the stored list when the last root goes. |
| `tool_audit` | `{ limit? }` | `ToolAudit[]` | Newest first, `limit` clamped to 1–200, default 20. |
| `tool_approve` | `{ id, allow }` | `null` | Answers one pending `write_file` request by the id its `approval` event carried. An unknown id (the request already timed out) is ignored. |

Five tools are offered to the local model. `list_files`, `read_file` and
`search_files` read; `write_file` and `make_folder` change. A path is resolved by
canonicalising it against a root, so `..`, an absolute path and a symlink that
points out are refused. Reads are UTF-8 only, capped at 32 KiB; listings stop at
200 entries; a search returns at most 60 `path:line: text` hits over files up to
256 KiB and skips hidden folders. `write_file` writes at most 64 KiB of UTF-8,
refuses to replace a file over 1 MiB, and copies the previous contents to
`%APPDATA%\NanoMind\trash` before the new bytes land; `make_folder` creates one
folder whose parent already exists. Neither runs until the user answers its
`approval` event with `tool_approve`; 180 s without an answer is a deny. There is
no rename, delete or execute path.

## Governor

| Command | Args | Returns | Notes |
|---|---|---|---|
| `governor_status` | — | `Notice \| null` | The undismissed pause/downgrade notice, if any. Polled every 5 s. |
| `dismiss_governor` | — | `null` | Clears the notice; it does not undo the action. |

## Startup preferences

| Command | Args | Returns | Notes |
|---|---|---|---|
| `model_settings_cmd` | — | `ModelSettings` | Saved default model, auto-load flag, tray setting and autostart flag. |
| `set_default_model` | `{ modelId: string \| null }` | `ModelSettings` | `null` clears. The id must be a catalog entry, an Ollama model that exists now, or a registered `local:` file. |
| `set_auto_load` | `{ on: boolean }` | `ModelSettings` | When on, the app starts the engine in the background at launch. |
| `set_run_in_background` | `{ on: boolean }` | `ModelSettings` | When on, closing the window hides it to the tray instead of quitting; the engine and the Local API stay up (ADR-018). |
| `set_autostart` | `{ on: boolean }` | `ModelSettings` | When on, writes `HKCU\…\Run\NanoMind = "<exe>" --hidden`, so a sign-in starts the app in the tray (ADR-019). Off deletes the value. |
| `onboarding_done` | — | `boolean` | `false` when the settings table has no `onboarded` row, which is what makes a fresh database open the first-run screen. A store that cannot answer rejects; the UI then skips setup rather than blocking. |
| `complete_onboarding` | — | `null` | Writes `onboarded = 1`, so the first-run screen is not shown again for this database. |
| `open_homepage` | — | `null` | Opens `https://codaksh.com/` in the browser. The address is fixed. |
| `check_update` | — | `UpdateNotice \| null` | One read of `https://api.github.com/repos/thecodaksh/nanomind/releases`. `null` when no published release has a higher `major.minor.patch` than this build, or the list could not be read. Sends no machine data. Does not download an installer. |
| `open_release` | `{ url: string }` | `null` | Opens that URL only when it is `https://github.com/thecodaksh/nanomind/releases/` plus a release path. |

## Channel payloads

```ts
type ChatEvent = {
  kind: "token" | "reasoning" | "trimmed" | "done" | "error" | "tool" | "approval";
  text: string;   // for "tool": one line, e.g. "read note.txt · 24 bytes"
  id?: number;    // for "approval": the id `tool_approve` expects
};

type ToolAudit = {
  at: number;
  tool: string;
  detail: string;  // the request (path or JSON arguments, clipped), never file contents
  ok: boolean;
};

type Progress = {
  kind: "start" | "progress" | "done";
  done: number;   // bytes
  total: number;  // bytes, 0 when the server sent no length
  text: string;   // "resuming", "already downloaded", "verified", or an error
};
```

`reasoning` is a thinking model's internal text; the app disables thinking for
local chat, so it normally does not appear. `error` also ends the stream.

## Types

All field names are snake_case on the wire, as Tauri serializes them.

```ts
type Hardware = {
  cpu: string; cores: number; threads: number; ram_gb: number;
  gpu: string | null; npu: boolean; avx2: boolean;
  tier: number;            // 0..4
  tier_name: string;
  backend: string;         // the tier's plan: cpu | vulkan | cuda
  summary: string;
};

type Status = {
  running: boolean; ready: boolean;
  model: string; tier: number;
  backend: string;          // serving backend, probed from the sidecar
  planned_backend: string;  // what the tier asks for
  port: number;             // 0 until started
  local_api: boolean;       // stable port for other programs
  local_api_url: string | null;  // http://127.0.0.1:11435/v1 when on
  selected: string | null;
  error: string | null;     // why it is not running
};

type Sample = {
  tok_per_s: number | null;      // measured on the last reply
  free_ram_mb: number | null;
  battery_percent: number | null;
  on_ac: boolean;
  temp_c: number | null;
};

type Notice = { kind: "downgrade" | "pause"; text: string; at: number };

type Entry = {
  tier: number; tier_name: string;
  ctx: number; gpu_layers: number; slots: number;
  id: string; params: string; quant: string; file: string; size_gb: number;
  repo: string; verified: boolean;
  installed: boolean; installed_gb: number | null;
  caps: string[];       // chat | think | code | vision | tools
  recommended: boolean;
};

type OllamaEntry = { id: string; name: string; size_gb: number; modified: number };

type Conversation = {
  id: number; title: string; updated_at: number; messages: number;
};

type StoredMessage = {
  id: number; conversation_id: number;
  role: "system" | "user" | "assistant";
  content: string; created_at: number;
};

type StoreStatus = {
  path: string; scheme: string; conversations: number; messages: number;
};

type CloudStatus = {
  configured: boolean;
  provider: string;   // preset id or "custom"
  label: string;
  base_url: string;
  model: string;
  pricing: boolean;   // provider publishes a price list we can read
  custom: boolean;
  presets: { id: string; label: string; base_url: string; model: string }[];
  budget: number;     // monthly cap in US dollars; 0 = no cap
  spent: number;      // recorded spend for the current UTC month
  tokens: number;     // tokens reported this month
};

type Price = {
  model: string;
  prompt: number;      // US dollars per input token
  completion: number;  // US dollars per output token
};

type ModelSettings = {
  default_model: string | null;
  auto_load: boolean;
  run_in_background: boolean;
  autostart: boolean;
};
```