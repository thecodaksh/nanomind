# NanoMind — Architecture Decisions

Recorded 30 Nov 2026. Supersedes the stack assumptions in `00-ARCHITECTURE.md`,
`01-PHASE-1-MVP.md`, `02-PHASE-2-HARDWARE.md` and `04-PHASE-4-AGENTIC.md`.
Each decision states what it replaces, because an AI IDE that reads the old docs
will otherwise generate the old design.

---

## ADR-001 — One engine: `llama-server` as a sidecar. No Python in the hot path.

**Status:** accepted · **Supersedes:** Python sidecar (`llama-cpp-python`), PyO3

`llama.cpp` shipped **v1.0.0 on 13 Nov 2026**. `llama-server` is now a hardened
OpenAI-compatible HTTP server with SSE streaming, function calling (`--jinja`),
schema-constrained JSON, speculative decoding, continuous batching, parallel
slots, `/v1/embeddings`, `/v1/rerank`, and `--api-key`.

One prebuilt `llama-server.exe` per backend replaces the Python inference layer,
the Rust↔Python bridge, LangChain and PyInstaller entirely.

**Consequences**

- The app is Rust + a child process. No Python runtime, no `pip`, no `.venv`,
  no `"python is not in PATH"` support tickets.
- The agent loop is ~200 lines of Rust calling `/v1/chat/completions` with tools.
  LangChain is not used anywhere.
- `llama-cpp-python` (0.3.38, 23 Nov 2026) is still maintained but vendors an
  older llama.cpp. Do not reintroduce it.
- Pin the engine: `v1.0.0`, or one `bNNNNN` nightly. Never float.
- On this machine the pin is the source commit `bf062c6` (`1.1.0-dev`), because
  GitHub release downloads fail here; the build recipe is in `AGENTS.md`.

**Rejected alternatives:** PyO3 (blocks engine upgrades, needs MSVC per user),
bundled CPython (PyInstaller + OpenVINO + `llama-cpp-python` is the single most
fragile packaging combination in this plan), vendored `llama-cpp-rs`.

**Trim in one step, with headroom (8 Dec 2026).** `llm::fit` used to drop one
turn per message once a chat filled the window. That moved the start of the
prompt every time, so llama-server could not reuse the cached prefix and re-read
the whole kept history: measured on the installed 0.8B at 8192 context, 5,971
tokens took 17.4 s and 4,190 tokens took 11.9 s, on every turn. Qwen3.5 uses
sliding-window attention and the engine refuses `--cache-reuse` and `--swa-full`
for it, so the engine cannot be told to shift its cache instead. `fit` now trims
with headroom: when it first drops anything it also drops the oldest kept turns
until about a quarter of the window (capped at 1,200 tokens) is free. The prefix
then stays the same for the next several messages and they prefill only their own
tokens (290 ms measured, versus 21.7 s for the first send of that history). The
cost is that a long chat forgets its oldest turns a few messages sooner.

---

## ADR-002 — Windows-only for v1.

**Status:** accepted · **Supersedes:** three-platform CI in `GitHub_Actions_CI-CD.md`

Hardware detection is WMI/DXGI-based, code signing is Windows-only, and the
target user is a Windows laptop owner. macOS/Linux builds are a v2 problem and
would triple the sidecar matrix.

---

## ADR-003 — Hardware tiers are the product, not a settings page.

**Status:** accepted

Five tiers, chosen automatically at first run. Ship the table, not a dropdown.

| Tier | Trigger | Backend pack | Model (Q4_K_M) | Server flags |
|---|---|---|---|---|
| T0 Rescue | < 6 GB RAM, ≤ 2 cores, or no AVX2 | `cpu-x64` | Qwen3.5-2B / 0.8B | `-c 2048 -np 1 -t cores` |
| T1 Baseline | 6–11 GB RAM | `cpu-x64` | Qwen3.5-4B | `-c 4096 -np 1 -t cores` |
| T2 Standard | 12–23 GB | `vulkan-x64` (plan) | Qwen3.5-9B / Gemma 4 E4B | `-ngl N -c 8192 -t cores` |
| T3 Large | 24–47 GB | `vulkan-x64` (plan) | Qwen3.5-9B / Ministral 3 8B / Ministral 3 14B | `-ngl 99 -c 16384 -np 2 -t cores` |
| T4 High-end | ≥ 48 GB | `cuda-13.5` or Vulkan | gpt-oss-20b / Qwen3.5-35B-A3B / Gemma 4 26B-A4B | `-cmoe -c 32768 -np 4 -t cores` |

**As built (2 Dec 2026):** `-t` is the physical core count on every tier;
measured faster than `cores-1` on the 16-core Lunar Lake part this was tuned on.
`-ngl` and `-cmoe` are passed only when `llama-server --list-devices` reports a
GPU device of that kind. The shipped sidecar is CPU-only and answers `(none)`,
so a T2 machine runs the CPU kernels while the UI reports `cpu` as the serving
backend and `vulkan` as the tier's plan. The plan is never reported as the
backend.

**No GPU requirement (5 Dec 2026).** T2+ is not gated on a GPU. Audit §3.4 asked
whether a 16 GB machine with no usable GPU should be demoted to T1; it should
not. The tier is a memory band, and dropping a band would cost the 9B model and
half the context on a machine that can run both on the CPU. The offload flags are
conditional instead: `-ngl` and `-cmoe` are passed only when
`llama-server --list-devices` reports a device, so a CPU-only build serves the
same model, context and slots, `Status.backend` says `cpu`, and
`Status.planned_backend` keeps the tier's plan. The Plan page says so under the
tier card when the two differ.

**Tier fit is checked at start (5 Dec 2026).** A catalog model belongs to the
smallest tier that lists it (`qwen3.5-9b` is in T2 and T3, so it is a T2 model).
`Engine::pick_model` refuses a model whose smallest tier is larger than the
machine's, in a message that names both tiers and where to pick another, and it
never spawns the sidecar under a plan that cannot hold the model. Ollama ids and
local GGUFs carry no tier claim and are still allowed; the check covers only what
the catalog classifies. This closes audit §3.7: a default saved on a bigger
machine is no longer attempted after the machine drops a band.

**Naming (3 Dec 2026):** tiers are memory bands — T2 **Standard**, T3 **Large**.
The tier comes from RAM, cores and AVX2 only, so no tier name may assert a GPU;
the GPU the probe found (`gpu`) and the serving backend (`backend`) are reported
in their own fields and rendered on **This machine**. A test in `hw.rs` fails if
a tier name contains "GPU".

Model families current in Nov 2026: **Qwen3.5** (0.8B/2B/4B/9B, 262k ctx, vision,
Apache-2.0), **Gemma 4** E2B/E4B/12B, **Granite 4.2** 3B/8B (tool calling),
**Phi-4-mini** 3.8B (MIT), **Ministral 3** 3B/8B/14B. On ≥32 GB, MoE models
(35B-A3B) are the right pick: they are far faster on CPU than their size implies.

---

## ADR-004 — NPU is a battery mode, not the default target.

**Status:** accepted · **Supersedes:** `02-PHASE-2-HARDWARE.md` premise

llama.cpp can target an Intel NPU (`GGML_OPENVINO_DEVICE=NPU`), and its own docs
warn "keep the context small". Measured on Lunar Lake: **10.8 tok/s decode at
0 context, under 1 tok/s at 8k** — slower than the CPU, collapsing with context.
OpenVINO GenAI's NPU path additionally needs INT4 static-shape export via
`optimum-cli` with hard prompt-length limits.

**Consequences**

- Default backend: the CPU build for T0–T1 and Vulkan for T2–T4 — and only when the shipped sidecar reports a GPU device. The UI reports the backend that is actually serving, which is `cpu` for the current CPU-only build.
- NPU is offered only as a low-power/short-context mode, and the UI must say so.
- Drop `openvino-genai`, IPEX-LLM (archived Jan 2026) and DirectML from the main path.
- The differentiator is the **thermal/battery governor plus honest tok/s**, not the NPU.

---

## ADR-005 — Installer stays small; acceleration packs download on demand.

**Status:** accepted

CPU archive ≈ 30–50 MB, Vulkan ≈ 60 MB, CUDA with DLLs 700 MB–1 GB. A silent
1 GB download on a 4 GB laptop is unacceptable.

- The ~15 MB Tauri installer ships the CPU pack only.
- After probe, fetch the matching pack from GitHub Releases into app data.
- Verify SHA-256 before first use; refuse on mismatch.
- Default to **Vulkan** for high-end (one pack covering NVIDIA, AMD and Intel);
  CUDA only when the user explicitly opts in.

**Amendment 17 Dec 2026 — Vulkan pack wired in.** The source build of the
Vulkan sidecar was slower than the CPU build for the T2 flag on the reference
laptop (see `PERFORMANCE.md`), so the pack is not switched on by default. The
installer still ships the CPU sidecar. **Settings → Engine → Vulkan engine pack**
downloads the pinned llama.cpp `b13409` release asset
`llama-b13409-bin-win-vulkan-x64.zip` (SHA-256
`11a99e65b80cf62eb4b69574a8a4c3314207a63f327ffa1cf2864c1224dae624`) into app
data `packs/vulkan/`, checks the digest before unpacking, keeps only
`llama-server.exe` and root DLLs, and refuses the pack unless
`--list-devices` reports a Vulkan device. A separate switch (`engine_pack`)
turns it on; it is refused while the engine runs and takes effect at the next
start.

**Amendment 17 Dec 2026 — CUDA pack wired in.** **Settings → Engine → CUDA
engine pack** downloads two pinned `b13409` Windows archives:
`llama-b13409-bin-win-cuda-12.4-x64.zip` (SHA-256
`bca96a6734b4a03e6229bc773047752a70a337951311450c339402c9fee24fba`) and
`cudart-llama-bin-win-cuda-12.4-x64.zip` (SHA-256
`8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6`, about 780 MB
together). Each archive's digest is checked before unpacking; only
`llama-server.exe` and root DLLs are kept, in app data `packs/cuda/`. The pack
is refused unless `--list-devices` reports a CUDA device. `engine_pack` now
holds `cpu`, `vulkan` or `cuda`, so only one pack can be on at a time; the pack
stays opt-in and is off by default. The reference laptop has no NVIDIA GPU, so
the CUDA path was tested here only up to the device probe, which refuses the
pack; decode speed on an NVIDIA card is not measured.

**Amendment 18 Dec 2026 — installer engine ships with DLLs.** The pinned
`b13409` release has no static CPU build, so the installer now bundles
`llama-server.exe` from `llama-b13409-bin-win-cpu-x64.zip` with its root DLLs.
`bundle.externalBin` carries the exe and `bundle.resources` maps
`binaries/*.dll` to the install root; the installer is about 16 MB. CI and the
release workflow stage the same files. A local source build with
`-DBUILD_SHARED_LIBS=OFF` is still a single static exe, but the Tauri build
needs at least one file in `binaries/*.dll` or fails on the resources glob.

---

## ADR-006 — Storage: `rusqlite` + SQLCipher, not `tauri-plugin-sql`.

**Status:** superseded by ADR-009 (SQLCipher needs OpenSSL, which cannot be
built here without a full Perl)

`tauri-plugin-sql` uses sqlx and has **no encryption support**. Use
`rusqlite = { version = "0.43", features = ["bundled-sqlcipher-vendored-openssl"] }`
so the database is opaque on disk with a vendored crypto provider.

Rules: `PRAGMA key` is the **first** statement after open; the key is derived
Argon2id → HKDF from an OS keyring entry (`keyring` crate); never hardcoded,
never stored in the same database; zero it after use.

> Read ADR-009 before implementing this: the key handling survives, the
> SQLCipher mechanism does not.

---

## ADR-007 — Hardware probe via PowerShell/CIM, not native bindings.

**Status:** accepted (provisional — revisit if startup cost matters)

One `Get-CimInstance` call returns RAM, CPU cores/threads, `Win32_VideoController`
names and NPU PnP devices as JSON. No WMI/DXGI crate, no version churn, and the
query is testable outside the app. `is_x86_feature_detected!("avx2")` comes from
std, so no CPUID crate is needed either.

Cost is ~200–400 ms once at startup. If that ever matters, swap in the `wmi`
crate behind the same `hw::probe()` signature.

---

## ADR-008 — The UI is quiet on purpose.

**Status:** accepted

One accent, warm paper background, monospace numerals for measurements, no
gradients, no glows, no emoji. A hardware dashboard should read like an
instrument, not a SaaS template. All frontend work passes the `unslop` skill
(`.claude/skills/unslop/SKILL.md`) before it is considered done.

---

## ADR-009 — History encryption at the application layer, not SQLCipher.

**Status:** accepted · **Supersedes:** ADR-006

SQLCipher links OpenSSL, and `rusqlite`'s
`bundled-sqlcipher-vendored-openssl` builds OpenSSL from source through `perl`.
The `perl` shipped inside Git for Windows is a stub that cannot load
`Locale::Maketext::Simple`, so the build fails on a Windows machine that has no
Strawberry Perl — which is most of them. Verified here: the vendored build dies
in `openssl-src` at `Configure`, before any C is compiled.

Instead: `rusqlite` with the plain `bundled` SQLite, and every message body and
conversation title sealed with **ChaCha20-Poly1305** before it is written. Key
handling is unchanged from ADR-006: 32 random bytes in the Windows Credential
Manager, stretched with Argon2id and expanded with HKDF-SHA256. Message
ciphertext carries `conversation_id`/`role` as additional authenticated data, so
a row cannot be moved into another chat.

**Consequences**

- No native crypto dependency: no OpenSSL, no Perl, no NASM. `cargo build`
  works on a bare MSVC machine, which keeps CI and contributor builds simple.
- Still visible on disk: row ids, timestamps, roles, message counts, file size.
  Bodies and titles are ciphertext. Acceptable for a single-user local app; a
  whole-file guarantee would need SQLCipher back.
- `strings nanomind.db` shows no message text, so the Slice 2 check still holds.
- The store is behind `db::Store`; moving back to SQLCipher would not change the
  commands or the UI.

---

## ADR-010 — Re-use Ollama's store instead of downloading the same GGUF twice.

**Status:** accepted

Many Windows users already run Ollama, which keeps every pulled model as one
extension-less GGUF blob under `%USERPROFILE%\.ollama\models\blobs`, described by
a JSON manifest. Reading the manifests (`manifests-v2` first, the older
`manifests` tree second) means NanoMind needs neither Ollama running nor a second
copy of a 1–2 GB file.

**Consequences**

- The Models panel lists them under **From Ollama**. Selecting one stores
  `ollama:<name>:<tag>` as the selection, and the engine hands the blob path
  straight to `llama-server`.
- A blob is used only when it starts with the GGUF magic and the manifest names
  it in a layer with media type `application/vnd.ollama.image.model`.
- Read-only: nothing in Ollama's tree is written, copied or deleted. Removing the
  model in Ollama later makes the selection fail with an explicit message, never
  a silent fallback.
- These models have no entry in `assets/catalog.json`, so they are never labelled
  as verified downloads; they are the user's own files.

---

## ADR-011 — Answer directly instead of paying for a thinking block.

**Status:** accepted

`engine.log` showed two chat turns of exactly 1024 generated tokens each and an
empty assistant bubble. The cause is the model, not the UI: Qwen3.5-0.8B streams
its whole chain of thought as `reasoning_content`, the 1024-token budget ran out
inside it, and the turn ended with `finish_reason: length` and `content: ""`, so
there was nothing to show or store.

**Decision**

- Every chat request carries `chat_template_kwargs: {enable_thinking: false}`.
  Templates without the switch (llama3.2, qwen2.5) ignore the key.
- The UI reports an empty stream as an error instead of leaving a blank bubble.

**Evidence**

- Qwen3.5-0.8B with the switch: 22 tokens, `finish_reason: stop`, a real answer;
  streaming delivers 32 content deltas and zero reasoning deltas.
- `qwen2.5:0.5b` loaded from Ollama's store answers the same request unchanged.

**Consequences**

A separate reasoning toggle needs a real budget policy (reasoning gets its own
allocation, the answer is never starved) before it can be offered.

---

## ADR-012 — The governor samples with Win32 calls, and acts once per condition.

**Status:** accepted · **Refines:** ADR-007, Slice 3 of `01-PHASE-1-MVP.md`

ADR-007 chose one PowerShell/CIM query for the startup probe. That is right for a
one-off read and wrong every 30 seconds. The governor therefore reads the numbers
that change quickly — available physical memory (`GlobalMemoryStatusEx`) and
battery/AC state (`GetSystemPowerStatus`) — through `windows-sys`, which is
already in the tree via Tauri. The ACPI thermal zone still needs CIM
(`MSAcpi_ThermalZoneTemperature`, tenths of Kelvin). When that class is empty,
the governor reads the `_TZ.CPUZ` performance counter (whole Kelvin) instead.
Temperature is queried once and disabled for the session only when neither
source returns a reading.

Thresholds (Slice 3) are per tier, because a machine with more RAM can wait for a
bigger model. Each tier has its own minimum decode speed and free-memory floor:
T0 (Rescue) is the most patient at 3 tok/s / 200 MB, T1 (the 8 GB target) keeps
the original 4 tok/s / 400 MB, and T2–T4 are stricter at 5/500, 6/600 and 7/700.
Falling below either floor drops one tier. > 85 °C or < 20 % battery while off AC
→ stop the engine. Heat and battery win over speed and apply to every tier.

**Consequences**

- Heat eases before it stops (14 Dec 2026). Above 75 °C the next start uses
  half the physical cores. Above 80 °C the governor drops one tier. Above 85 °C
  it still pauses. When neither the ACPI zone nor `_TZ.CPUZ` is present, the
  screen says temperature unavailable, and a decode rate that falls to half
  the previous reading (from at least 8 tok/s) is the pressure signal on that
  machine. Thresholds stay in `governor.rs`.
- A loaded model stays through a conversation and is released after 5 minutes
  without a local reply (14 Dec 2026). A heat band releases it too. The header
  reads cooling until the machine is back under 75 °C, then idle. The next
  message loads the model again. Auto-load and start-with-Windows stay opt-in.
- Speed is measured, never inferred from model size: `llm::stream_chat` counts
  answer tokens (reasoning excluded) and returns the rate, which only exists
  after a reply, so a machine that has not generated yet is never downgraded.
- A downgrade refuses at T0 or when the smaller tier has nothing downloaded, and
  says so in the notice rather than leaving an engine that cannot load.
- Actions are edge-triggered. Restarting the engine by hand after a pause is the
  user's override; the same condition does not stop it again until it clears.
- `windows-sys` is a direct dependency only on Windows and only for those two
  calls. If it ever turns into version churn, the fallback is one combined CIM
  query per tick, at ~300 ms of PowerShell each time.

---

## ADR-013 — Cloud is explicit, scoped, and priced before it sends.

**Status:** accepted · **Resolves:** open question 3 · **Implements:** Slice 3.4

OpenRouter is an explicit opt-in, not an automatic fallback. The chat footer
carries a Cloud toggle; local inference stays the default and the engine is never
bypassed silently.

**Scope** is a visible choice, defaulting to safe: *this prompt only* sends a
single user message, *recent turns* adds the last six messages (three
exchanges). The UI shows the current scope next to the estimate, so what leaves
the machine is never implicit.

**Key:** the user pastes their own provider key; it is written to Windows
Credential Manager under `NanoMind` / `cloud-key:<provider>` and is never
returned to the UI, stored in SQLite, or logged. Removing it is one button.

**Cost:** before sending, the footer shows an upper bound — estimated input
tokens (characters ÷ 4) plus the full 512-token output budget — priced from
OpenRouter's public `/models` list for `openai/gpt-4o-mini`. Prices are cached
for the session and fetched only when cloud is armed, so startup stays offline.
The figure is an estimate, not a quote.

**Actual usage and the cap (3 Dec 2026):** the priced provider is asked for
`stream_options.include_usage`, and the reply's real `prompt_tokens` /
`completion_tokens` are priced from the same cached list and added to a month
ledger (`cloud_spent:<YYYY-MM>`, `cloud_tokens:<YYYY-MM>`) in the plain settings
table — counts and dollars only, never prompt text. A user-set monthly cap is
checked **before** the request leaves the machine, so a reached budget costs
nothing and the next message is refused instead of sent. Months are UTC so a
timezone change cannot split or double-count one ledger. Two limits are stated
in the UI rather than hidden: only providers that publish prices and usage are
counted (OpenRouter), and the ledger is a local record, not the provider's
invoice.

**Transport:** one shared SSE parser (`llm::stream_openai`) serves the local
engine and OpenRouter, so reasoning deltas, byte-safe chunking and `[DONE]`
behave identically.

**Consequences**

- **The toggle stays armed for the session (5 Dec 2026).** It used to disarm
  after one message, which flipped the footer back to the local model the moment
  a cloud reply finished and sent every follow-up to the local engine. The tick
  now persists until the user clears it, the provider or key changes, or the app
  closes. Consent is still explicit: the checkbox is the only way to arm a
  request, the button reads *Send to cloud*, and the scope and price stay on
  screen next to it.
- No automatic fallback on OOM or timeout: the user decides, and Phase 3 can add
  a suggested fallback, but it must stay a suggestion.
- A monthly budget cap exists as of 3 Dec 2026 (see **Cost** above). It is
  enforced from recorded usage on priced providers, so it cannot cap a provider
  that publishes neither prices nor token counts.
- One cloud model is pinned. Changing it is a code change, not a setting, until
  Phase 3 defines a model picker and budget.

**Provider selection (added 2 Dec 2026).** OpenRouter is the default preset, not
the only endpoint. The user may choose Coarena, Token Harbor, OpenCode Zen,
Arena, Z.ai, or a custom OpenAI-compatible base URL, and each provider keeps its
own model id and key (`cloud-key:<id>` in Credential Manager; the old
`openrouter-key` entry is migrated). Only OpenRouter publishes pricing this
client can read, so the pre-send estimate exists only there — elsewhere the
footer says the provider bills directly rather than showing a made-up figure.
Custom endpoints must be https except on localhost.

---

## ADR-014 — Browse Hugging Face live, and register GGUFs the user already has.

**Context.** The pinned catalog lists 13 models NanoMind has checked. It is not
the whole of what runs: people download GGUF files by hand, and the right quant
depends on how much memory the machine has. Until now a GGUF outside the catalog
could not be listed, selected or loaded at all.

**Decision.** The Models page queries the public Hugging Face API on demand:
`/api/models?filter=gguf` for repos and `/api/models/{repo}/tree/main` for their
files. A file's SHA-256 is the LFS object id the API reports, so an arbitrary
download goes through the same resumable, verify-then-rename path as the catalog
(`models::fetch`, ADR-005); a file without a digest is not offered. Downloads
land in `models/hf/<owner>__<repo>/`.

A GGUF already on the machine is added by path, or found by scanning Downloads,
and recorded in `%APPDATA%\NanoMind\local-models.json` with its absolute path,
size and SHA-256. The file is never copied, moved or deleted by NanoMind;
"remove" only forgets it. Selection ids carry `local:` so they cannot collide
with a catalog id or an Ollama name, and the engine loads them with the current
tier's context and thread plan.

**Consequences.**

- Hugging Face is contacted only when the user searches or downloads. Opening the
  page re-fetches the popular list, which is a network read, so it is never
  repeated on a timer.
- No account and no token: gated or private repos are listed but their files are
  refused with that reason rather than silently missing.
- A hand-added file is hashed once when it is added (seconds for a large GGUF) and
  the digest is shown, but nothing pins it to a publisher the way the catalog is.
- Removing a local entry leaves the GGUF on disk; deleting a downloaded file is
  still a file-system action, not a NanoMind command.

---

## ADR-015 — A stable, opt-in local API port for other programs.

**Status:** accepted

Ollama's gravity is not only its model list; it is `127.0.0.1:11434`, which every
editor, IDE, script and agent already knows how to call. NanoMind's engine was
private by construction — random port, per-session key — which is right for the
app and useless to anything else.

**Decision.** The engine can listen on a fixed loopback port, **11435**, for other
programs. It is a setting, off by default, refused while the engine runs (the
port and keys are chosen at spawn) and applied at the next start. With no keys,
`--api-key` is not passed: a client points at `http://127.0.0.1:11435/v1` with no
key, exactly like Ollama. The user can create named keys in Settings → Local API;
with one or more, the engine accepts that comma-separated list and every client
sends `Authorization: Bearer <key>`. Key values are generated by the app and kept
in Credential Manager. The port is 11435, not 11434, so Ollama and NanoMind can
run at once and a client's configuration says which one it is talking to.

**Consequences.**

- While the mode is on and no key exists, any program running as this user can
  send prompts and read replies. That is the trade the feature exists for, so it
  is opt-in, the live URL is shown in Settings, a fresh install has it off, and a
  named key closes the endpoint to programs that do not have it.
- What is exposed is `llama-server`'s own OpenAI-compatible surface (chat
  completions, `/v1/models`, embeddings) — NanoMind adds no proxy, no auth and no
  rate limit in front of it. `SECURITY.md` lists this under what is not protected.
- The default mode is unchanged: random port, random 32-byte bearer token, no
  listener any other program can reach.

## Version pins (30 Nov 2026)

| Thing | Pin | Note |
|---|---|---|
| Rust | 1.100.1 | Edition 2024, MSRV 1.90 (Tauri 2.12) |
| Tauri | 2.13.0 | Crate, `@tauri-apps/api` and CLI must share a minor; the CLI refuses to bundle otherwise. Tauri 3 is alpha — do not use |
| llama.cpp | `1.1.0-dev` @ `bf062c6` | Built from source here; release assets are unreachable on this network (see `AGENTS.md`) |
| React | 19.3.1 | Compiler 1.0 stable |
| Vite | 8.4.0 | Rolldown default |
| TypeScript | 6.0.3 | TS 7 (native) ships no compiler API yet |
| Tailwind | 4.3.5 | CSS-first `@theme` |
| Biome | 2.5 | lint + format, one binary |
| rusqlite | 0.43 | `bundled` (plain SQLite; encryption is ADR-009) |

---

## ADR-016 — Agent tools start read-only, behind a user allowlist.

**Status:** accepted · **Implements:** the first slice of Phase 4

The model gets function calling only for two verbs, `list_files` and `read_file`,
and only inside folders the user adds in Settings. No root means no tools: the
chat is exactly the plain reply it was before.

**Why these two:** reading is the useful half of "look at my notes" and the half
whose failure mode is disclosure, not destruction. Write, rename, delete and
execute need a sandbox this project does not have and were the risk in review
note 4; they stay out until the read path has been used.

**Sandbox:** every path is canonicalised against its root, so `..`, an absolute
path and a link pointing out of the folder are refused before any bytes are read.
Reads are UTF-8 only and capped at 32 KiB, listings at 200 entries. The loop is
bounded at three rounds; a model that keeps asking cannot spin, and the last
round answers with what it already has.

**What the user sees:** a `tool · read note.txt · 24 bytes` line under the reply,
the last five calls in Settings with a timestamp, and one `tool_calls` row per
call (schema 3) holding the request, never the file's contents.

**Claim discipline:** only the local engine is offered tools — a cloud reply
never gets them — and the system prompt tells the model it cannot write, delete
or run anything.

**Amendment (5 Dec 2026) — search and one approval-gated folder.** Two more verbs
joined the set. `search_files` is read-only: a case-insensitive substring across
the text files in the allowed folders, capped at 60 matching lines over files up
to 256 KiB, hidden folders skipped. `make_folder` creates one folder whose parent
already exists, inside a root, and — like `write_file` — pauses the loop for an
**Allow** click; an unanswered request is denied after 180 s and recorded in the
same audit table as `mkdir <path>`. Still absent: rename, delete, execute, and
any write outside the allowlist.

**Amendment (3 Dec 2026) — one approval-gated write.** `write_file` was added
after the read path had been used end to end. It is not a free hand: every call
pauses the loop and asks in the chat (**Allow** / **Deny**), an unanswered
request is denied after 180 s, the target must be a UTF-8 text file inside an
allowed folder, one write is capped at 64 KiB, and replacing a file over 1 MiB
is refused. Before the new bytes land the old contents are copied to
`%APPDATA%\NanoMind\trash\<epoch-ms>-<name>`; nothing is ever deleted, renamed
or run. The audit row records the request and whether it was allowed, and the
loop stays bounded at three rounds.

**Amendment (8 Dec 2026) — an attachment is not a tool.** Dropping a file on the
window, or picking one with the composer's paperclip (`pick_attachment`), reads
it once and puts its text in the next message,
behind a chip with its name and size. No capability is added to the model: the
same 32 KiB, UTF-8-only rules apply, nothing is written, and no folder joins the
allowlist — the drop is consent for that one file. The trade is disclosure of a
file the user picked, so the drop is explicit and removable before sending. The
read tools stay local-only; the attached text does not, because it is part of
the message and a cloud reply sends the message.

**Amendment (14 Dec 2026) — the cap follows the machine.** The attachment cap is
no longer a fixed 32 KiB. Because the text joins the next message, the context
window the tier serves is the real limit, so half of it is budgeted for the
file and the rest stays for history, the reply and the chat template. Tokens
are counted at 2 bytes each, which is generous enough for wide scripts. The top
is 32 KiB, a machine under 8 GB of RAM is held to 8 KiB, and a window under
8k still gets a 4 KiB floor. `attachment_limit` reports the number and the
paperclip and file dialog show it, so a file is refused with a cap the user can
see rather than an engine 400 after sending.

---

## ADR-017 — No layer-streaming inference. Oversized models use llama.cpp's own offload.

**Status:** rejected (AirLLM) · **Evaluated:** 8 Dec 2026 · see
`docs/RESEARCH-AIRLLM.md` for the measurements and sources.

AirLLM runs a model larger than memory by keeping one layer on the accelerator
at a time and re-reading the weights from disk for every token. Its peak memory
is the largest layer instead of the model, which is why "70B on 4GB" is true.
It is also 13-30 s per token on hardware close to this machine (19.6 s/token
for an 8B on an SSD-backed 16 GB machine; 28.6 s/token for a 3B on an RTX 5060
Ti under Windows) and 292 s/token on the project's own largest test, because
disk bandwidth, not compute, sets the ceiling.

It does not come in:

- It is a Python library on transformers. ADR-001 keeps the hot path free of a
  Python runtime and pins one `llama-server` binary; AirLLM cannot use that
  binary at all.
- Its premise is absent here. Measured at 8,192 context: 0.8B peaks at 912 MiB
  RSS, 2B at 1,955 MiB. On 8 GB target hardware the catalog's models already
  fit, so the latency it trades for memory buys nothing.
- Streaming tokens is a contract, and a token every 13 seconds is not a chat.

When a model genuinely does not fit, the answer is llama.cpp's own tools:
`mmap` residency (measured cliff: full speed at 95% resident, ~10× slower at
79%, ~40× slower at 63%, flat at ~0.8 tok/s below that), `-ncmoe`/`-cmoe` for
MoE experts, `-ot` for individual tensors, and the tier rule in ADR-003 that
refuses to offer a model the machine cannot hold. The prefetch idea worth
keeping is already what `mmap` and the page cache do at page granularity.

**Rejected alternatives:** vendoring AirLLM behind a Python sidecar, and
re-implementing its forward-hook streaming in Rust against GGUF shards — the
second would re-create `mmap` with worse locality and no shared kernels.

---

## ADR-018 — A tray keeps the engine alive; closing the window only hides it.

**Status:** accepted · **Implements:** first step of the background plan

Ollama's value is partly that its server is always there. NanoMind's engine was
tied to the window: close it, the app left, and the Windows job object killed
`llama-server` with it. That is the right default for a private app, but the
Local API, the CLI and the MCP server only worked while the window was open.

**Decision.** The app has a tray icon with **Open NanoMind**, **Start engine**,
**Stop engine** and **Quit NanoMind**. A new setting, *Keep running in the tray*
(Settings → Engine, off by default), makes the window's close button hide the
window instead of quitting. The engine, the loaded model and the Local API stay
up with it. Quit is still the one action that ends the process, and it stops the
engine as before.

**Consequences.**

- The Local API stays opt-in and off by default. Tray mode does not turn it on;
  the two switches are separate, so the model can stay loaded for the app alone.
- A hidden window is a running app: the governor keeps sampling and can stop the
  engine, and its notice is only visible when the window is reopened. The tray
  wording for that state is a later step.
- Autostart at login and a `--hidden` launch are **not** part of this ADR.

---

## ADR-019 — Start with Windows through the per-user Run key, hidden.

**Status:** accepted · **Implements:** second step of the background plan

A tray needs a process to sit in, and a private app should not make the user
start it by hand every morning. Ollama wins partly on this: it is simply
running after sign-in.

**Decision.** The app writes one value under `HKCU\Software\Microsoft\Windows\
Current\Version\Run`, named `NanoMind`, holding `"<exe path>" --hidden`. The
`--hidden` start creates the window hidden (`visible: false` in the Tauri
config, shown in `setup` for every other launch) and lives in the tray. A
setting in Settings → Engine turns it on and off; off deletes the value.

**Why HKCU and not a service:** the installer is per-user (`installMode:
currentUser`), models, keys and history are per-user, and starting a model
server as `SYSTEM` would not see any of them. No elevation is needed, so no
UAC prompt appears.

**Consequences.**

- The uninstaller runs `DeleteRegValue` for the same path (`nsis/hooks.nsh`),
  so an uninstall cannot leave a sign-in entry pointing at a missing exe.
- At every launch the value is rewritten to the current exe path. That keeps an
  update honest, and also means a debug build registers the debug path.
- Autostart does not touch the Local API. It starts the app in the tray; the
  API switch stays separate and off by default.
- The window is now created hidden and shown in `setup`, so a slow first paint
  cannot show a white frame. The tray is built after that: a tray failure is
  logged and, on a hidden launch, shows the window, so the app never runs with
  no surface at all.

---

## Open questions

1. Model catalog repos and SHA-256s — **resolved 2 Dec 2026.** Schema 3 carries
   a Hugging Face repo and a 64-hex SHA-256 for all 12 entries, and `models.rs`
   refuses anything it cannot check. The digests were recorded from the
   publishers; they have not been independently re-downloaded on this network.
2. Pricing/entitlement logic in `stratergy.md` — do not implement until settled.
3. Cloud fallback prompt scope — **resolved 1 Dec 2026** by ADR-013: a visible
   per-request toggle with "prompt only" as the default.
