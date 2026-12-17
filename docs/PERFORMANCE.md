# Performance: measured, not assumed

Everything here was measured on the development machine (Intel Core Ultra 7
155H, 16 cores / 22 threads, 15.5 GB RAM, CPU-only sidecar) with the app's own
`llama-server.exe` and its own GGUF files, on 8 December 2026. Re-run any line
with the harness below before trusting it on other hardware.

## Measuring

```
bun scripts/bench-flags.ts flags       # thread counts, flash attention, ubatch, KV cache
bun scripts/bench-flags.ts threads     # prefill and generation thread counts apart
bun scripts/bench-flags.ts cache       # what the second message of a chat costs
bun scripts/bench-flags.ts load        # spawn to /health, one model at a time
bun scripts/bench-flags.ts spec        # 2B target, 0.8B draft model
bun scripts/bench-flags.ts ngram       # self-speculation, repetitive prompt
bun scripts/bench-flags.ts ngram-fair  # self-speculation, unique prose
bun scripts/bench-flags.ts vs-ollama   # the same GGUF through Ollama
bun scripts/bench-flags.ts gpu         # -ngl 99 against another build
bun scripts/bench-vs-ollama.ts         # five paired scenarios, same GGUF
```

`NM_SERVER` points the harness at a different `llama-server.exe`; `NM_EXTRA`
appends flags to the `gpu` run. Numbers come from the server's own `timings`
block, so they line up with what the app reports in Settings. A run starts one
server per configuration, waits for `/health`, sends one request
(temperature 0, thinking off) and kills it.

Two caveats: a single run per configuration has about ±3 tok/s of noise from
thermals and background work, and prompt-processing rates move with the model
size, so compare only within one table.

## Where the app stands

0.8B Q4_K_M, 8,192 context, 16 threads, 699-token prompt, 160-token answer:

| engine | prefill tok/s | decode tok/s | prefill s |
|---|---|---|---|
| NanoMind flags | 480 | 46.0 | 0.43 |
| Ollama, same GGUF | 428 | 43.9 | 0.49 |

Both run llama.cpp, so per-token speed is the engine's, not the wrapper's:
+12% prompt processing, +5% generation. The gap that users actually feel is
elsewhere:

- **The engine is always warm.** It starts with the app and stays loaded, so no
  message pays a model load. Ollama unloads after its keep-alive.
- **The prompt cache is reused.** Turn 1 of a chat processed 699 prompt tokens
  in 1.53 s; turn 2 processed **35** tokens in 0.15 s, because the earlier
  tokens were still in the slot's cache. Ten times less prefill work is worth
  more than a flag. It depends on the prefix staying byte-identical, which is
  why `fit()` drops whole messages and leaves headroom instead of trimming.
## Model load time

Spawn to `/health`, one server at a time, `-t 8` (physical cores), file already in
the OS page cache:

| model | context | load time |
|---|---|---|
| Qwen3.5-0.8B Q4_K_M | 2,048 | 2.6 s |
| Qwen3.5-2B Q4_K_M | 4,096 | 3.0 s |
| Qwen3.5-4B Q4_K_M | 4,096 | 9.1 s |

The app loads once at **Start** and keeps the engine warm, so this is a one-time
wait per session, not per message. A governor downgrade stops the engine, so the
next Start pays the smaller model's time. A first read after boot, with the file
not yet cached, is slower - more so on a spinning disk than on an SSD.

- **Model choice dominates every flag below.** 0.8B decodes at 46 tok/s on this
  machine, the 2B at 19. For reference, Ollama's own `qwen2.5:0.5b` measured 55
  tok/s and 262 tok/s prefill on the same prompt, so a 0.5B model is simply
  doing less work per token - at a lower capability than either Qwen3.5 file.

## Options tested and rejected

Same table, one change at a time, 0.8B:

| change | prefill tok/s | decode tok/s | verdict |
|---|---|---|---|
| baseline `-t 16` | 508 | 48.3 | keep |
| `-t 22` (every thread) | 441 | 39.0 | worse: SMT threads contend |
| `-t 8` (physical only) | 362 | 48.4 | same decode, slower prefill |
| `-fa on` | 445 | 42.6 | slower on this CPU path |
| `-fa on -ctk/-ctv q8_0` | 374 | 43.4 | half the cache, slower generation |
| `-ub 1024` / `-ub 256` | 399 / 408 | 48.3 / 47.5 | no gain |
| `-t 16 -tb 22` | 455 | 49.5 | inside the noise band |
| 2B + 0.8B draft (`--spec-type draft-simple`) | 117 | 10.5 | 2× slower: the draft costs as much as the target |
| `--spec-type ngram-cache`, repetitive prompt | 514 | 75.5 | +56%, but only on repeated text |
| `--spec-type ngram-cache`, unique prose | 446 | 42.9 | no gain, slightly slower prefill |

Speculative decoding verifies every drafted token, so it never changes the
answer - it is safe to enable, just not faster on this hardware. Flash
attention and quantised KV caches are GPU memory savers; on a CPU they cost
throughput.

## Vulkan pack, measured 14 Dec 2026

Same llama.cpp commit (`bf062c6`), built with `-DGGML_VULKAN=ON` and
`BUILD_SHARED_LIBS=OFF` after the Vulkan SDK 1.4.363 supplied `glslc`. One
exe, 60,424,192 bytes, SHA-256
`b5d4c04a880d35e8020c697feb420db4ceb965e704ba5af175fa1e369da78df2`, at
`src-tauri/binaries/vulkan/llama-server.exe`. `--list-devices` prints
`Vulkan0: Intel(R) Graphics (9026 MiB, 8319 MiB free)`. The CPU sidecar in
`binaries/` is unchanged and is still what the app starts. Point
`NM_SERVER` / `NANOMIND_SERVER` at the Vulkan exe to repeat a run.

Re-measured 17 Dec 2026 (same prompt shape, `-t 16`): CPU vs Vulkan `-ngl 20`
vs `-ngl 99` — 0.8B prefill 535 / 645 / 887 tok/s, decode 52.6 / 44.9 / 49.7;
2B prefill 205 / 374 / 422, decode 24.8 / 22.8 / 23.8; 4B prefill 91 / 143 /
189, decode 12.6 / 10.0 / 10.7. Prefill gains, decode stays behind the CPU on
this iGPU. The app now offers the pinned `b13409` release pack as an optional
download (Settings → Engine); it is off by default.

Ollama on this machine did not use the GPU. After the same 0.8B GGUF,
`ollama ps` reported `100% CPU`.

Same prompt as `bench-flags.ts gpu` and `vs-ollama` (about 208 prompt tokens,
160 token answer, 8,192 context, 16 threads). These are not the 8 Dec rows
above: that prompt was longer, and this machine had already been generating.

| engine | model | prefill tok/s | decode tok/s | prefill s |
|---|---|---|---|---|
| Vulkan `-ngl 99` | 0.8B | 18 | 22.4 | 11.64 |
| Vulkan `-ngl 20` (this machine's T2 flag) | 0.8B | 116 | 26.2 | 1.79 |
| CPU sidecar | 0.8B | 280 | 32.9 | 0.74 |
| Ollama, same GGUF, CPU | 0.8B | 300 | 29.9 | 0.69 |
| CPU sidecar | 4B | 74 | 5.9 | 2.80 |
| Vulkan `-ngl 20` | 4B | 74 | 2.7 | 2.80 |
| Vulkan `-ngl 99` | 4B | 135 | 7.5 | 1.54 |

The tier's partial offload is the slow column on both files. Full offload
helps the 4B (prefill 74 → 135, decode 5.9 → 7.5) and hurts the 0.8B. A short
0.8B load also logged that Flash Attention over K/V rows is unsupported on
this device and was turned off. The CPU pack stays the default until a model
this laptop actually serves is faster with the flag the app will pass.

## 35B-A3B on this 16 GB laptop, measured 14 Dec 2026

`Qwen3.5-35B-A3B-Q4_K_M.gguf`, 22,016,023,168 bytes, SHA-256
`3b46d1066bc91cc2d613e3bc22ce691dd77e6f0d33c9060690d24ce6de494375`. Vulkan
sidecar, `--load-mode mmap`, `--lazy-mode off`, `-t 8`, context 8,192, the
same ~208-token prompt and 160-token answer as the table above. Threads are 8
here, not 16. The catalog T2 default is the 9B file, which is not installed;
the 4B is the largest model already on disk. The ACPI thermal zone the
governor queries returned nothing, so there is no temperature for this run.

| placement | prefill tok/s | decode tok/s | prefill s | resident RAM |
|---|---|---|---|---|
| CPU sidecar, 4B | 39 | 8.60 | 5.33 | 3.7 GB |
| Vulkan `-ngl 99 -cmoe`, 35B-A3B | 2.6 | 2.68 | 78.5 | 5.2 GB, then 4.3 GB |
| Vulkan `-ngl 99`, 35B-A3B | did not load | | | |

The working set is the resident number. This iGPU uses system RAM, and the
log did not report a separate GPU allocation. With experts kept on the CPU the
server was listening in about 16 seconds, then spent 78.5 seconds before the
first generated token. llama.cpp warned that CPU tensor overrides with mmap
are slower than `--load-mode none`. Without `-cmoe`, both attempts died in
under a second of loading: `failed to allocate Vulkan0 buffer of size
1055852032` (`ErrorOutOfDeviceMemory`), including a retry after free RAM had
recovered to 3.7 GB.

2.68 tok/s is above the ~0.8 tok/s disk floor and below every tier floor (T0
is 3 tok/s, T2 is 5). The model stays on T4. `-cmoe` is not added to the
Vulkan path: the full offload never ran, so there is no speed comparison, and
this laptop does not get the file anyway.

## Five scenarios against Ollama, measured 14 Dec 2026

`bun scripts/bench-vs-ollama.ts`. The CPU sidecar the app ships, against
Ollama 0.40.6, on the same two GGUF files (`Qwen3.5-0.8B-Q4_K_M.gguf` and
`Qwen3.5-4B-Q4_K_M.gguf`). Ollama loaded them with `ollama create` from those
paths, so this is not Ollama's own quant. Context 8,192, temperature 0,
thinking off, 16 threads (this machine's physical cores). Each warm side got
one "Say hi." request first, then the measured call. One engine at a time.
This is the sidecar, not a click-through of the desktop app, so the governor
did not cut threads.

The Vulkan table earlier the same day (CPU sidecar 32.9 tok/s decode, Ollama
29.9) was a hotter machine and a different prompt pass. These rows are the
paired run. One pass, so expect a few tok/s of noise.

| scenario | side | prefill | decode | wall |
|---|---|---|---|---|
| 1. Warm short chat, 0.8B, 208 prompt tokens, up to 160 out | NanoMind | 481 tok/s (0.43 s) | 43.2 tok/s (143 tok) | 3.75 s |
| | Ollama | 350 tok/s (0.59 s) | 33.5 tok/s (147 tok) | 5.02 s |
| 2. Long prompt, 0.8B, 699 prompt tokens, one sentence | NanoMind | 476 tok/s (1.47 s) | 46.9 tok/s (14 tok) | 1.78 s |
| | Ollama | 331 tok/s (2.11 s) | 38.6 tok/s (14 tok) | 2.51 s |
| 3. Follow-up, 0.8B, 32 out | NanoMind | 0.30 s (93 tok counted) | 45.7 tok/s | 1.01 s |
| | Ollama | 0.32 s (297 tok counted) | 41.3 tok/s | 1.13 s |
| 4. Warm chat, 4B, 208 prompt tokens, 64 out | NanoMind | 66.7 tok/s (3.12 s) | 10.1 tok/s | 9.58 s |
| | Ollama | 73.6 tok/s (2.83 s) | 9.0 tok/s | 9.98 s |

Scenario 3 is a tie for the person waiting. Both servers reused the first
turn: Ollama's 915 tok/s on that call is a cache hit, not a faster cold
prefill (its cold prefill on the same file was 331 tok/s). The counters
disagree on how many prompt tokens the reuse covers (93 vs 297). The wait is
1.01 s vs 1.13 s.

Scenario 4 is a tie. Ollama's prefill is a little faster, NanoMind's decode
is a little faster, and the whole reply is 9.58 s vs 9.98 s. The 4B decode
here is at 16 threads. The 8.60 tok/s in the 35B section was the same file at
8 threads.

Scenario 5, cold start to the first streamed content token of "Reply with
exactly: hello", re-run after both models were unloaded:

| side | time to first token | working set |
|---|---|---|
| NanoMind, from process spawn | 1.29 s (healthy at 1.21 s) | 0.90 GB |
| Ollama, daemon already running, model just stopped | 1.77 s | 0.76 GB |

A first cold pass (1.62 s vs 2.37 s) is discarded. Ollama still held the 4B
(3.2 GB in `ollama ps`) during it.

The `rss` column in `.cache/bench-vs-ollama.txt` is not a memory measurement.
The shipped exe's process name is `llama-server-x86_64-pc-windows-msvc`, and
Ollama's runner is a different `llama-server.exe`, so the sampler attributed
the daemon (0.02 GB) or a leftover runner to the wrong side. `ollama ps`
after the warm run, both still loaded, both `100% CPU`: 0.8B 732 MB, 4B
3.2 GB. Those are Ollama's own sizes. The working sets in the cold table
above are the process that actually answered.

## What is left, in order of expected gain

1. **Do not ship `-ngl 20` on this iGPU.** The pack above is the measurement.
   The open question is a full offload (`-ngl 99`) of the T2 9B file, which is
   not on disk here, plus a cheaper quant (the next item) because K-quants are
   a weak GPU kernel. The installer still ships the CPU exe (ADR-005). No CUDA
   numbers here: this laptop has no NVIDIA GPU, so the CUDA pack only reached
   the device probe.
2. **A cheaper quantisation.** Q4_K_M is a K-quant; Q4_0/Q4_K_S kernels are
   simpler and often faster on CPUs. Needs a model variant in the catalog and
   a quality check, not just a flag.
3. **Thread affinity on the hybrid cores.** Windows schedules the 16 threads
   over P, E and low-power E cores freely. `--cpu-mask` pinned to the P-cores
   (visible in Task Manager as the first 6 processors) was not tested; the
   thread-count result suggests the gain is in prefill, not generation.
4. **Model choice stays the biggest lever.** 0.8B is 46 tok/s, 2B is 19 on the
   same machine. The tier already keeps 0.8B for T0/T1 hardware.

## What this means for a CLI, an API and MCP

The engine already exposes an OpenAI-compatible HTTP surface (ADR-015):
`--serve` binds it to a stable local port, and `llm.rs` speaks the same shapes
the app uses. That is the natural spine for all three:

- **CLI** - shipped as two scripts, `scripts/nanomind.sh` and
  `scripts/nanomind.cmd` (see `docs/CLI-SPEC.md`): `curl` against the Local API
  port, so the same model and key apply. Streaming to stdout and exit codes for
  a refused write are for a future standalone binary, which does not exist yet.
- **API** - mostly shipping what exists: document `/v1/chat/completions`
  against the serve port, add the bearer-key rule from ADR-015, and keep the
  tool endpoints off the public surface (they are not OpenAI shapes).
- **MCP** - a stdio server that wraps `tools.rs` (`list_files`, `read_file`,
  `write_file`, `make_folder`), keeping the folder allowlist and the approval
  prompt. Nothing new is granted; MCP clients inherit exactly the app's policy.

Disk-streaming inference (AirLLM-style) was evaluated as another way to make
large models usable on small machines and rejected: see
`docs/RESEARCH-AIRLLM.md` and ADR-017.
