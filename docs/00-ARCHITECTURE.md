> **Superseded — kept for history.** This document describes the pre-ADR design:
> a Python/PyO3 inference layer, OpenVINO and DirectML backends, SQLCipher, and
> automatic cloud fallback. `DECISIONS.md` replaces all four: the engine is one
> `llama-server` sidecar (ADR-001), the NPU is a battery mode at most (ADR-004),
> history uses application-layer ChaCha20-Poly1305 (ADR-009), and cloud is
> explicit per request with no automatic fallback (ADR-013). For what is actually
> built, read `DECISIONS.md`, `API-SPEC.md` and `README.md`.

# docs/00-ARCHITECTURE.md
# Architecture Overview

## 1. System Layers

### Layer 1: Presentation (Tauri Frontend)
- Built with React/Vue + Tauri
- Chat UI, Model Manager, Settings, Hardware Dashboard
- Single `.exe` installer for Windows

### Layer 2: Application Logic (Rust)
- Tauri commands bridge frontend ↔ backend
- State management (Tauri store or custom)
- Config management (TOML/JSON)

### Layer 3: Inference Engine (Python/Rust Hybrid)
- **Primary**: `llama.cpp` via PyO3 for GGUF models
- **Acceleration**: OpenVINO backend for Intel NPU/GPU
- **Fallback**: DirectML (Windows GPU) or CPU
- **Cloud**: HTTP client to OpenRouter/Gemini

### Layer 4: Data Persistence
- **SQLite** with SQLCipher (encrypted at rest)
- Tables: `chats`, `messages`, `models`, `api_keys`, `hardware_profiles`
- Local-first: No data leaves machine unless cloud fallback enabled

### Layer 5: Agentic Framework
- LangChain Python backend exposed via PyO3
- Tools: Calculator, FileSystem, WebSearch, CodeInterpreter
- Local agent uses local LLM; complex tasks auto-route to cloud

## 2. Hardware Detection Flow
App Start → Detect CPU Cores/Threads → Detect RAM (MB) → Detect GPU (Intel Arc/Integrated) → Detect NPU (Intel AI Boost via DMI/ACPI) → Recommend Model Size: - < 8GB RAM: 0.5B - 1B (Q4_K_M) - 8-16GB RAM: 3B - 7B (Q4_K_M) - > 16GB RAM: 7B - 14B (Q5_K_M) → Auto-select Backend: - NPU present → OpenVINO - GPU present → DirectML / SYCL - None → llama.cpp CPU


## 3. Inference Routing Logic
```python
def select_inference_backend(hardware_profile, model_size):
    if hardware_profile.npu_available and model_size <= 7B:
        return "openvino"
    elif hardware_profile.gpu_available:
        return "directml"  # Windows
    else:
        return "llamacpp_cpu"

## 4. Cloud Fallback Strategy
Local inference timeout: 15 seconds
If timeout or OOM: trigger cloud fallback
User must opt-in via settings
API keys stored encrypted in OS keyring (Windows: Credential Manager)
Cost tracking: log tokens and estimated cost