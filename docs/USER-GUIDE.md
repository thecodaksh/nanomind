# NanoMind — User Guide

This is the guide for someone **using** NanoMind, not building it. For the
architecture, read [`DECISIONS.md`](./DECISIONS.md); for the security limits,
read [`SECURITY.md`](./SECURITY.md).

Built by [Codaksh Dev](https://codaksh.com/). The application and this
repository are [MIT](../LICENSE).

> **Version 0.1.0, closed beta.** Windows 10/11 x64 only. The app is not code-signed.
> Settings can show a newer GitHub release and open its page; it does not download
> or install the update. No installer has been published yet — see
> [Installing](#installing) for what that means today.

## 1. What you need

| | Minimum | Comfortable |
|---|---|---|
| OS | Windows 10/11, 64-bit | Windows 11 |
| Memory | 6 GB (T0, 0.8–2B model) | 16 GB (T2, 9B model) |
| CPU | Any x64 | One with AVX2 |
| Disk | ~1 GB free for a small model | 6–25 GB for larger models |
| GPU | Not required | Vulkan/CUDA build of the engine — **not shipped yet** |

Without AVX2 the app pins itself to T0 (Rescue) on purpose: the fast CPU kernels
are unavailable, and a bigger model would be unusably slow.

The engine is currently a **CPU-only build**. A machine with a GPU still runs on
the CPU; the header and the Machines pages will say `cpu`, and the engine log
contains `warning: no usable GPU found`. That is expected, not a bug.

## 2. Installing

There is no signed installer yet, so pick one of these:

**A. Run the portable build (if you were given one)**

1. Put `nanomind.exe` and `llama-server.exe` in the same folder.
2. Run `nanomind.exe`. Windows SmartScreen will warn because the binary is
   unsigned: *More info → Run anyway*.

**B. Build it yourself**

```bash
bun install
bun run build            # produces src-tauri/target/release/nanomind.exe
```

The release build needs the sidecar at
`src-tauri/binaries/llama-server-x86_64-pc-windows-msvc.exe`; the bundler copies
it beside the app as `llama-server.exe`. The build recipe is in
[`../src-tauri/binaries/README.md`](../src-tauri/binaries/README.md) and
[`../AGENTS.md`](../AGENTS.md).

**C. Work on the UI only**

```bash
bun run dev:ui           # browser at http://127.0.0.1:5173, demo data
```

The browser build marks itself `browser demo`: no model runs, no history is
saved, and the hardware numbers are sample data.

## 3. First run

A settings database that has never been through setup opens a short setup screen
before the chat shell; the History sidebar is not shown until it is finished.

1. NanoMind probes the machine once (CPU, cores, RAM, GPU name, NPU presence,
   AVX2) and picks a tier; the screen shows the tier, name and memory it landed
   on. **Plan** shows what each tier may use.
2. If a model is already on disk it is named and loads on the first message.
   Otherwise **Open Models** opens **Models** on **Add models** until something
   is on disk.
3. **Other tools** lists the three optional doors: the **Local API** switch
   (off by default, turned on here or in Settings), the CLI helper scripts in the
   source tree, and the MCP server built from `mcp/`. A key is not needed unless
   you add one in Settings. The switch stays locked while the engine runs.
4. If `%APPDATA%\NanoMind` holds conversations from an earlier install, the last
   step offers **Delete them and start clean** or **Keep them**. Installing or
   upgrading never deletes history by itself.
5. Press **Start** in the header. The first start loads the model into memory and
   can take a few seconds; the header shows `starting`, then `engine ready`.
6. Type in the chat box. Replies stream one token at a time.

The screen appears once: finishing it writes `onboarded` in the settings
database, and deleting that database brings it back.

The engine is not loaded automatically until you either press **Start** or turn
on **auto-load on start** on the Models page.

### Tiers

| Tier | Chosen when | Example model | Context |
|---|---|---|---|
| T0 Rescue | under 6 GB RAM, ≤ 2 cores, or no AVX2 | Qwen3.5 0.8B / 2B | 2,048 |
| T1 Baseline | 6–11 GB RAM | Qwen3.5 4B | 4,096 |
| T2 Standard | 12–23 GB RAM | Qwen3.5 9B / Gemma 4 E4B | 8,192 |
| T3 Large | 24–47 GB RAM | Qwen3.5 9B / Ministral 3 8B–14B | 16,384 |
| T4 High-end | 48 GB RAM or more | Qwen3.5 35B-A3B / gpt-oss-20b | 32,768 |

Tier names are memory bands, not hardware claims: the tier is picked from RAM,
core count and AVX2 alone. A machine with no usable GPU keeps the tier its RAM
earns and runs it on the CPU — the app never drops a tier for lack of a GPU, and
**Plan** says when the plan and the serving backend differ. The GPU the probe
actually found and the backend actually serving are shown separately on **This
machine**, and they are what the app reports.

### Models panel

The Models page lists three sources:

- **Catalog** — 12 verified GGUF entries in `assets/catalog.json`, each with a
  Hugging Face repo and a 64-hex SHA-256. Download only entries with a matching
  digest; mismatched downloads are refused and deleted.
- **Ollama** — models already pulled by Ollama, listed read-only from
  `%USERPROFILE%\.ollama\models`. Selecting one stores `ollama:<name>:<tag>` as
  the selection, and the engine hands the blob path straight to `llama-server`.
  Nothing is copied, edited or deleted from Ollama's tree.
- **Local** — GGUFs the user added by hand or downloaded from Hugging Face
  (ADR-014). A hand-added file is hashed once when it is added (seconds for a
  large GGUF) and the digest is shown, but nothing pins it to a publisher.
  "Remove" only forgets the entry; the file stays where the user put it.

### Cloud (opt-in)

1. Open the chat footer and toggle **Cloud**.
2. Enter your OpenRouter API key (or another provider that publishes pricing).
3. The footer shows the worst-case estimate — estimated input tokens (characters ÷ 4)
   plus the full 512-token output budget — priced from OpenRouter's public `/models`
   list. Prices are cached for the session.
4. Choose the scope: **This prompt only** (default) or **Recent turns** (last six
   messages, three exchanges).
5. Press send. The request leaves the machine only when cloud is armed and the
   scope is chosen. Without a key the request fails with an explicit message.

**Budget cap.** If a monthly cap is set, it is checked before the request leaves
the machine. A reached budget refuses the next message instead of sending it.
Months are UTC so a timezone change cannot split or double-count one ledger.

## 4. Using the app

### Chat

- Replies stream one token at a time into the assistant bubble.
- Empty streams (e.g. thinking disabled with no content) are shown as an error
  rather than a blank bubble.
- The hardware dashboard in the header shows the current decode rate (tokens/s),
  free RAM, battery state and temperature.

### Models

- Select a model and press **Set as default** to make it load on the next start.
- Toggle **auto-load on start** to have the engine start in the background when
  the app launches.
- Use **Open Models** → **Add models** to download or add GGUF files.
- Right-click a model and choose **Remove** to forget the entry (the file stays
  on disk for catalog/local entries; Ollama models are only unlisted).

### History

- Conversations are saved encrypted at the application layer. Bodies and titles
  are ChaCha20-Poly1305 ciphertext; row ids, timestamps, roles and message
  counts are visible on disk.
- Use the History sidebar to switch between conversations, search, or export.
- **Delete conversation** removes the conversation and all its messages.
- **Export conversation** produces a Markdown file.

### Local API (optional, off by default)

This lets another program on the same PC use the loaded model.

1. Stop the engine. Under **Settings → Local API**, turn the switch on, then
   start the engine again. The port is chosen at start, so it cannot change
   while the engine runs.
2. The settings row then shows the base URL: `http://127.0.0.1:11435/v1`.
3. Call it like any OpenAI endpoint. No key is needed unless you made one in
   Settings → Local API → API keys: name it, press **Create key**, copy the value
   and send it as `Authorization: Bearer <key>`. Keys apply at the next engine
   start, so stop the engine before adding one. The `model` field is ignored; the
   loaded model answers.

```bash
curl http://127.0.0.1:11435/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"model":"nanomind-local","messages":[{"role":"user","content":"hi"}],"max_tokens":64,"chat_template_kwargs":{"enable_thinking":false}}'
```

Send `"chat_template_kwargs":{"enable_thinking":false}` with every request. Without
it, the model writes its answer into a separate `reasoning_content` field and
`content` comes back empty, which most clients show as a blank reply. Measured on
this machine: without the flag a 24-token answer was all reasoning and no text;
with the flag the same prompt answered "Hello!" in 3 tokens.

While it is on, **any** program running as you can use the model and read its
replies. It exists only while NanoMind runs with the engine on. Turn it back off
on a shared machine.

### Engine packs (optional)

On a machine whose tier plans a GPU (T2 and above), **Settings → Engine → Vulkan
engine pack** offers a download of the pinned llama.cpp Vulkan build (about 30 MB
from a GitHub release). The app checks its SHA-256 before unpacking, keeps only
`llama-server.exe` and its DLLs in app data under `packs/vulkan/`, and refuses
the pack unless the build reports a Vulkan device.

- The switch is off after the download. Turn it on to use the pack; stop the
  engine first. The next start reports `vulkan` as the backend.
- The CPU sidecar, with its DLLs, stays in the installer. No pack downloads without a click.
- On the Intel laptop measured here, Vulkan made prompt processing faster but
  token generation a little slower than the CPU engine at `-ngl 20`. See
  `docs/PERFORMANCE.md`.

**Settings → Engine → CUDA engine pack** is the opt-in NVIDIA path. It downloads
two pinned llama.cpp `b13409` archives (CUDA 12.4 engine and runtime, about
780 MB together), checks both SHA-256 digests, keeps `llama-server.exe` and the
DLLs in app data under `packs/cuda/`, and refuses the pack unless the build
reports a CUDA device. Only one pack can be on at a time; `engine_pack` holds
`cpu`, `vulkan` or `cuda`.

- Needs an NVIDIA card with a CUDA 12.x driver. On a machine without one the
download is refused at the device probe and the CPU engine stays in use.
- With a CUDA device the engine reports `cuda` in the header, passes `-ngl` and
  `-cmoe` (experts on the CPU for MoE files). Decode speed on an NVIDIA card is
  not measured yet.

### Running in the tray (optional)

NanoMind has a tray icon. Its menu has **Open NanoMind**, **Start engine**,
**Stop engine** and **Quit NanoMind**.

**Settings → Engine → Keep running in the tray** makes the close button hide the
window instead of quitting. The engine stays loaded, so the Local API, the CLI
script and the MCP server keep working with no window open.

- **Quit NanoMind** in the tray is the real exit. It stops the engine.
- The setting is off by default: a normal close still ends the app.
- Tray mode does not turn the Local API on. That stays a separate switch.

**Start with Windows** (Settings → Engine) opens NanoMind in the tray when you
sign in, with no window. It adds one value to your own Run key:
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `NanoMind`, set to
`"<install path>" --hidden`.

- No administrator rights are needed.
- The uninstaller removes the value, so a removed app does not try to launch.
- Turning the switch off deletes it at once.
- A development build registers the debug exe path; use it only if that is what
you want to start at sign-in.

### Command line (optional)

`scripts/nanomind.sh` sends one question to the Local API and prints the answer.
It needs `curl` and the Local API on. It does not build anything, needs no key
and does not use Python.

```bash
scripts/nanomind.sh "Explain CRDTs in two sentences"   # Git Bash
echo "summarise this" | scripts/nanomind.sh            # prompt from stdin
scripts/nanomind.sh -n 512 "..."                       # longer answer
```

`scripts/nanomind.cmd` runs the same script from cmd.exe or Explorer. It needs
Git for Windows. Settings: `NANOMIND_PORT` (default 11435) and
`NANOMIND_MAX_TOKENS` (default 256). Exit codes: 0 answer, 1 no answer text,
2 bad use or the Local API is not answering.

### MCP server (optional, for Claude Desktop and other clients)

`mcp/` holds a small stdio MCP server, `nanomind-mcp.exe`. It offers two tools,
`chat` and `list_models`, and calls the Local API, so the switch above must be
on.

1. Build it:

   ```bash
   cd mcp
   cargo build --release
   ```

2. Open `%APPDATA%\Claude\claude_desktop_config.json` and add this entry. Keep
   other entries. Write each `\` as `\\`:

   ```json
   {
     "mcpServers": {
       "nanomind": {
         "command": "C:\\Users\\<you>\\AppData\\Local\\NanoMind\\nanomind-mcp.exe",
         "args": [],
         "env": { "NANOMIND_PORT": "11435" }
       }
     }
   }
   ```

3. Close Claude Desktop fully, then open it again. The two tools appear in the
   tools menu. Try: "Use the nanomind chat tool and ask what 7 times 6 is."

**VS Code.** Put the same entry in `.mcp.json` at the workspace root and add
`"type": "stdio"` to it. VS Code 1.146 and newer reads that file, under
`mcpServers`; the older `.vscode/mcp.json` (`servers`) is deprecated. Reload the
window, open Chat, and switch the session to **agent mode**: the tools are not
offered in plain chat mode. The `command` must be the full path to the exe.

File tools are **not** exposed over MCP. The folder allowlist and the approval
click stay in the app, where another program cannot reach them. Details are in
`docs/MCP-SPEC.md`.

`GET /v1/models` lists one entry, `nanomind-local`, and the API is on port 11435
only.

### Cloud

- The Cloud toggle in the chat footer is **per-session**. It arms for the
  current session only; closing and reopening the app disarms it.
- The provider and key are stored in Windows Credential Manager under
  `NanoMind` / `cloud-key:<id>`. The key never appears in the UI, logs or SQLite.
- Remove a key with the **Clear key** button.
- A monthly budget cap (set in Settings → Cloud) is enforced before the next
  cloud request.

## 5. Troubleshooting

| Problem | Cause | Fix |
|---|---|---|
| Engine won't start | Model file missing or corrupted | Re-download or add a different model |
| `warning: no usable GPU found` | CPU-only build; machine has a GPU | Expected — the app runs on CPU; tier and backend are reported separately |
| Cloud request fails | No API key or key invalid | Add a valid key in Settings → Cloud |
| History appears corrupted | Database issue | Delete the database and start clean (does not affect models) |
| SmartScreen warning on first run | Binary is unsigned | Click *More info → Run anyway* |

## Known gaps

- CUDA pack is tested only up to the device probe: this machine has no NVIDIA
  GPU, so its speed on an NVIDIA card is not measured.
- Settings shows a newer release and opens its page. The app does not download or install it, so each new build is still a manual install.
- No code signing: the binary is unsigned; future releases will be signed.
- No CLI binary: `scripts/nanomind.sh` / `scripts/nanomind.cmd` call the Local
  API, but there is no standalone `nanomind` executable.
- MCP exposes chat only: `chat` and `list_models`. File tools stay in the app.
- No MCP installer: build `mcp/` with `cargo build --release` yourself.