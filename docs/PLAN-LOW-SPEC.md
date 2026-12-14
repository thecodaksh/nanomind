# Plan: a cool average laptop, then MoE that actually fits

**Status:** proposal, not an ADR. Nothing here is implemented by writing this file.
`docs/DECISIONS.md` still wins. ADR-017 still rejects AirLLM and any Python
layer stream. This plan says what to build next, what the “workers on SSD”
idea really is, and which part of that idea to measure before any code.

## Goal

Beat Ollama on an average Windows laptop (about 8–16 GB RAM, integrated
graphics, NVMe) by being the app that stays fast enough to chat and cool
enough to keep using. Other programs reach the same engine through the local
API on `127.0.0.1:11435`.

A bigger MoE model is a later step, and only when a measurement says an
average laptop can hold the part of the model that runs every token.

## What this plan does not do

- No token shop for Gemini, DeepSeek, or ChatGPT. Cloud stays the user’s own
  key (ADR-013). Cheap hosted models are a different product.
- No AirLLM, no per-token Python loader, no second inference runtime (ADR-001,
  ADR-017).
- No custom “worker” process that copies expert tensors from SSD to GPU when a
  topic comes up and copies them back when the answer ends.
- No change to how many experts the model activates, until a bench shows the
  quality still holds.
- No MCP file tools. CLI and MCP stay thin clients of the local API.
- No freemium logic from `stratergy.md`.

## Check: workers on GPU, RAM, and the SSD

The picture is: most of a big model sleeps on the NVMe, a small always-on part
sits in RAM, the GPU does the work the user is waiting on, and finished work
goes back to where it was. MoE is the architecture that makes that picture
almost true. A custom shifter is not how you get it.

### What an MoE model actually does

A model such as Qwen3.5-35B-A3B stores about 35B parameters and uses about 3B
of them for each token. Gemma 4 26B-A4B and gpt-oss-20b in the T4 catalog are
the same kind of file. The router inside the model picks a few experts for
**every token**, then a different few for the next token. It does not pick
“the coding worker for this question” and keep it hot until the user changes
topic.

So the shift the user described — call a worker, move it to the GPU, do the
job, put it back — happens hundreds of times in one reply, not once a day.
The set of experts is not known until the router runs, which is in the middle
of the token. A scheduler that waits for “the user needs X” cannot prefetch
the right experts. The model already is that scheduler.

### Where each part can live

| Part | How often it is used | Where it should sit |
|---|---|---|
| Attention, router, shared layers | Every token | GPU if one exists, otherwise RAM |
| The experts just chosen | This token, maybe the next few if they repeat | RAM, so the read is memory bandwidth |
| Experts this chat has not touched | Not this token | NVMe, via the file the OS already mapped |
| KV cache (the conversation) | Every new token | RAM. This grows with context and is a common reason a laptop gets hot |

llama.cpp already does this split. The OS maps the GGUF (`mmap`). Pages that
are used stay in RAM. Pages that go cold return to the SSD when Windows needs
the memory. Nothing in NanoMind has to copy them back. `-cmoe` keeps expert
weights on the CPU while other tensors can sit on the GPU. `engine.rs` already
passes `-cmoe`, and only when the sidecar’s backend is CUDA. `-ngl` moves
layers to the GPU, and only when `llama-server --list-devices` sees a device.
The shipped sidecar is CPU-only, so today neither flag is doing this job.

### Why a hand-built shifter is slower

Disk streaming was measured. If the resident share of the file falls to about
80%, generation is roughly 10× slower. At about 60% it sits near 0.8 tok/s.
AirLLM, which re-reads weights from disk every token, landed at 13–30 seconds
per token on hardware like this, including an NVMe Windows box. A 60-token
answer at that rate is many minutes. That fails the streaming chat contract.

MoE does not escape the cliff by itself. Active weights are smaller than the
file, which helps **only while those active experts stay in RAM**. The moment
each token faults a new expert from the SSD, the disk is the bottleneck again.
“Once a day in RAM, otherwise on the SSD” is the wrong schedule: the working
set changes every token, and the OS page cache is already the thing that keeps
recent experts in RAM and lets the rest fall back to the file.

Scaling the number of active experts (using fewer than the model was trained
to use) is a quality change, not a placement change. It needs its own bench:
same prompts, full expert count against a reduced count, tok/s and a blind
read of the answers. It is not part of the first MoE work.

### Verdict

Use MoE models. Let llama.cpp and Windows place the weights: GPU for the
always-on math when a real device exists, RAM for the experts in play, NVMe
for the cold pages. Do not write a worker pool that migrates experts by topic.

An average laptop does not get a 20 GB MoE file in the default tier. The
catalog already puts `qwen3.5-35b-a3b` (20.5 GB), `gemma-4-26b-a4b`, and
`gpt-oss-20b` on T4. ADR-003 refuses a catalog model whose tier is above the
machine. That rule stays. The allowed experiment is one measurement, below,
before any tier change.

## Order of work

Each step has a finish line. A later step does not start by weakening an
earlier one.

### 1. Vulkan sidecar, then a number against Ollama

The CPU-only binary ignores `-ngl`. On this machine the same 0.8B GGUF was
about 46 tok/s here and 44 tok/s in Ollama on 8 Dec. That is not a lead.

**Measured 14 Dec 2026.** The Vulkan pack builds and `--list-devices` sees
Intel Graphics. Ollama on this laptop stayed on the CPU. With the flag T2
actually passes (`-ngl 20`), both the 0.8B and the 4B were slower than the CPU
sidecar. Full offload helped only the 4B, and only a little. The app still
starts the CPU sidecar. Numbers and the pack hash are in `docs/PERFORMANCE.md`.
The next GPU question is the 9B at `-ngl 99`, not turning the pack on.

Finish when:

- A Vulkan `llama-server` is the sidecar the app actually probes, SHA-256
  checked, still one process (ADR-001, ADR-005).
- `Status.backend` is `vulkan` only if `--list-devices` saw a GPU. A CPU build
  keeps reporting `cpu`.
- `scripts/bench-flags.ts` has been re-run against Ollama on the same GGUF,
  with GPU offload on both sides if Ollama has it. The result is written into
  `docs/PERFORMANCE.md`.
- The installer still ships the small CPU pack. The Vulkan pack is a download
  after the probe, not a silent 1 GB payload (ADR-005).

### 2. Heat acts before 85 °C

**Implemented 14 Dec 2026.** Above 75 °C the next start uses half the physical
cores and a running engine is stopped. Above 80 °C it drops one tier. Above
85 °C it still pauses. ACPI is read first; when that class is empty the
`_TZ.CPUZ` performance counter is used. With neither reading the screen says
temperature unavailable, and a decode rate that falls to half the previous
reading counts as the same first step. One condition still acts once.
Thresholds live in `governor.rs`.

The governor already stops the engine above 85 °C, stops under 20% battery off
AC, and drops one tier when tok/s or free RAM crosses the tier floor. 85 °C is
late on a cheap laptop: the chip is already throttling, and the user already
feels it.

Many laptops expose no ACPI zone. On this one the `_TZ.CPUZ` counter still
reports the CPU, so that reading feeds the same bands. The code remembers
“no temperature” for the session only when neither source returns a number.
On those machines the signal is the one already measured: tok/s falling
across a reply, and free RAM.

Finish when:

- With a sensor, a new band below 85 °C cuts threads or context first, then
  one tier, and only then pauses. The notice quotes the same number that fired.
- Without a sensor, the UI says temperature is unavailable, and a clear tok/s
  drop still counts as pressure.
- Thresholds stay in `governor.rs`, not in a settings form.
- One condition still acts once, so a manual restart is not undone 30 seconds
  later (ADR-012).

### 3. Warm while chatting, gone when idle or hot

**Implemented 14 Dec 2026.** A local reply keeps the model resident, including
the gap between turns. Five minutes after the last reply the engine unloads.
A heat band unloads it as well, and the header reads cooling until the
temperature is back under 75 °C, then idle. The next message pays one load.
Auto-load and “start with Windows” are unchanged and still off until the user
turns them on.

A loaded model is why the second message is fast (prompt cache, no reload).
It is also why a weak laptop stays warm after the answer. Ollama unloads on a
timer and does not look at heat.

Finish when:

- During a conversation the selected model stays loaded.
- After idle, or when the heat band from step 2 is active, the engine unloads
  and the next message pays one load. Load time is already known: about 3 s
  for a 2B file, about 9 s for a 4B file when the file is in the page cache.
- Auto-load and “start with Windows” stay off until the user turns them on
  (ADR-018, ADR-019).
- The window shows loaded, idle, or cooling, in the same lamp language as the
  rest of the shell.

### 4. One door for other apps

**Checked 14 Dec 2026.** With the CPU sidecar listening on `127.0.0.1:11435` and no API key, the curl in `docs/USER-GUIDE.md` returned `Hello! How can I help you today?` from `nanomind-local`. `GET /v1/models` listed that one name. After the process stopped, curl exit 7, nothing listening. Ollama stayed on `127.0.0.1:11434` the whole time (`/api/tags` returned 200 before and after). The switch in Settings stays off until the user turns it on. CLI and MCP keep calling this port and do not gain file writes.

Port 11435, off by default, is the Ollama-compatible surface: chat, models,
embeddings, as llama-server already speaks them (ADR-015). CLI and MCP call
that port. They do not grow a second server, and they do not gain file writes.

Finish when a documented curl to `http://127.0.0.1:11435/v1` works with the
switch on, fails with it off, and Ollama can still own 11434 at the same time.

### 5. MoE residency, as a measurement first

Only after steps 1–3. The question to answer is narrow:

On a 16 GB laptop with NVMe, load `qwen3.5-35b-a3b` (20.5 GB on disk, about
3B active) through the Vulkan sidecar with `mmap` and `-cmoe` if the backend
is allowed to pass it. Record resident RAM, GPU memory, tok/s, and temperature
across a 160-token answer. Repeat with the T2 default model on the same
prompt.

Read the result this way:

- If decode stays in the range of the tier floors (several tokens per second,
  not about 1), write an ADR that offers this MoE on machines whose free RAM
  can hold the active path plus the KV cache, and say on the Models page that
  cold experts stay on the SSD. Pass `-cmoe` on Vulkan too, not only CUDA,
  once the bench shows the CPU expert placement is the faster one.
- If decode falls to the disk floor (~0.8 tok/s or multi-second tokens), do
  not add the model to the average-laptop tier. Leave it on T4. The Models
  page keeps refusing it with the tier message ADR-003 already returns.

Either outcome is a finished step. Building a migrator is not the fallback
when the number is bad.

**Measured 14 Dec 2026.** The catalog file is on disk
(22,016,023,168 bytes, SHA-256
`3b46d1066bc91cc2d613e3bc22ce691dd77e6f0d33c9060690d24ce6de494375`). Vulkan
sidecar, `--load-mode mmap`, `--lazy-mode off`, `-ngl 99`, `-cmoe`, 8 threads,
8,192 context, the same ~208-token prompt and 160-token answer. Decode was
2.68 tok/s and prefill took 78.5 s. The process held 5.2 GB before the answer
and 4.3 GB during it, so most of the 20.5 GB file stayed on the NVMe. The same
prompt on the installed 4B (the 9B T2 default is not on this machine) decoded
at 8.60 tok/s in 3.7 GB. Loading again with `-ngl 99` and no `-cmoe` failed
twice: Vulkan could not allocate a 1.0 GB buffer. 2.68 tok/s is above the
~0.8 tok/s disk floor and below every tier floor (T0 is 3). The ACPI zone the
governor reads did not report a temperature. The model stays on T4. No new
ADR, and `-cmoe` stays CUDA-only. Numbers are in `docs/PERFORMANCE.md`.

## What “done” feels like on an 8–16 GB laptop

The default model fits the RAM band. A reply streams without the fan being the
only feedback. If the machine heats up, the app slows itself or unloads, and
the screen says which. A second message in the same chat does not reload the
file. Another program can use the model only after the user turns the local
API on. A 20 GB MoE file appears in the list only if step 5 measured it as
chat-fast on that class of machine.
