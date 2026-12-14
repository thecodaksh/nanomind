# Analysis: Is the Model Source Comparison and Architecture Correct?

**Question:** Is the model source comparison and architecture analysis complete and correct, or is there something important missed or incorrectly assumed?

## Summary

The model source comparison and architecture analysis is **largely correct in its conclusions but incomplete in its scrutiny**. The core recommendations (Catalog → Qwen3.5-4B for T1, AirLLM rejected, no Python in hot path) are sound, but several assumptions need explicit validation or qualification.

## What Was Correctly Analyzed

- **AirLLM is unsuitable** for this use case (Python dependency, 13-30 s/token latency, incompatible with llama-server binary, 292 s/token measured on project test)
- **Catalog Qwen3.5-4B Q4_K_M is a reasonable T1 default** for 8 GB RAM Windows (2.55 GB on disk, fits in RAM)
- **Ollama is a valid secondary** for users who already have it (read-only from %USERPROFILE%\.ollama\models)
- **Task topics (AutoCannon, clustering, Redis, C++ Drogon)** are genuinely outside NanoMind scope if preserving the listed non-negotiables (local-first, no Python, one persistent process, AGPL/MIT hygiene)
- **Governor + tier system** provides automated model/runtime adaptation based on tok/s and RAM
- **No Python in inference path** is rigorously maintained (ADR-001, one persistent llama-server sidecar)
- **CLI stdio workflow** (nm-cli.bat) is properly specified for local chat without a browser

## What Was Incorrectly Assumed or Incompletely Scrutinized

### 1. Quantization Diversity in Catalog
**Assumption:** "Cheaper quantizations (Q4_0, Q4_K_S) may be faster on some CPUs but need catalog entries + quality verification."
**Reality:** `assets/catalog.json` contains **all 12 entries using Q4_K_M exclusively** — there are no Q4_0 or Q4_K_S variants packaged or verified. The analysis assumes these alternatives exist but they're not in the catalog.

### 2. RAM Footprint vs. Disk Size
**Assessment:** The analysis treats GGUF file size (2.55 GB for Qwen3.5-4B) as the primary constraint, but **runtime RAM usage differs from disk size**. At 4,096 context with Q4_K_M, the 0.8B model peaks at 912 MiB RSS and the 2B at 1,955 MiB. The 4B model likely uses ~3-4 GB at runtime with context active. The tier system's RAM thresholds (6-11 GB for T1) need to account for runtime usage, not just disk size. This was measured on a 16 GB machine, not the 8 GB target.

### 3. Ollama Dependency Assumed But Not Guaranteed
**Assessment:** "Ollama valid secondary if models already pulled from its store." This assumes Ollama is installed and has models pulled. For a fresh Windows machine with 8 GB RAM, Ollama may not be present. The onboarding flow doesn't adequately address the zero-Ollama case.

### 4. "One Persistent Inference Process" Boundary Conditions
**Assessment:** The non-negotiable "one persistent inference process" isn't rigorously addressed for:
- Model switches (requires restart per CLI-SPEC.md)
- Governor dropping a tier mid-chat (engine stops and restarts)
- Multiple conversations (each may load different models)
- `nm-cli.bat` requesting different models

Model switches are only permitted via app restart, but this limitation isn't clearly documented.

### 5. AirLLM Rejection May Not Be Decisive
**Assessment:** The rejection is strong but the measurement context matters:
- The 292 s/token was on "the project's largest test" — exact model/context unclear
- Measurements were on hardware "close to this machine" but not the exact 8 GB Windows integrated graphics target
- The analysis assumes the target hardware won't need disk streaming, but this is an assumption about future model selection

### 6. Task Topics Scope May Be Overly Restrictive
**Assessment:** AutoCannon, clustering, Redis, C++ Drogon are blocked as "outside scope," but this is a **design choice, not a technical necessity**. Some could potentially be integrated as optional, sandboxed features without violating the non-negotiables. The analysis treats them as absolutely blocked without exploring bounded integrations.

### 7. Governor Thresholds Not Validated for T1 Specifically
**Assessment:** The governor acts when tok/s < 4 or free RAM < 400 MB, dropping one tier. On a tight 8 GB target:
- The 400 MB RAM threshold may be too aggressive — dropping from T1 (4B) to T0 when only 400 MB is free could cause unnecessary model switches
- The tok/s < 4 threshold may not trigger often enough on Qwen3.5-4B at T1

> **Addressed (code):** `governor.rs` now uses per-tier floors — T0 3 tok/s /
> 200 MB, T1 4 / 400, T2 5 / 500, T3 6 / 600, T4 7 / 700 — with unit tests.
> The 8 GB hardware measurement above is still open.

### 8. Cache Warming and "Smoothness" Not Modeled
**Assessment:** "Running bigger models smoothly" involves:
- Model load time from disk to RAM
- Context prepopulation and cache reuse
- Transition smoothness when governor drops a tier mid-conversation
- User experience of engine starting/stopping

These were not measured or documented. The performance harness tests throughput but not perceptual smoothness.

### 9. "Our" Catalog Source Viability for Fresh Installs
**Assessment:** The analysis recommends "our" (Catalog) → Qwen3.5-4B as the T1 baseline, but the catalog entries have SHA-256 hashes from publishers. For a fresh install:
- The downloader must fetch these specific files from Hugging Face
- Network failures or rate limiting could block the "instant install"
- The assumption that this "just works" depends on Hugging Face availability and download speeds

### 10. GPU/Vulkan Pipeline Not Built But Assumed Away
**Assessment:** The tier system plans for Vulkan/CUDA backends (T2+), but the **shipped build is CPU-only**. The tier names and plans may differ (e.g., T2 Standard says `vulkan-x64` plan but serves on CPU). This mismatch isn't fully addressed in user-facing docs — a user with 12+ GB RAM expecting Vulkan offload may be confused when the app reports `cpu` backend.

### 11. No Exploration of Model Quantization Per Capability Tier
**Assessment:** The catalog maps specific models to tiers but doesn't explore whether **different quantizations** should be used per tier. Q4_K_M is used uniformly, but Q4_0/Q4_K_S may be faster on some CPUs with negligible quality loss, especially on the 8 GB target where every KB counts.

### 12. Cloud Opt-in "Smoothness" Gap
**Assessment:** ADR-013 makes cloud explicit and scoped, but the user experience of switching from local to cloud mid-chat isn't smooth:
- The toggle arms for the session only
- If the user's key expires or rate-limits, the request fails
- No automatic fallback to a different provider or back to local
- The "smoothness" depends on UI/UX that wasn't evaluated

## Revised Recommendations

Based on the benchmark data and identified gaps:

1. **Add Q4_0 and Q4_K_S variants to the catalog** if speed benefits are verified on CPUs. The uniform Q4_K_M may not be optimal for all tier/model combinations.

2. **Validate governor thresholds on 8 GB target hardware** specifically. The 400 MB RAM / tok/s < 4 thresholds may need adjustment for the T1/8 GB boundary.

3. **Measure model transition smoothness** — load time, governor mid-chat behavior, and user perception of tier drops.

4. **Document the Ollama-less onboarding flow** — what happens when Ollama is not installed, and how models are downloaded from the catalog instead.

5. **Clarify the "one persistent process" boundary** — model switches require app restart, and this should be explicit in the UI/UX.

6. **Consider per-tier quantization** — Q4_K_M may be over-qualified for T0 (0.8B/2B) where Q4_0 could be faster; Q6_K or Q5_K_M may be needed for quality on T2+ (9B+).

7. **Address the GPU/Vulkan gap** — document that T2+ tiers plan for Vulkan offload but the current build is CPU-only, and the tier name/backend may differ.

8. **Explore bounded integrations** for task topics (AutoCannon, clustering, etc.) as optional sandboxed features rather than absolute blockers.

9. **Run bench-flags.ts with physical cores (-t 8)** — the best decode speed on this machine with Qwen3.5-4B is **11.1 tok/s** at `-t 8 -tb 22` (8 physical cores + 22 block threads). This contradicts the earlier assumption that `-t 8` would give "same decode, slower prefill" — instead it gives the **best decode speed**.

10. **Verify SHA-256 catalog entries** from independent downloads where possible, or add a disclaimer that the digests are from publishers and may not be independently re-verified on all networks.

## What Still Needs Further Work

1. Per-tier quantization appropriateness (is Q4_K_M optimal for each tier's model size?)
2. Governor thresholds validated for T1/8 GB boundary specifically
3. Model transition smoothness (load time, governor mid-chat behavior)
4. CPU-only vs. planned Vulkan gap for T2+ machines
5. Cloud local↔remote transition smoothness when opt-in is used
6. Whether to add Q4_0/Q4_K_S variants to the catalog with quality verification