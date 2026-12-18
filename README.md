# NanoMind

Hardware-aware local AI for Windows laptops. It looks at the machine, picks a model that fits, and streams the reply from one local engine. Chat history stays on the PC. Cloud is off until you turn it on, and then it uses your own key.

Built by [Codaksh Dev](https://codaksh.com/). Version 0.1.0, closed beta. Windows 10/11, 64-bit.

**[Download NanoMind for Windows](https://github.com/thecodaksh/nanomind/releases/download/v0.1.0-beta/NanoMind_0.1.0_x64-setup.exe)** (`NanoMind_0.1.0_x64-setup.exe`, 10.17 MB). The installer is not code-signed, so SmartScreen may warn. Models are not inside it. [Release notes and SHA-256](https://github.com/thecodaksh/nanomind/releases/tag/v0.1.0-beta).

Mac — coming soon.

## What it is

NanoMind is a desktop app. A small Rust shell starts one `llama-server` process and keeps it. The window shows the model, the tier, free memory, CPU temperature, and the last measured decode speed.

It is not a hosted chatbot. Nothing is sent anywhere unless you download a model or tick Cloud.

## Why use it

- The model is chosen from the RAM and CPU you actually have. A 6 GB laptop is not offered a model that will not fit.
- One engine stays loaded through a conversation, so the next message does not pay for a fresh start. Five minutes after the last reply it unloads. Heat can unload it sooner.
- Above 75 °C the next start uses fewer threads. Above 80 °C it drops a tier. Above 85 °C it stops. Those limits are in the app, not a setting you have to find.
- History is encrypted on disk. The key is in Windows Credential Manager.
- Other programs on this PC can call the same model through a local API, off by default.

## Features

| | |
|---|---|
| Chat | Streaming replies from a local GGUF. Thinking can be left off. |
| Models | A catalog checked by SHA-256, Hugging Face search, Ollama models used in place, and a GGUF you already have. |
| Tiers | T0–T4 from the hardware probe. The plan page shows what each tier may run. |
| Heat, memory, battery | Sampled on a timer. The window colors the reading green, amber, or red at the same marks the governor uses. |
| History | SQLite, each message sealed with ChaCha20-Poly1305. |
| Local API | `127.0.0.1:11435`, off until you enable it. Optional keys. Not port 11434. |
| CLI and MCP | Talk to that same local port. File tools are not exposed on MCP. |
| File tools | Inside folders you add. A write waits for Allow. |
| Cloud | Your key, any OpenAI-compatible provider. The footer shows what will be sent before you send it. |
| Updates | Settings reads the public GitHub release list once. A newer version shows a line and opens the release page. The app does not install it. |

## Tiers

The tier is a memory band. RAM, cores, and AVX2 pick it. A graphics card does not. You can still open a GGUF you already have. A catalog model from a higher tier is refused, with both tiers named, so a default saved on a bigger PC is not loaded after the machine drops a band.

| Tier | RAM | What it is for | Context |
|---|---|---|---|
| T0 Rescue | under 6 GB, or no AVX2, or 2 cores | 0.8B or 2B | 2,048 |
| T1 Baseline | 6–11 GB | 4B | 4,096 |
| T2 Standard | 12–23 GB | 9B, or a 4B if that is what is installed | 8,192 |
| T3 Large | 24–47 GB | 9B to 14B | 16,384 |
| T4 High-end | 48 GB and up | 20B-class and MoE files such as Qwen3.5-35B-A3B | 32,768 |

T2 and above plan a GPU offload. The window shows that plan and, separately, the backend that is actually serving. On this build those two differ: the plan can say Vulkan while the engine says CPU.

## If the PC has a GPU

The installer ships a CPU build of `llama-server` with its DLLs, about 16 MB together. It answers `--list-devices` with `(none)`, so the app does not pass `-ngl` and does not claim Vulkan or CUDA. The card's name still shows on This machine. Chat runs on the CPU. An RTX 3050 with 4 GB does not change that until a GPU build of the same engine is the one NanoMind starts.

What that card can hold, when a GPU build is the one running:

- A 4B Q4 file is about 2.5 GB. It can sit on a 4 GB card.
- A 9B Q4 file is about 5.5 GB. It does not fit in 4 GB. Splitting layers between the card and the CPU was slower than the CPU on the laptop we measured, so partial offload is not the default.
- A 35B mixture-of-experts file is about 20.5 GB. The 4 GB card can take the small always-on part. The experts need system RAM. A 16 GB PC cannot keep them there.

On this laptop's Intel graphics, 14 December 2026, the same CPU sidecar was faster than Vulkan at the T2 flag (`-ngl 20`): 0.8B decode 32.9 tok/s against 26.2, and 4B decode 5.9 against 2.7. Putting the whole 4B on the GPU reached 7.5 tok/s. Re-measured 17 December 2026: Vulkan raised prefill 1.6–2× but decode stayed 5–20% below the CPU. The installer still starts the CPU engine; the Vulkan pack is an optional download (Settings → Engine), never a silent one, and it is off until the user turns it on. The CUDA 12.4 pack is the same opt-in download for NVIDIA cards.

![Decode on CPU and on this laptop's Intel graphics. Partial offload is the short bar.](docs/images/gpu.png)

## Big models

A mixture-of-experts file stores a large model and uses a small slice of it for each token. Qwen3.5-35B-A3B is about 35B parameters stored and about 3B active. The router inside the model picks a few experts for every token, then a different few for the next one. It does not park a "coding worker" on the GPU for the afternoon.

llama.cpp and Windows already place those weights. NanoMind does not add a second process that copies an expert to the GPU when a topic comes up and copies it back when the answer ends. That shift happens hundreds of times in one reply, and the next expert is not known until the middle of the token.

| Part | How often | Where it sits |
|---|---|---|
| Attention, router, shared layers | Every token | GPU when the running engine can see one, otherwise RAM |
| Experts just chosen | This token | RAM |
| Experts this reply has not touched | Not this token | The NVMe file, through the mapping the OS already has |
| The conversation (KV cache) | Every new token | RAM. This grows with context and is a common reason a laptop gets hot. |

![Attention on the GPU or in RAM, the experts just chosen in RAM, and cold experts in the NVMe file.](docs/images/place.png)

Cold pages fall back to the SSD when Windows needs the memory. Nothing writes the weights back. If the resident share of the file drops to about 80%, generation is roughly 10× slower. At about 60% it sits near 0.8 tok/s. Re-reading the whole file from disk for every token, the AirLLM approach, was 13–30 seconds per token on hardware like this. That is not a chat, so it is not in the app.

Using fewer experts than the model was trained with would change the answers. That is a separate measurement. This version does not do it.

On this 16 GB laptop the 35B-A3B file was loaded with Vulkan, memory-mapped, experts kept on the CPU:

| | 35B-A3B | 4B on the CPU, same prompt |
|---|---|---|
| First token | 78.5 s | 5.33 s |
| Decode | 2.68 tok/s | 8.60 tok/s |
| Resident RAM | 5.2 GB, then 4.3 GB | 3.7 GB |

That 4B column used 8 threads. The Ollama table further down used 16, and its 4B decode was 10.1 tok/s. 2.68 tok/s is above the disk floor and below every tier floor (T2's floor is 5). Asking for the whole model on the GPU died in under a second: it could not allocate a 1 GB buffer. The file stays on T4. An average laptop is not offered it.

![35B-A3B decode at 2.68 tok/s beside the 4B model at 8.60 tok/s, on this 16 GB laptop.](docs/images/moe.png)

## How to use

1. Run NanoMind. The first screen shows the tier it picked (CPU, RAM, AVX2).
2. If no model is on disk, open Models and download one for that tier, or point at a GGUF you already have. Models already pulled by Ollama are listed and loaded from Ollama's folder. Nothing is copied.
3. Send a message. Tokens stream into the thread. The header shows decode speed from that reply, not from a guess.
4. Optional. Settings can keep the engine in the tray, start with Windows, or open the local API for other programs. Cloud stays off until you tick it and save your own key.

Install from the [Windows download](https://github.com/thecodaksh/nanomind/releases/download/v0.1.0-beta/NanoMind_0.1.0_x64-setup.exe) above. To build it yourself:

```bash
bun install
bun run build
```

The build needs `src-tauri/binaries/llama-server-x86_64-pc-windows-msvc.exe`. See `src-tauri/binaries/README.md`. A browser-only preview with sample data is `bun run dev:ui`.

Day-to-day use is in [docs/USER-GUIDE.md](docs/USER-GUIDE.md).

## Comparison

Ollama is the close neighbor: both run llama.cpp on a GGUF. OpenCode and OpenMausBot are different products (a coding agent, and a computer-use agent). This table is only NanoMind and Ollama.

| | NanoMind | Ollama |
|---|---|---|
| What you open | A chat window sized to the PC | A local server, and its own app |
| Who picks the model | The tier, from RAM and CPU. You can override. | You do |
| Heat | Cuts threads at 75 °C, drops a tier at 80 °C, stops at 85 °C | Not part of the server |
| Chat history | Encrypted on this PC | Not this app's job |
| API | `127.0.0.1:11435`, off by default | `127.0.0.1:11434` |
| Shipped engine | CPU build of llama.cpp. A GPU is shown, and not used, until a GPU build is the one running. | Depends on the Ollama install |
| A 20 GB MoE file on 16 GB | Refused. Measured at 2.68 tok/s when forced. | Not this comparison |
| Same 0.8B file, this laptop | Faster prefill and decode. See below. | The other column |
| Same 4B file, this laptop | A tie | A tie |

## Benchmark

One machine, 14 December 2026: Intel Core Ultra 7 155H, 16 physical cores, 22 threads, 15.5 GB RAM. NanoMind's CPU sidecar against Ollama 0.40.6. Same GGUF files, context 8192, temperature 0, thinking off, 16 threads. One run, so expect a few tok/s of noise. This is the engine, not a click-through with the heat governor cutting threads.

| Scenario | NanoMind | Ollama |
|---|---|---|
| Warm short chat, 0.8B, 208 prompt tokens | prefill 481 tok/s, decode 43.2 tok/s, 3.75 s | prefill 350 tok/s, decode 33.5 tok/s, 5.02 s |
| Long prompt, 0.8B, 699 tokens, one sentence | prefill 476 tok/s, decode 46.9 tok/s, 1.78 s | prefill 331 tok/s, decode 38.6 tok/s, 2.51 s |
| Follow-up, 0.8B, 32 tokens out | 1.01 s | 1.13 s |
| Warm chat, 4B, 208 prompt tokens, 64 out | prefill 66.7 tok/s, decode 10.1 tok/s, 9.58 s | prefill 73.6 tok/s, decode 9.0 tok/s, 9.98 s |
| Cold start to the first token | 1.29 s from process spawn | 1.77 s, daemon already running |

On the 0.8B file NanoMind read and wrote faster. On the 4B file the two replies were within half a second. The follow-up was a tie. Both stayed on the CPU (`ollama ps` reported 100% CPU). Full tables and the method are in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

![Decode, NanoMind against Ollama, on the 0.8B and 4B files.](docs/images/decode.png)

![Prefill, same run. NanoMind leads on the 0.8B file. On the 4B file Ollama's prefill is higher.](docs/images/prefill.png)

## Requirements

| | Minimum | Comfortable |
|---|---|---|
| OS | Windows 10/11, 64-bit. Mac is coming soon. | Windows 11 |
| Memory | 6 GB, a 0.8B–2B model | 16 GB, a 9B model |
| CPU | x64 | AVX2 |
| Disk | about 1 GB for a small model | 6–25 GB for a larger one |
| GPU | Not required | Named on This machine. The shipped engine still runs on the CPU. |

Without AVX2 the app stays on the smallest tier on purpose.

## License

[MIT](LICENSE). Copyright 2026 Codaksh Dev.
