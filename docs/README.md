# NanoMind — hardware-aware local AI

NanoMind is a Windows desktop app that sizes a local model to the machine it is
running on. It probes the CPU, RAM and GPU once, picks a tier, starts a local
`llama-server`, and streams replies from `127.0.0.1`. No account, no upload, no
telemetry. Cloud is an explicit opt-in — a tick in the chat footer that stays on
until you clear it — with the user's own key for any OpenAI-compatible provider.

**Start with [`DECISIONS.md`](./DECISIONS.md).** The ADRs supersede the older
phase documents in this folder; where they disagree, the ADRs win.

## Who it is for

- Low-end laptops (6–8 GB RAM, integrated graphics, sometimes no AVX2)
- Mid-range machines (12–24 GB, Intel Arc or integrated)
- High-end desktops (32 GB+, discrete GPU)
- Anyone who wants local inference with an honest speed reading instead of a
  marketing number

## What it does today

| Area | State |
|---|---|
| Hardware probe and tiering (T0–T4) | Working: one `Get-CimInstance` query plus AVX2 detection |
| Local inference | Working: one `llama-server` child, loopback, per-session key, SSE streaming |
| Model manager | Working: catalog + verified downloads, Ollama reuse, Hugging Face search, hand-added GGUFs, delete, default model, auto-load |
| Context budgeting | Working: oldest turns dropped to fit the window, with a visible note |
| Encrypted history | Working: ChaCha20-Poly1305 per message, key in Credential Manager |
| Governor | Working: 30 s sampling, drops a tier or stops the engine, leaves a notice |
| Local API for other apps | Opt-in: engine on `127.0.0.1:11435/v1`, off by default, optional named keys (ADR-015) |
| Cloud | Working but unverified end to end: no provider key has been supplied here |
| GPU offload | Optional: the bundled sidecar is CPU-only; **Settings → Engine** downloads the pinned llama.cpp `b13409` Vulkan pack or the opt-in CUDA 12.4 pack (SHA-256 checked), both off by default |
| NSIS installer | **Built**: `src-tauri/target/release/bundle/nsis/NanoMind_0.1.0_x64-setup.exe` (10.24 MiB, build of 17 Dec 2026). Unsigned locally; `release.yml` signs when the certificate secrets exist. Settings can point at a newer release; it does not install it |
| File tools | Working: `list_files`, `read_file` and `search_files` inside folders you add; `write_file` (previous contents kept in `trash/`) and `make_folder` each need an **Allow** click (ADR-016) |
| Acceleration packs | Vulkan and CUDA packs download on demand (ADR-005); updater **not implemented** |

The interface is expected to say which of these is true on the current machine.
If the sidecar has no GPU device, the header reports `cpu` even on a T2 machine
whose plan says `vulkan`.

## Stack

- **Shell:** Tauri 2.13.0 (crate + `@tauri-apps/api` + CLI), Rust 1.100.1, edition 2024
- **Frontend:** React 19.3, TypeScript 6.0, Vite 8.4, Tailwind CSS 4.3
- **Inference:** llama.cpp `llama-server` `1.1.0-dev` (`bf062c6`), built from
  source here because GitHub release downloads fail on this network
- **Storage:** `rusqlite` with plain SQLite plus application-layer
  ChaCha20-Poly1305 (ADR-009 — SQLCipher was dropped because it needs OpenSSL)
- **Cloud:** any OpenAI-compatible provider — OpenRouter, Coarena, Token Harbor,
  OpenCode Zen, Arena, Z.ai, or a custom endpoint — explicit per request (ADR-013)

## Repository

```
src/                     React + Tailwind frontend
src-tauri/src/           hw.rs probe/tiering, engine.rs sidecar, llm.rs streaming,
                         agent.rs tool loop, tools.rs file sandbox, catalog.rs,
                         models.rs, hf.rs, library.rs, ollama.rs, db.rs,
                         governor.rs, cloud.rs, lib.rs commands
src-tauri/binaries/      llama-server sidecar (not committed)
assets/catalog.json      model catalog per tier: repo + SHA-256 per entry
docs/                    ADRs, phase specs, API contract, security policy
```

## Running it

```bash
bun install                    # frontend
bun run dev:ui                 # browser-only UI with demo data
bun run typecheck              # tsc --noEmit
bunx biome check .             # lint + format

export PATH="$USERPROFILE/.cargo/bin:$PATH"
cargo check --manifest-path src-tauri/Cargo.toml
bun run dev                    # Tauri dev window
```

Requirements: Rust 1.100.x with the MSVC build tools, Bun, and
`src-tauri/binaries/llama-server-x86_64-pc-windows-msvc.exe` (see the README in
that folder for the build recipe). Models go in `%APPDATA%\NanoMind\models` or
the folder named by `NANOMIND_MODELS`; `assets/catalog.json` names the exact
file and digest for each one. Models already pulled by Ollama are discovered
read-only and loaded in place.

## Documents

| File | What it is |
|---|---|
| `DECISIONS.md` | **Authoritative.** ADRs for engine, tiers, storage, governor, cloud |
| [`USER-GUIDE.md`](./USER-GUIDE.md) | **Start here as a user.** Install, first model, cloud, privacy, troubleshooting |
| `API-SPEC.md` | The 64 Tauri commands, channel payloads and types, as built |
| `SECURITY.md` | What is protected, what is not, and the threat model |
| `01-PHASE-1-MVP.md` | MVP slices and definition of done |
| `00`, `02`–`05` | Historical drafts, banner-marked as superseded |
| `extra-future.md` | Ideas not scheduled: thermal, P2P, voice |
