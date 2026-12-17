# Phase 1 — MVP: shell, hardware probe, local inference

Rewritten 30 Nov 2026 to match `DECISIONS.md`. The old PyO3/Python version is
gone; do not generate code from it.

## Objective

A Windows app that detects the machine, starts `llama-server` with the right
model and flags, and streams a reply. Nothing else. Cloud, agents, voice, sync
and NPU all come later.

## Definition of done

- App launches on a machine with no Rust, Node, or Python installed.
- Hardware probe reports CPU, cores, RAM, GPU, NPU presence and the chosen tier.
- Engine starts on a random loopback port with a random `--api-key`.
- A chat message streams token by token into the UI.
- Closing the app leaves no orphan `llama-server.exe`.
- Killing the engine surfaces an error in the UI instead of hanging.

## Slices

### Slice 1 — vertical slice (current skeleton)

1. Tauri 2.13.0 shell, React 19 + Tailwind 4 frontend.
2. `hw::probe()` → `Hardware` (tier, backend, model choice).
3. `engine::spawn()` → `llama-server` child on `127.0.0.1:<random>` with a
   per-session API key, `--no-webui`, `--jinja`, tier-appropriate `-c/-t/-np`.
4. Health poll on `/health`, then `chat` command streaming SSE through a
   `tauri::ipc::Channel`.

**Verify:** tokens appear; unauthenticated requests to the port are rejected;
engine stop kills the child; missing model file produces a readable error.

### Slice 2 — persistence and models

1. Encrypted history via `rusqlite` (`bundled`) with ChaCha20-Poly1305 over
   bodies and titles; key from the OS keyring (ADR-009, which replaces the
   SQLCipher approach in ADR-006).
2. Model catalog with verified repos and SHA-256; resumable download; checksum
   refusal on mismatch.
3. Model panel: per-tier catalog, download buttons only for entries with a
   verified SHA-256 (byte progress, resume, mismatch deletes the partial), and an
   explicit "use" choice. The engine loads that model when one is set, otherwise
   the best installed model for the tier; it never loads an unverified file.
4. Chat history restore, rename, delete, export.
5. Ollama re-use: models Ollama already downloaded are listed from its manifests
   (`%USERPROFILE%\.ollama\models`) and loaded in place as plain GGUF blobs.
   Read-only: NanoMind never copies, edits or deletes Ollama's files.

**Verify:** `strings nanomind.db` reveals no message text; a corrupted download
is rejected; history survives a restart.

### Slice 3 — governor and fallback

1. Sample tok/s and free RAM every 30 s. **Done** — `src-tauri/src/governor.rs`
   (ADR-012). Speed is measured per reply in `llm.rs`, memory and battery come
   from Win32, the ACPI thermal zone from CIM when the machine has one.
2. Downgrade a tier when the machine falls below its own tier's tok/s or
   free-RAM floor (T1 keeps tok/s < 4 or free RAM < 400 MB; T0 is more patient at
   3 tok/s / 200 MB, and T2–T4 are stricter); announce it in the UI.
   **Done** — `Engine::lower_tier` moves one tier down, refuses at T0 or when the
   smaller tier has no downloaded model, and the UI shows the notice until it is
   dismissed. The floors live in `governor.rs` as one table, next to the words
   the notice shows, so a message can never quote a different number than the
   one that fired.
3. Thermal/battery rules: > 85 °C or < 20 % battery → smaller model or pause
   (see `extra-future.md`). **Done** — either condition stops the engine once;
   heat and battery pause before speed ever shrinks the model.
4. Cloud fallback only on explicit per-request opt-in with the user's own key,
   scoped to the current prompt, with cost shown before sending. **Done** —
   `src-tauri/src/cloud.rs` (ADR-013). The footer's Cloud toggle stays armed
   until it is unticked; the visible scope choice is "this prompt only" (default) or the
   last six messages, and the worst-case price is shown before the send. Live
   replies still need a real OpenRouter key: without one the request fails with
   an explicit message, and the pre-send estimate comes from OpenRouter's public
   price list, fetched only when cloud is armed.

**Verify:** force OOM on T1 and watch it land on T0 without a crash; disconnect
the network and confirm a local reply still works.

Status: the policy is unit-tested (nine cases in `governor.rs`, including the
per-tier floors and an unknown tier that must not panic), the downgrade and
pause paths compile against the real engine, and the notice renders from the
browser demo. A genuine OOM has **not** been forced on this machine, so the "land
on T0 without a crash" half of that check is still open.

### Slice 4 — ship

1. `unslop` pass over chat shell and hardware panel.
2. NSIS installer, Tauri updater, code signing.
3. On-demand acceleration packs with SHA-256 (ADR-005).

**Verify:** clean install on a fresh Windows VM; update v0.1.0 → v0.1.1 keeps
user data.

## Non-goals for Phase 1

Multi-device sync, P2P, voice, MCP server mode, non-Windows builds, billing.

## Known gaps in this skeleton

Updated 3 Dec 2026 — the gaps this section used to list are closed:

- `assets/catalog.json` (schema 3) carries a Hugging Face repo and a SHA-256 for
  all 12 entries, and `models.rs` refuses any entry without a 64-hex digest.
- The Rust workspace compiles here: `cargo check`, `cargo clippy --all-targets`,
  `cargo fmt --check` and `cargo test` (70 tests) all pass.
- Hugging Face browsing and hand-added GGUFs are part of Slice 2 (ADR-014):
  search, per-file download verified against the LFS SHA-256, add-by-path and a
  Downloads scan, all listed and selectable beside the catalog.
Acceleration packs (ADR-005) now download on demand: the Vulkan pack (AMD/Intel/
  NVIDIA) and the opt-in CUDA 12.4 pack for NVIDIA cards, both SHA-256 checked and
  off by default. Still open: no self-installing updater, and no execute tools
  (ADR-016's file tools are in:
  read verbs plus one approval-gated `write_file`). Code signing is wired in
  `.github/workflows/release.yml` and activates when the certificate secrets
  exist, so this machine's build is unsigned. The NSIS installer does build now
  (10.24 MiB in `bundle/nsis/`, build of 17 Dec 2026, with `llama-server.exe` staged beside the app) but
  it has not been test-installed on a clean machine.
