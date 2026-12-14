# R&D: AirLLM, and running a model bigger than memory

AirLLM (`lyogavin/airllm`) routinely comes up as "run a 70B model on a 4 GB
GPU". This note records what it actually does, what it costs, and why NanoMind
does not use it — measured or cited, no marketing numbers.

**Verdict:** rejected. The mechanism needs a PyTorch/transformers hot path
(ADR-001 forbids it), it is 100-1,000× slower per token than a resident model,
and the hardware NanoMind targets has the opposite problem: its models already
fit. What the project needs from this idea is already in `llama-server`.

## How it works

A transformer evaluates one layer at a time, so only one layer's weights are
needed at any moment. AirLLM makes that the residency rule:

1. **Split** — on first run the checkpoint is downloaded and rewritten as one
   safetensors file per layer (and per expert, for MoE). Sharding by layer, not
   by the 10 GB chunks Hugging Face ships, is what keeps the read small.
2. **Stream** — the model is instantiated on PyTorch's `meta` device, which
   holds no memory. Forward hooks on the embedding, each decoder layer, the
   final norm and `lm_head` pull that module's weights from disk before it runs
   and drop them after.
3. **Prefetch** — a background worker reads layer N+1 while layer N computes,
   measured by the project at roughly +10%.
4. **Compression (optional)** — 4-bit or 8-bit block quantisation shrinks the
   bytes read. Enabling it disables prefetch, so the two gains do not stack.
5. **MoE (v3+)** — a token routes to a few experts, so only those experts are
   streamed rather than the whole layer.

Every generated token repeats the whole pass. Peak memory tracks the largest
single layer, not the model — hence the 4 GB claim.

## What it costs

Because the weights are re-read per token, the ceiling is disk bandwidth, and
the project's own measurements are the honest ones:

| setup | model | speed |
|---|---|---|
| A100, same model, weights resident | 8B | 0.43 s per answer |
| A100 through AirLLM | 8B | 107 s per answer (250×) |
| Mac Mini 16 GB, internal SSD | Llama 3.1 8B | 19.6 s/token |
| RTX 5060 Ti 16 GB, NVMe, Windows 11 | Qwen2.5-3B | 28.6 s/token (issue #364; GPU at ~6%) |
| NVIDIA GB10 | Qwen2.5-32B | 13.3 s/token (issue #330) |
| RTX 6000 Ada, v3.1.0 release notes | Kimi K3 2.8T | 292 s/token, 900 s one-time setup |

A 60-token reply at 13 s/token is 13 minutes; at 28 s/token, 28 minutes. The
arithmetic is not subtle — a 70B fp16 model is ~141 GB, so on a ~7 GB/s NVMe
one full pass per token is ~20 s, and 4-bit cuts that to ~5 s while giving up
prefetch. AirLLM is built for offline batch work and memory-constrained
research, not for a chat window.

## Why it does not belong in NanoMind

- **ADR-001.** The app is Rust plus one `llama-server` child process, with no
  Python runtime, no `pip`, no `.venv`. AirLLM is a Python library on
  transformers; adopting it means reintroducing exactly the dependency and
  packaging risk ADR-001 was written to remove, and it cannot use the pinned
  `llama-server` binary at all.
- **The premise does not hold here.** Measured on this machine at 8,192
  context with one slot: 0.8B Q4_K_M peaks at **912 MiB** RSS, the 2B at
  **1,955 MiB**. The target hardware is 8 GB RAM with integrated graphics, and
  the catalog tops out at the 9B tier. Nothing the app offers needs disk
  streaming, so the trade AirLLM makes — hundreds of times the latency for
  memory it does not need — buys nothing.
- **Interactive latency is the product.** Streaming tokens is a first-class
  contract (`chat` emits tokens incrementally). A model that produces one token
  every 13 seconds turns streaming into a spinner with extra steps.
- **The one good idea is already implemented.** Prefetching I/O behind compute
  is what `mmap` does at page granularity in llama.cpp, and the OS page cache
  does it better than a single prefetch thread.

## What the same problem costs with llama.cpp

AirLLM's real subject is "the model does not fit". llama.cpp answers that with
`mmap` and partial residency, and the cliff was measured (Big Iron, Oct 2026):

| share of the model resident | generation |
|---|---|
| 95% | full speed; the faults are a one-off |
| 79% | ~10× slower |
| 63% | ~40× slower |
| 63% and below | flat at ~0.8 tok/s — the disk is the bottleneck |

So there is no gentle middle: either the model nearly fits, or generation
collapses to about a token per second, close to what AirLLM achieves. For the
rare "model too big" case, this build's own flags are the native options:

- `-lm auto|none|mmap|mlock` — how the weights are loaded and kept.
- `-ncmoe N` / `-cmoe` — keep MoE expert weights on the CPU (already used by
  `engine.rs` on CUDA builds), which is AirLLM's expert-streaming argument done
  with page cache instead of Python hooks.
- `-ot pattern=buffer` — pin individual tensors to a buffer type, for a
  deliberate partial offload.

None of these make a model that does not fit fast; they make it possible. The
product answer stays the tier rule in ADR-003: pick a model the machine can
hold, and say so when it cannot.

## If it is ever revisited

The only case where AirLLM's numbers would be worth re-examining is a machine
being asked to run a dense model of 30B+ with 8 GB of RAM and an SSD, offline,
where minutes per answer are acceptable. That is a batch tool, not this app —
and even there, `llama-server` with `mmap` reaches the same ~0.8-1 tok/s floor
without a Python stack. Re-run `scripts/bench-flags.ts` with such a model and
compare before believing any of it.

Sources: `huggingface.co/blog/lyogavin/airllm`; `github.com/lyogavin/airllm`
issues #330, #364, #374; the v3.1.0 release notes; `bigiron.cc/guides/running-a-model-bigger-than-your-ram`;
`kunalvohra.com/blog/airllm-on-a-16gb-mac-mini`; `qiita.com/Ihmon/items/40d9cf8f17c62d150c4d`.
