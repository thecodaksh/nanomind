# NanoMind — Project Instructions

NanoMind is a local-first desktop AI app: Tauri 2 + Rust shell, React/TS frontend,
a `llama-server` sidecar (ADR-001), SQLite with application-layer
ChaCha20-Poly1305 history, optional per-request cloud via any OpenAI-compatible
provider, and a small agent tool layer behind a folder allowlist (ADR-016).
Windows is the first target (8 GB RAM, integrated graphics).

The repository holds the specifications (`docs/`, root notes) plus a working
**build**: a Tauri 2 shell, hardware probe, `llama-server` sidecar
manager, streaming chat, encrypted history, governor, catalog and Hugging Face
downloads, and GGUFs the user already has. Read `docs/DECISIONS.md` first — it
supersedes the older docs, which still describe a Python sidecar that no longer
exists in this design.

## Map

| Path | What it is |
|---|---|
| `docs/DECISIONS.md` | **Authoritative.** ADRs: sidecar engine, tiers, NPU demotion, storage, pins |
| `docs/00-ARCHITECTURE.md` | Layers, hardware detection flow, routing, cloud fallback (pre-ADR) |
| `docs/01-PHASE-1-MVP.md` | MVP: chat UI, model manager, local inference |
| `docs/02-PHASE-2-HARDWARE.md` | OpenVINO NPU/GPU acceleration |
| `docs/03-PHASE-3-CLOUD.md` | OpenRouter fallback, model hub, cost limits |
| `docs/04-PHASE-4-AGENTIC.md` | LangChain agents, sandboxing, audit log |
| `docs/05-PHASE-5-DEPLOYMENT.md` | Packaging, installers, distribution |
| `docs/API-SPEC.md` | Tauri command + event contracts |
| `docs/SECURITY.md` | Threat model and privacy principles |
| `docs/USER-GUIDE.md` | **User-facing**: install, first run, models, cloud, troubleshooting |
| `docs/extra-future.md` | Differentiating features (thermal, P2P, voice) |
| `.github/workflows/` | CI + tag release: Windows, Bun, engine staging, installer |
| `docs/GitHub_Actions_CI-CD.md` | Superseded three-OS workflow draft (see ADR-002) |
| `src/` | React 19 + Tailwind 4 frontend |
| `src-tauri/src/` | `hw.rs` probe/tiering, `engine.rs` sidecar, `llm.rs` SSE + tool-call parsing, `agent.rs` bounded tool loop with approval-gated writes, `tools.rs` allowlisted file sandbox, `catalog.rs`, `models.rs` downloads, `hf.rs` Hugging Face, `library.rs` local GGUFs, `ollama.rs`, `db.rs`, `governor.rs`, `cloud.rs` |
| `assets/catalog.json` | Model catalog per tier, compiled into the binary |
| `stratergy.md` | Release and monetization plan |
| `MCP-LangChain.md` | MCP server exposure |
| `other_chat.md` | Scaffold sketch + known gaps review |

## Non-negotiables

- **Local-first.** No telemetry, no phone-home. Cloud only on explicit opt-in per
  request, and only when the user supplied their own key.
- **Secrets** live in the OS keyring (Windows Credential Manager) — never in
  SQLite, JSON config, logs, or the repo.
- **One persistent inference process.** Never spawn a Python process per request.
- **Streaming** is a first-class contract (`chat` returns tokens incrementally).
- **AGPL/MIT hygiene:** pin dependencies, verify model checksums before load.
- Stack assumptions in the docs are proposals, not law — confirm before
  contradicting them, but say so when they are wrong (see review notes below).

## Skills installed in this project

Two project-level skills live in `.claude/skills/`. Read the relevant `SKILL.md`
before acting; do not paraphrase it from memory.

### `unslop` — `.claude/skills/unslop/SKILL.md`

Use for any frontend work in this repo: the React chat shell, model manager,
settings, hardware/performance dashboard, and any landing page.

- Workflow: **audit → direction → nine passes** (spacing, color, icons, copy,
  type, layout, details, visuals, motion — in that order).
- It proposes a direction and waits for approval before editing. Keep that: UI
  rewrites in this repo should be reviewed, not silently redesigned.
- NanoMind-specific slop traps to watch for: purple/indigo gradients and glows on
  the chat shell, emoji in model names, "✨ New" badges on Pro features, glowing
  "AI" orbs, tracked-uppercase labels on stat cards, and stacked glass panels
  behind the token-per-second readout. The dashboard should read like a
  measurement instrument, not a SaaS template.
- Copy rules that matter here: no unverifiable claims ("10x faster", "Loved by
  10,000 teams") on the pricing or hardware pages. Show measured tok/s and real
  hardware, or say nothing.
- Optional tooling: `scripts/snapshot.mjs` and `scripts/story.mjs` need Node and
  Playwright + Chromium (`ffmpeg` for the story video). Local `bun` is available.
- Licensed **CC-BY-4.0**, author Damir Sokolovsky (@heydamir). Keep the
  attribution in `SKILL.md` and `LICENSE`; any copy or adaptation must credit him.

### `karpathy-guidelines` — `.claude/skills/karpathy-guidelines/SKILL.md`

Default behavior for all code written in this repo, especially the Rust↔Python
bridge and the agent tool layer, which are the parts most likely to be
over-engineered.

- **Think before coding:** state assumptions, surface ambiguity, push back when a
  simpler design exists.
- **Simplicity first:** no speculative abstraction, no config nobody asked for.
- **Surgical changes:** every changed line traces to the request; don't refactor
  working code or delete dead code you didn't create.
- **Goal-driven:** turn tasks into verifiable criteria (test first, then make it
  pass) and state a short plan for multi-step work.
- Derived from Andrej Karpathy's notes by `multica-ai`; licensed **MIT**.

## Review notes to carry forward

Arguments in the docs that are worth challenging before writing code:

1. **Process model** — `other_chat.md` spawns Python per request. Replace with one
   long-lived sidecar (HTTP on `127.0.0.1` or PyO3), as `docs/01` intends.
2. **Python packaging** — bundling CPython via PyInstaller together with
   `llama-cpp-python` and OpenVINO is the highest-risk item in the plan. Decide
   PyO3-in-process versus bundled sidecar before Phase 1 ships.
3. **Cloud fallback privacy** — "send only the prompt, not history" changes answer
   quality; make it an explicit toggle, not a silent default.
4. **Agent tools** — `read_file`/`write_file`/`code_interpreter` need a real
   sandbox (subprocess + allowlisted roots), not `RestrictedPython` alone.
5. **OpenVINO + llama.cpp** — running GGUF through OpenVINO is not a drop-in
   backend flip; treat Phase 2 as its own research spike with a CPU fallback that
   always works.
6. **Naming** — the docs previously used "SmartLocalAI"; the project is
   **NanoMind** (`com.nanomind.app`, `nanomind` package names).

## Build

```bash
bun install                  # frontend deps
export PATH="$USERPROFILE/.cargo/bin:$PATH"   # rustup installs here on Windows
bun run dev:ui               # browser-only UI (demo data, no Rust needed)
bun run typecheck            # tsc --noEmit
bun run build:ui             # vite build
bunx biome check src scripts vite.config.ts

# requires a real Rust toolchain + MSVC build tools:
cargo check --manifest-path src-tauri/Cargo.toml
bun run dev                  # tauri dev
```

Rust 1.100.1 and MSVC Build Tools (VCTools workload) are installed on this
machine; `cargo check`, `cargo build`, `cargo clippy --all-targets` and
`cargo fmt --check` all pass.

- `src-tauri/binaries/llama-server-x86_64-pc-windows-msvc.exe` must exist
  (`bundle.externalBin` is resolved at build time). The official pinned
  `llama-<tag>-bin-win-cpu-x64.zip` release has no static build: it carries
  `llama-server.exe` plus root DLLs (`llama.dll`, `ggml-cpu.dll`, and others).
  CI and release stage the exe to that path and copy the root DLLs to
  `src-tauri/binaries/`; `bundle.resources` in `tauri.conf.json` maps
  `binaries/*.dll` to `./`, so the installer puts the DLLs beside the sidecar in
  the install folder. Tauri fails the build when that glob matches no file, so a
  local checkout also needs at least one DLL in `src-tauri/binaries/`; stage the
  official zip's DLLs. A local source build with `-DBUILD_SHARED_LIBS=OFF`
  (recipe below) is a single static exe, but the build still needs a matching
  `binaries/*.dll`. CI and release use the official CPU zip, not a source build.
- GGUF models are not committed. `assets/catalog.json` carries the exact repo,
  file name and SHA-256 for every build; put the file named there into
  `%APPDATA%\NanoMind\models` (or set `NANOMIND_MODELS`). See
  `src-tauri/binaries/README.md`.
- Models already pulled by **Ollama** are discovered read-only from
  `%USERPROFILE%\.ollama\models` (ADR-010) and loaded from Ollama's blob store as
  `ollama:<name>:<tag>`; nothing is copied. The scan reads both `manifests-v2`
  and `manifests`, takes the `application/vnd.ollama.image.model` layer, and
  requires the GGUF magic bytes. Verified here: llama3.2:1b, qwen2.5:0.5b and
  ledgxprt-core-engine:latest all load through `llama-server` in place.
- The governor (`src-tauri/src/governor.rs`, ADR-012) samples every 30 s and can
  drop one tier or stop the engine. Thresholds live there, not in the UI; the UI
  only renders the notice from `governor_status`.

GitHub release assets are blocked on this network, so the local sidecar in
`binaries/` is built from source instead of downloaded. The recipe that works
here (CI uses the official CPU zip and bundles its DLLs; both paths work):

The Vulkan backend (`-DGGML_VULKAN=ON`) needs the Vulkan SDK for `glslc`; it is
not installed on this machine, so the sidecar in `binaries/` is CPU-only. On a T2
machine the tier flags still pass `-ngl 20`, which llama.cpp answers with
`warning: no usable GPU found, --gpu-layers option will be ignored` and then
serves on the CPU (verified). Install the Vulkan SDK before claiming GPU offload.

```bash
python -m pip install cmake ninja      # winget fetches from GitHub and fails
CF="$LOCALAPPDATA/Python/pythoncore-3.14-64/Scripts"
git clone --depth 1 https://github.com/ggml-org/llama.cpp .cache/llama.cpp
"$CF/cmake.exe" -S .cache/llama.cpp -B .cache/llama-build \
  -G "Visual Studio 17 2022" -A x64 -DCMAKE_BUILD_TYPE=Release \
  -DBUILD_SHARED_LIBS=OFF -DLLAMA_CURL=OFF \
  -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF
"$CF/cmake.exe" --build .cache/llama-build --config Release \
  --target llama-server -- -m
cp .cache/llama-build/bin/Release/llama-server.exe \
   src-tauri/binaries/llama-server-x86_64-pc-windows-msvc.exe
```

Current binary: llama.cpp `1.1.0-dev`, commit `bf062c6`, MSVC 19.44, with
AVX2 + FMA CPU kernels. `.cache/` is git-ignored; delete it freely.

If a toolchain is missing, `winget install Rustlang.Rustup` then install the
Visual Studio Build Tools with the `Microsoft.VisualStudio.Workload.VCTools`
workload.

## Working agreement

- Specs are Markdown and Marathi/English mixed. Keep that voice when editing
  existing notes; new user-facing copy and code comments are English.
- Do not reintroduce Python into the inference path. See ADR-001. Python is
  only a build-time tool here (the CMake wheels), never a runtime dependency.
- UI work is judged against the `unslop` skill; a dashboard should look like an
  instrument, not a SaaS template.
- When a doc contradicts another (e.g. PyO3 vs subprocess), say which one you are
  following and why instead of quietly picking one.
