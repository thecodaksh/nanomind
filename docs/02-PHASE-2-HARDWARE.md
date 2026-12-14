> **Superseded — kept for history.** ADR-004 demoted this whole premise. The NPU
> path (`GGML_OPENVINO_DEVICE=NPU`) collapses with context — 10.8 tok/s at 0
> context, under 1 tok/s at 8k on Lunar Lake — and OpenVINO GenAI needs INT4
> static-shape exports. NanoMind does not use OpenVINO, IPEX-LLM or DirectML. GPU
> acceleration means a Vulkan build of `llama-server` (ADR-005), which is not
> shipped yet; the bundled sidecar is CPU-only. See `DECISIONS.md`.

# docs/02-PHASE-2-HARDWARE.md
# Phase 2: Hardware Acceleration (OpenVINO & NPU)

## Objective
Replace pure CPU inference with Intel NPU/GPU acceleration using OpenVINO. Support Meteor Lake (NPU) and Arc/Integrated GPUs.

## Why OpenVINO?
- Native Intel hardware support (CPU, GPU, NPU)
- Optimized for GGUF/ONNX models
- Lower latency than llama.cpp CPU for same model size

## Deliverables
1. OpenVINO backend integration
2. Auto-detection of NPU vs GPU vs CPU
3. Fallback to llama.cpp if OpenVINO fails
4. Performance metrics dashboard

## Implementation

### Step 1: OpenVINO Setup
```bash
# In Python backend
pip install openvino
# Download OpenVINO Runtime for Windows
# Extract to ./openvino-windows/

### Step 2: NPU Detection
OpenVINO automatically detects Intel NPU (AI Boost) on Meteor Lake.

python


from openvino import Core

def init_openvino_npu():
    core = Core()
    # List devices
    devices = core.available_devices
    # NPU appears as 'NPU' or 'HETERO:NPU,CPU'
    return devices

### Step 3: Model Conversion (Optional)
For best NPU performance, convert GGUF → ONNX → OpenVINO IR.

bash


# Use optimum-intel or llama.cpp export
python convert_gguf_to_openvino.py --input model.gguf --output model.xml
If conversion is too complex, use llama.cpp with OpenVINO backend directly:

python


from llama_cpp import Llama
# Set backend via environment or custom build

### Step 4: Rust ↔ Python Bridge
Expose OpenVINO status to frontend:

rust


#[tauri::command]
fn get_inference_status() -> Result<String, String> {
    let status = python_backend::get_openvino_status();
    Ok(status)
}

### Step 5: Performance Dashboard
Frontend shows:

Current inference device (NPU/GPU/CPU)
Memory usage (RAM/VRAM/NPU)
Tokens/sec
Temperature (if applicable)

Hardware-Specific Tuning
| Hardware | Backend | Layers Offload | Quantization |
| --- | --- | --- | --- |
| Intel NPU (8.8GB) | OpenVINO | All layers | Q4_K_M |
| Intel Arc GPU | OpenVINO / SYCL | 80% | Q5_K_M |
| Integrated GPU | DirectML | 60% | Q4_K_M |
| CPU Only | llama.cpp | 0% | Q4_K_M |

# Testing
Test on Meteor Lake (NPU)
Test on Arc laptop (GPU)
Test on older Intel (CPU fallback)