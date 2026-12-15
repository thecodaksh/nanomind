# NanoMind

Hardware-aware local AI for Windows laptops. It looks at the machine, picks a model that fits, and streams the reply from one local engine. Chat history stays on the PC. Cloud is off until you turn it on, and then it uses your own key.

Built by [Codaksh Dev](https://codaksh.com/). Version 0.1.0, closed beta. Windows 10/11, 64-bit. The installer is not code-signed, and a signed build has not been published yet.

## What it is

NanoMind is a desktop app. A small Rust shell starts one `llama-server` process and keeps it. The window shows the model, the tier, free memory, CPU temperature, and the last measured decode speed.

It is not a hosted chatbot. Nothing is sent anywhere unless you download a model or tick Cloud.

## Why use it

- The model is chosen from the RAM and CPU you actually have. A 6 GB laptop is not offered a model that will not fit.
- One engine stays loaded, so the next message does not pay for a fresh start.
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

The build that ships is CPU-only. A GPU in the machine does not, by itself, move the model onto the GPU.

## How to use

1. Run NanoMind. The first screen shows the tier it picked (CPU, RAM, AVX2).
2. If no model is on disk, open Models and download one for that tier, or point at a GGUF you already have. Models already pulled by Ollama are listed and loaded from Ollama's folder. Nothing is copied.
3. Send a message. Tokens stream into the thread. The header shows decode speed from that reply, not from a guess.
4. Optional. Settings can keep the engine in the tray, start with Windows, or open the local API for other programs. Cloud stays off until you tick it and save your own key.

When a GitHub Release exists, the Windows installer is `NanoMind_0.1.0_x64-setup.exe` on that release. None has been published yet. Until then, build it:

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
| Shipped engine | CPU build of llama.cpp | Depends on the Ollama install |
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

## Requirements

| | Minimum | Comfortable |
|---|---|---|
| OS | Windows 10/11, 64-bit | Windows 11 |
| Memory | 6 GB, a 0.8B–2B model | 16 GB, a 9B model |
| CPU | x64 | AVX2 |
| Disk | about 1 GB for a small model | 6–25 GB for a larger one |
| GPU | Not required | Not used by the shipped engine |

Without AVX2 the app stays on the smallest tier on purpose.

## License

[MIT](LICENSE). Copyright 2026 Codaksh Dev.

Two folders keep their own licenses: `.claude/skills/unslop/` is CC-BY-4.0, © Damir Sokolovsky, and `.claude/skills/karpathy-guidelines/` is MIT.
