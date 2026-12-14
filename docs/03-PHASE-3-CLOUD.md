> **Superseded — kept for history.** This document proposes seamless fallback on
> timeout or OOM, a Python client and a monthly budget. ADR-013 forbids automatic
> fallback: the user arms one request, chooses the scope, and sees the estimate
> first. What is built is a provider picker with a pre-send cost estimate, a
> recorded monthly spend and an opt-in monthly cap that refuses before sending
> (ADR-013, 3 Dec 2026). Model Hub is `assets/catalog.json` plus a
> verified downloader, not a storefront. See `DECISIONS.md` and `API-SPEC.md`.

# docs/03-PHASE-3-CLOUD.md
# Phase 3: Cloud Fallback & Model Hub

## Objective
Add seamless cloud fallback when local inference fails (OOM, timeout, unsupported model). Integrate OpenRouter for unified API access.

## Deliverables
1. OpenRouter API client
2. Auto-fallback logic
3. Model Hub integration (HuggingFace)
4. Cost tracking & limits

## OpenRouter Integration
OpenRouter provides unified access to GPT-4, Claude, Gemini, Llama, etc.
```python
# python_backend/cloud_fallback.py
import httpx
from typing import Optional

class OpenRouterClient:
    def __init__(self, api_key: str):
        self.client = httpx.AsyncClient(base_url="https://openrouter.ai/api/v1")
        self.api_key = api_key

    async def generate(self, prompt: str, model: str = "openai/gpt-4o-mini"):
        headers = {"Authorization": f"Bearer {self.api_key}", "Content-Type": "application/json"}
        payload = {
            "model": model,
            "messages": [{"role": "user", "content": prompt}],
            "max_tokens": 512
        }
        resp = await self.client.post("/chat/completions", json=payload, headers=headers)
        return resp.json()["choices"][0]["message"]["content"]

Fallback Logic
python


async def safe_generate(prompt: str, local_llm, cloud_client, timeout=15):
    try:
        # Try local first
        result = await asyncio.wait_for(local_llm.generate(prompt), timeout=timeout)
        return result
    except asyncio.TimeoutError:
        # Local too slow
        return await cloud_client.generate(prompt)
    except MemoryError:
        # OOM
        return await cloud_client.generate(prompt)
Model Hub (HuggingFace)
python


# python_backend/model_hub.py
from huggingface_hub import hf_hub_download

def download_model(model_id: str, dest: str):
    # Example: download llama3.2:1b-instruct-q4_k_m.gguf
    filename = f"{model_id.replace(':', '_')}.gguf"
    hf_hub_download(
        repo_id=f"bartowski/{model_id.replace(':', '/')}",
        filename=filename,
        local_dir=dest,
        resume_download=True
    )

Settings & Limits
User can set monthly budget (e.g., $5)
Track token usage in SQLite
Auto-disable cloud if budget exceeded
Privacy: user can delete chat history + API keys anytime

Security
API keys never logged
Encrypted at rest (SQLCipher)
Optional: proxy support for enterprise users