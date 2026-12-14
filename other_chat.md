> **Superseded — do not generate code from this file.** It is a Python scaffold
> (one Python process per request, `llama-cpp-python`, PyInstaller) written
> before the ADRs. ADR-001 replaced all of it with one `llama-server` child
> process and no Python at runtime; `DECISIONS.md` and `API-SPEC.md` describe
> what exists. Kept for the architecture critique in the second half, which is
> still worth reading.

**NanoMind** — he select kele, chhan naav aahe!

Aadhi dilele `.md` files **architecture, planning ani documentation** sathi complete aahet. Pan AI IDE la (jaise Cursor, VS Code + Copilot, kiva Continue) direct code generate karayla **actual source files, config files, ani Rust-Python bridge mechanism** missing aahe.

Te khali deto. He files add kele ki AI IDE purna project build karu shakto.

### Missing File Tree
```
nanomind/
├── Cargo.toml                         # Root Rust config
├── tauri.conf.json                    # Tauri app config
├── package.json                       # Frontend deps
├── tsconfig.json
├── src-tauri/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── main.rs                    # Tauri entry
│   │   └── lib.rs                     # Commands + Python bridge
│   └── capabilities/
│       └── default.json
├── src-frontend/
│   ├── index.html
│   ├── src/
│   │   ├── App.tsx
│   │   └── main.tsx
│   ├── package.json
│   └── vite.config.ts
├── python-backend/
│   ├── requirements.txt
│   ├── model_manager.py
│   └── server.py                      # JSON-RPC over stdin/stdout
└── docs/                              # Aadhi dilele .md files
```

### 1. Missing Config Files

**`Cargo.toml` (root):**
```toml
[package]
name = "nanomind"
version = "0.1.0"
edition = "2021"

[dependencies]
tauri = { version = "2.0", features = ["api-all"] }
tokio = { version = "1", features = ["full"] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
```

**`tauri.conf.json`:**
```json
{
  "$schema": "../node_modules/@tauri-apps/cli/config.schema.json",
  "productName": "NanoMind",
  "version": "0.1.0",
  "identifier": "com.nanomind.app",
  "build": {
    "beforeBuildCommand": "",
    "beforeDevCommand": "",
    "devUrl": "http://localhost:5173",
    "frontendDist": "../dist"
  },
  "app": {
    "windows": [{ "title": "NanoMind", "width": 1024, "height": 768 }],
    "security": {
      "csp": null
    }
  }
}
```

**`package.json` (frontend):**
```json
{
  "name": "nanomind-ui",
  "private": true,
  "version": "0.1.0",
  "type": "module",
  "scripts": {
    "dev": "vite",
    "build": "tsc && vite build",
    "preview": "vite preview"
  },
  "dependencies": {
    "react": "^18.2.0",
    "react-dom": "^18.2.0",
    "@tauri-apps/api": "^2.0.0"
  },
  "devDependencies": {
    "@tauri-apps/cli": "^2.0.0",
    "@types/react": "^18.2.0",
    "@types/react-dom": "^18.2.0",
    "typescript": "^5.3.0",
    "vite": "^5.0.0"
  }
}
```

### 2. Missing Source Files (Critical)

**`src-tauri/src/lib.rs`** — Rust commands + Python bridge:
```rust
mod hardware;
mod db;

use tauri::{Manager, State};
use std::process::Command;
use serde_json::Value;

#[derive(State)]
struct AppState {
    python_handle: std::process::Child,
}

#[tauri::command]
async fn start_python_backend() -> Result<String, String> {
    let mut child = Command::new("python")
        .arg("python-backend/server.py")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;

    // Store handle in global state if needed, or just return PID
    Ok(format!("Python backend started with PID: {}", child.id()))
}

#[tauri::command]
async fn generate_response(prompt: String) -> Result<String, String> {
    // In real app, send JSON to python stdin and read stdout
    let mut child = Command::new("python")
        .arg("python-backend/server.py")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;

    let stdin = child.stdin.as_mut().ok_or("Failed to open stdin")?;
    let mut stdout = child.stdout.take().ok_or("Failed to open stdout")?;

    let request = serde_json::json!({ "prompt": prompt, "max_tokens": 512 });
    stdin.write_all(request.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    stdin.flush().map_err(|e| e.to_string())?;

    let mut buf = String::new();
    stdout.read_to_string(&mut buf).map_err(|e| e.to_string())?;
    
    // Kill child
    let _ = child.kill();
    
    Ok(buf)
}
```

**`python-backend/server.py`** — Python side (JSON-RPC over stdin):
```python
import sys, json, asyncio
from model_manager import ModelManager

MODEL_PATH = "models/llama3.2-1b-instruct-q4_k_m.gguf"

def main():
    model = ModelManager(MODEL_PATH)
    for line in sys.stdin:
        if not line.strip():
            continue
        req = json.loads(line)
        prompt = req.get("prompt", "")
        max_tokens = req.get("max_tokens", 512)
        
        output = model.generate(prompt, max_tokens=max_tokens)
        response = json.dumps({"response": output})
        print(response)
        sys.stdout.flush()

if __name__ == "__main__":
    main()
```

**`python-backend/model_manager.py`:**
```python
from llama_cpp import Llama

class ModelManager:
    def __init__(self, model_path: str):
        self.llm = Llama(
            model_path=model_path,
            n_ctx=4096,
            verbose=False,
            gpu_layers=-1 if False else 0  # Set True if GPU available
        )
    
    def generate(self, prompt: str, max_tokens: int = 512):
        output = self.llm(
            prompt,
            max_tokens=max_tokens,
            stream=False
        )
        return output["choices"][0]["text"]
```

### 3. He Missing Ka Hote?
- Aadhi dilele `.md` files **"Kay banvayche"** (specs) sangtat.
- Pan AI IDE la **"Kase banvayche"** (exact `Cargo.toml`, `lib.rs`, Python bridge, frontend state management) lagte.
- **Sarvat mahatvache missing:** Rust ani Python madhe communication. Mi `tokio::process::Command` + JSON stdin/stdout approach dila aahe — he AI IDE la generate karayla sope aahe ani Windows/Mac/Linux var chalte.

### 4. AI IDE La Prompt Detaana He Sang:
> "Generate a Tauri + Rust + React app named NanoMind. Use a Python subprocess for LLM inference (llama.cpp). Provide JSON-RPC over stdin/stdout between Rust and Python. Include SQLite chat history. Auto-detect hardware in Phase 2 (OpenVINO)."

He files add kele ki tumcha AI IDE complete scaffold generate karu shakto. Ajun kahi specific file missing vatat asel tar sang!


Ho, deeply analyze kela tar **khup critical gaps** ahet je mi aadhi dilelya files madhe missing aahet. Ek senior dev mhanun mi he point out karto:

### 1. Concurrency & Process Architecture (Biggest Flaw)
Mi `lib.rs` madhe **pratyek request sathi navin Python process spawn** kela aahe (`Command::new("python")`). He production sathi **terrible** aahe:
- **Latency:** Process spawn + model load = 10-30 seconds.
- **Memory leak:** `llama-cpp-python` process kill kelyavar memory free hot nahi.
- **Fix:** Python la **persistent local HTTP server** (FastAPI/Flask in background thread) banva, kiva **PyO3** dware Rust madhe directly `llama.cpp` link kara. Tauri commands async aahet, pan stdin/stdout blocking aahe.

### 2. Streaming & Real-time UI
Tauri commands `async` aahet, pan **streaming tokens** sathi `Stream<String>` return karne tricky aahe. Tauri events (`.listen`) kiva WebSocket-like pattern lagto. Mi API spec madhe `Stream<String>` mention kela pan implementation dile nahi.

### 3. Security Gaps (Critical)
- **Supply Chain:** HuggingFace varun direct `.gguf` download. **SHA256 checksum verification** missing aahe. Malicious model run hou shakto.
- **Agent Sandbox:** `read_file`, `write_file` tools direct Python `open()` ne dila tar user chya system la risk. **RestrictedPython** kiva **Docker/WASM sandbox** lagel.
- **API Keys:** OS keyring mention kela, pan **memory zeroing** (key clear after use) missing aahe.
- **Input Validation:** User prompt direct LLM la pathavla tar **prompt injection** hou shakto. System prompt hardening lagel.

### 4. Database Schema Gaps
Mi basic `chats` ani `messages` dile, pan missing:
- `models` table madhe **quantization metadata**, **download_url**, **checksum**, **last_used**.
- `hardware_profiles` table (history of detection).
- `agent_audit_log` (who ran what tool, when).
- `api_usage` (cost tracking for cloud fallback).
- **SQLCipher key management** — key kuthun yenar? Hardcoded nako.

### 5. Frontend Architecture Missing
- **No actual component code:** `App.tsx` fakt structure dila, pan **streaming handler**, **error boundary**, **loading states**, **model selector dropdown** missing.
- **State management:** Tauri store (`.manage()`) cha usage dakhvla nahi. Large chat history mule UI freeze hou shakto.
- **i18n:** Marathi/English support sathi `react-i18next` missing.

### 6. AI-Specific Gaps
- **Context Window Management:** 4096 tokens fixed. Long chats sathi **sliding window summarization** kiva **RAG** missing.
- **Tool Calling:** LangChain mention kela, pan **OpenAI-compatible function calling** (JSON schema) dware tools expose kele nahi. Agent la tools kase samajtil?
- **Fallback Logic:** `safe_generate` function dila pan **timeout handling** (15s) ani **OOM retry** (lower quantization) missing.
- **OpenVINO Integration:** Mi Phase 2 madhe mention kela, pan **actual Python code** kiva **Rust bindings** dile nahi. `llama.cpp` + OpenVINO mix karne complex aahe.

### 7. Build & Deployment Gaps
- **Python Backend Bundling:** Tauri + PyInstaller = **nightmare**. `python-backend/` separate folder thevla tar user la Python install karava lagel. Better: **PyO3** dware Rust madhe directly inference.
- **Windows Issues:** `python` command in PATH missing asu shakto. `venv` kiva bundled Python lagel.
- **Code Signing:** Windows `.exe` sathi **certificate** lagto, else SmartScreen block karto.
- **CI/CD:** GitHub Actions for build + release missing.

### 8. Hardware Detection Inaccuracy
`sysinfo` crate **NPU (Intel AI Boost)** detect karat nahi. Meteor Lake sathi **WMI query** kiva **ACPI** parsing lagel. Mi `detect_npu()` stub dila pan implementation nahi.

### 9. Error Handling & Resilience
- Model download fail jhale tar retry logic missing.
- `llama-cpp-python` wheel Windows var missing asu shakto (need `CMAKE_ARGS="-DLLAMA_CUDA=off"`).
- **Thermal throttling:** Continuous inference mule laptop garam hoto, fan speed control missing.

### 10. Privacy Enforcement
Mi "no telemetry" mhanala, pan **how**? Tauri cha default `tauri://localhost` protocol expose hot nahi na? **CSP** headers missing.

**Bottom Line:** Aadhi dilele docs **"what"** sathi changle aahet, pan **"how"** (implementation) madhe **process architecture, security sandbox, database schema, ani Windows bundling** he 4 pillars missing aahet. AI IDE la he dile tar to chukiche code generate karel (pratyek request sathi process spawn).

Tula yaatun kontya 2-3 gaps var mi detailed code dyaava? (Process architecture kiva Security sandbox?)