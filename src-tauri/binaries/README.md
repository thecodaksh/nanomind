# Engine binaries

`engine::resolve_server()` looks for the inference engine here during
development. Download a **pinned** llama.cpp build (v1.0.0 or one `bNNNNN`)
and rename the executable to `llama-server.exe`.

CPU baseline (what the installer ships, ~16 MB installer: `llama-server.exe`
plus its root DLLs from this zip):

```
https://github.com/ggml-org/llama.cpp/releases/download/<tag>/llama-<tag>-bin-win-cpu-x64.zip
```

Acceleration packs, downloaded on demand in production (ADR-005):

```
llama-<tag>-bin-win-vulkan-x64.zip          NVIDIA / AMD / Intel, one pack
llama-<tag>-bin-win-cuda-12.4-x64.zip       + cudart-llama-bin-win-cuda-12.4-x64.zip
llama-<tag>-bin-win-openvino-2026.4.1-x64.zip   NPU / Intel GPU experiments only
```

For `tauri build`, the file must carry the target triple. That file stays the
CPU engine the installer ships (ADR-005). Put the zip's root DLLs in
`binaries/` too; `tauri.conf.json` ships `binaries/*.dll` beside it:

```
binaries/llama-server-x86_64-pc-windows-msvc.exe
binaries/*.dll
```

A local source build with `-DBUILD_SHARED_LIBS=OFF` gives one static exe with no
engine DLLs (see `AGENTS.md`), but `bun run build` still fails if
`binaries/*.dll` matches nothing because Tauri resolves `bundle.resources`; keep
at least one DLL there. CI and release use the official CPU zip and its DLLs.

The app can also download the pinned Vulkan and CUDA packs itself (Settings →
Engine, ADR-005). They land in app data `packs/vulkan/` and `packs/cuda/`, each
archive is SHA-256 checked, and a pack is used only when the user turns it on.

A Vulkan build of the same llama.cpp commit can sit beside it for dev runs, as
one exe:

```
binaries/vulkan/llama-server.exe
```

The app does not pick that file up on its own. Point at it with
`NANOMIND_SERVER` when you want a run on the GPU. On this machine the 14 Dec
2026 bench was slower than the CPU pack for the tier's `-ngl 20`, so the CPU
sidecar stays the default. See `docs/PERFORMANCE.md`.

Override the lookup entirely with `NANOMIND_SERVER=/path/to/llama-server.exe`.

Models are **not** committed. Put GGUF files in the folder reported by the app
(`%APPDATA%\NanoMind\models` by default) or set `NANOMIND_MODELS`.
