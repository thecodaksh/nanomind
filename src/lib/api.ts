import { Channel, invoke } from "@tauri-apps/api/core";
import { splitFile } from "./fileNote";
import type {
  ApiKey,
  Attachment,
  ChatEvent,
  CloudPreset,
  CloudPrice,
  CloudStatus,
  Conversation,
  EngineStatus,
  GovernorNotice,
  Hardware,
  HfFile,
  HfRepo,
  HistoryHit,
  LocalCandidate,
  LocalModel,
  Message,
  ModelEntry,
  ModelProgress,
  ModelSettings,
  OllamaModel,
  PackStatus,
  Role,
  StoredMessage,
  StoreStatus,
  Telemetry,
  ToolAudit,
} from "./types";

/**
 * The UI can also run in a plain browser (`bun run dev:ui`) for design work.
 * Outside Tauri the bridge returns demo data and a canned reply, clearly marked
 * in the interface. Nothing here is used when running as the desktop app.
 */
export const isDesktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const DEMO_HARDWARE: Hardware = {
  cpu: "Intel(R) Core(TM) Ultra 7 155H (demo)",
  cores: 16,
  threads: 22,
  ram_gb: 15.5,
  gpu: "Intel(R) Graphics",
  npu: true,
  avx2: true,
  tier: 2,
  tier_name: "Standard",
  backend: "vulkan",
  summary: "Standard · 15.5 GB · Intel Graphics",
};

const DEMO_STATUS: EngineStatus = {
  running: true,
  ready: true,
  model: "qwen3.5-9b",
  tier: 2,
  backend: "vulkan",
  planned_backend: "vulkan",
  port: 47431,
  local_api: false,
  local_api_url: null,
  selected: "qwen3.5-9b",
  error: null,
  hold: "loaded",
};

const DEMO_REPLY =
  "Demo mode — no model is loaded. In the desktop app this answer comes from " +
  "llama-server on 127.0.0.1 and streams one token at a time. The hardware " +
  "panel above is sample data read from this browser session, not a probe of " +
  "your machine.";

export async function getHardware(): Promise<Hardware> {
  if (!isDesktop) return DEMO_HARDWARE;
  return invoke<Hardware>("get_hardware");
}

export async function getEngineStatus(): Promise<EngineStatus> {
  if (!isDesktop) return DEMO_STATUS;
  return invoke<EngineStatus>("engine_status");
}

const DEMO_TELEMETRY: Telemetry = {
  tok_per_s: 38.4,
  free_ram_mb: 6213,
  battery_percent: 74,
  on_ac: true,
  temp_c: 61.2,
};

/** Free memory, battery, temperature and the last measured decode speed. */
export async function systemSample(): Promise<Telemetry> {
  if (!isDesktop) return DEMO_TELEMETRY;
  return invoke<Telemetry>("system_sample");
}

export async function startEngine(): Promise<EngineStatus> {
  if (!isDesktop) {
    await sleep(700);
    return DEMO_STATUS;
  }
  return invoke<EngineStatus>("start_engine");
}

export async function stopEngine(): Promise<EngineStatus> {
  if (!isDesktop) {
    await sleep(150);
    return { ...DEMO_STATUS, running: false, ready: false, port: 0, hold: "off" };
  }
  return invoke<EngineStatus>("stop_engine");
}

export async function sendChat(
  messages: Message[],
  onEvent: (event: ChatEvent) => void,
): Promise<void> {
  if (!isDesktop) {
    const words = DEMO_REPLY.split(" ");
    for (const word of words) {
      await sleep(28);
      onEvent({ kind: "token", text: `${word} ` });
    }
    onEvent({ kind: "done", text: "" });
    return;
  }

  const channel = new Channel<ChatEvent>();
  channel.onmessage = onEvent;
  await invoke("chat", {
    request: { messages, max_tokens: 1024, temperature: 0.7 },
    onEvent: channel,
  });
}

// --- models --------------------------------------------------------------

export async function modelCatalog(): Promise<ModelEntry[]> {
  if (!isDesktop) return demoModels.map((entry) => ({ ...entry }));
  return invoke<ModelEntry[]>("model_catalog");
}

/**
 * Models Ollama already downloaded. Read-only: NanoMind loads the blob where it
 * is, so Ollama stays the owner of the file and nothing is copied.
 */
export async function ollamaModels(): Promise<OllamaModel[]> {
  if (!isDesktop) return DEMO_OLLAMA.map((entry) => ({ ...entry }));
  return invoke<OllamaModel[]>("ollama_models");
}

/** Delete a downloaded model from this machine. Refused while it is loaded. */
export async function deleteModel(id: string): Promise<void> {
  if (!isDesktop) {
    demoModels = demoModels.map((item) =>
      item.id === id ? { ...item, installed: false, installed_gb: null } : item,
    );
    return;
  }
  await invoke("delete_model", { modelId: id });
}

let demoSettings: ModelSettings = {
  default_model: null,
  auto_load: false,
  run_in_background: false,
  autostart: false,
};

export async function getModelSettings(): Promise<ModelSettings> {
  if (!isDesktop) return { ...demoSettings };
  return invoke<ModelSettings>("model_settings_cmd");
}

/** `null` clears the default; the engine then picks the best installed model. */
export async function setDefaultModel(id: string | null): Promise<ModelSettings> {
  if (!isDesktop) {
    demoSettings = { ...demoSettings, default_model: id };
    return { ...demoSettings };
  }
  return invoke<ModelSettings>("set_default_model", { modelId: id });
}

export async function setAutoLoad(on: boolean): Promise<ModelSettings> {
  if (!isDesktop) {
    demoSettings = { ...demoSettings, auto_load: on };
    return { ...demoSettings };
  }
  return invoke<ModelSettings>("set_auto_load", { on });
}

/**
 * Keep running in the tray. While it is on, closing the window hides it and the
 * engine stays loaded, so the Local API and MCP clients keep working.
 */
export async function setRunInBackground(on: boolean): Promise<ModelSettings> {
  if (!isDesktop) {
    demoSettings = { ...demoSettings, run_in_background: on };
    return { ...demoSettings };
  }
  return invoke<ModelSettings>("set_run_in_background", { on });
}

/**
 * Start with Windows. The backend writes the per-user Run key and launches the
 * app with `--hidden`, so a sign-in puts NanoMind in the tray, not on screen.
 */
export async function setAutostart(on: boolean): Promise<ModelSettings> {
  if (!isDesktop) {
    demoSettings = { ...demoSettings, autostart: on };
    return { ...demoSettings };
  }
  return invoke<ModelSettings>("set_autostart", { on });
}

/** True once the first-run screen has been completed. */
export async function onboardingDone(): Promise<boolean> {
  if (!isDesktop) return true;
  return invoke<boolean>("onboarding_done");
}

export async function completeOnboarding(): Promise<void> {
  if (!isDesktop) return;
  await invoke("complete_onboarding");
}

export async function governorStatus(): Promise<GovernorNotice | null> {
  if (!isDesktop) return null;
  return invoke<GovernorNotice | null>("governor_status");
}

export async function dismissGovernor(): Promise<void> {
  if (!isDesktop) return;
  await invoke("dismiss_governor");
}

/** A newer GitHub release, or `null` when this build is current or the list could not be read. */
export type UpdateNotice = {
  version: string;
  url: string;
  notes: string;
};

export async function checkUpdate(): Promise<UpdateNotice | null> {
  if (!isDesktop) return null;
  return invoke<UpdateNotice | null>("check_update");
}

/** Opens a NanoMind release page. The desktop app refuses any other address. */
export async function openRelease(url: string): Promise<void> {
  if (!isDesktop) return;
  await invoke("open_release", { url });
}

// --- cloud (OpenRouter, opt-in per request) -------------------------------

const DEMO_PRESETS: CloudPreset[] = [
  {
    id: "openrouter",
    label: "OpenRouter",
    base_url: "https://openrouter.ai/api/v1",
    model: "openai/gpt-4o-mini",
  },
  { id: "coarena", label: "Coarena", base_url: "https://coarena.ai/api/v1", model: "" },
  {
    id: "tokenharbor",
    label: "Token Harbor",
    base_url: "https://tokenharbor.ai/v1",
    model: "",
  },
];

let demoProvider = "openrouter";
let demoModel = "openai/gpt-4o-mini";
let demoBaseUrl = "";
let demoCloudConfigured = false;
let demoToolRoots: string[] = [];
let demoBudget = 0;
const demoSpent = 0;
const demoTokens = 0;
const DEMO_PRICE: CloudPrice = {
  model: "openai/gpt-4o-mini",
  prompt: 0.00000015,
  completion: 0.0000006,
};

function demoCloudStatus(): CloudStatus {
  const preset = DEMO_PRESETS.find((item) => item.id === demoProvider);
  return {
    configured: demoCloudConfigured,
    provider: demoProvider,
    label: preset?.label ?? "Custom",
    base_url: preset?.base_url ?? demoBaseUrl,
    model: demoModel,
    pricing: demoProvider === "openrouter",
    custom: demoProvider === "custom",
    presets: DEMO_PRESETS,
    budget: demoBudget,
    spent: demoSpent,
    tokens: demoTokens,
  };
}

export async function getCloudStatus(): Promise<CloudStatus> {
  if (!isDesktop) return demoCloudStatus();
  return invoke<CloudStatus>("cloud_status");
}

/** Choose a preset or a custom OpenAI-compatible endpoint. */
export async function setCloudProvider(
  providerId: string,
  baseUrl?: string,
  model?: string,
): Promise<CloudStatus> {
  if (!isDesktop) {
    demoProvider = providerId;
    demoBaseUrl = baseUrl ?? "";
    demoModel = model ?? DEMO_PRESETS.find((item) => item.id === providerId)?.model ?? "";
    return demoCloudStatus();
  }
  return invoke<CloudStatus>("cloud_set_provider", {
    providerId,
    baseUrl: baseUrl ?? null,
    model: model ?? null,
  });
}

/** Saves the key in Windows Credential Manager; it is never returned to the UI. */
export async function setCloudKey(apiKey: string): Promise<CloudStatus> {
  if (!isDesktop) {
    demoCloudConfigured = true;
    return demoCloudStatus();
  }
  return invoke<CloudStatus>("cloud_set_key", { apiKey });
}

export async function clearCloudKey(): Promise<CloudStatus> {
  if (!isDesktop) {
    demoCloudConfigured = false;
    return demoCloudStatus();
  }
  return invoke<CloudStatus>("cloud_clear_key");
}

/**
 * Reads a file the user dropped, once. Text only, and capped in Rust by the
 * machine's own limit; the returned text is what the next message carries.
 */
export async function readAttachment(path: string): Promise<Attachment> {
  if (!isDesktop) throw new Error("Dropping a file needs the desktop app.");
  return invoke<Attachment>("read_attachment", { path });
}

/**
 * Opens the native file picker and reads the chosen text file. `null` means
 * the user cancelled; the same cap and text-only rules apply as for a drop.
 */
export async function pickAttachment(): Promise<Attachment | null> {
  if (!isDesktop) return null;
  return invoke<Attachment | null>("pick_attachment");
}

/**
 * Bytes one attachment may have on this machine: half the served context
 * window, never above 32 KiB and lower on a machine with little RAM.
 */
export async function getAttachmentLimit(): Promise<number> {
  if (!isDesktop) return 32 * 1024;
  return invoke<number>("attachment_limit");
}

/** Folders the local model may read. Empty means it gets no file tools. */
export async function getToolRoots(): Promise<string[]> {
  if (!isDesktop) return demoToolRoots;
  return invoke<string[]>("tool_roots");
}

export async function addToolRoot(path: string): Promise<string[]> {
  if (!isDesktop) {
    if (!demoToolRoots.includes(path)) demoToolRoots = [...demoToolRoots, path];
    return demoToolRoots;
  }
  return invoke<string[]>("tool_add_root", { path });
}

export async function removeToolRoot(path: string): Promise<string[]> {
  if (!isDesktop) {
    demoToolRoots = demoToolRoots.filter((root) => root !== path);
    return demoToolRoots;
  }
  return invoke<string[]>("tool_remove_root", { path });
}

/**
 * Answer a `write_file` approval request from the chat. The waiting round is
 * released either way; a deny is told to the model as a refusal.
 */
export async function respondToolApproval(id: number, allow: boolean): Promise<void> {
  if (!isDesktop) return;
  await invoke("tool_approve", { id, allow });
}

/** Newest first. Requests only; the backend never records file contents. */
export async function getToolAudit(limit = 20): Promise<ToolAudit[]> {
  if (!isDesktop) return [];
  return invoke<ToolAudit[]>("tool_audit", { limit });
}

/**
 * Monthly cloud cap in US dollars; `0` turns it off. The backend refuses the
 * next request once recorded spend reaches the cap, before it is sent.
 */
export async function setCloudBudget(budget: number): Promise<CloudStatus> {
  if (!isDesktop) {
    demoBudget = budget;
    return demoCloudStatus();
  }
  return invoke<CloudStatus>("cloud_set_budget", { budget });
}

/**
 * Prices for the selected model, or `null` when the provider publishes none.
 * Cached for the session by the backend.
 */
export async function getCloudPrice(): Promise<CloudPrice | null> {
  if (!isDesktop) return demoProvider === "openrouter" ? DEMO_PRICE : null;
  return invoke<CloudPrice | null>("cloud_price");
}

export async function sendCloud(
  request: { messages: Message[]; max_tokens: number },
  onEvent: (event: ChatEvent) => void,
): Promise<void> {
  if (!isDesktop) {
    const reply =
      "Demo cloud reply — no request left this machine. In the desktop app this " +
      "streams from OpenRouter with your own key.";
    for (const word of reply.split(" ")) {
      await sleep(30);
      onEvent({ kind: "token", text: `${word} ` });
    }
    onEvent({ kind: "done", text: "" });
    return;
  }

  const channel = new Channel<ChatEvent>();
  channel.onmessage = onEvent;
  await invoke("cloud_chat", {
    request: { ...request, temperature: 0.7 },
    onEvent: channel,
  });
}

/**
 * End the reply that is streaming. Rust stops reading the provider stream at the
 * next chunk; the engine keeps running, so the next send needs no reload.
 */
export async function stopChat(): Promise<void> {
  if (!isDesktop) return;
  await invoke("stop_chat");
}

export async function selectModel(id: string): Promise<EngineStatus> {
  if (!isDesktop) return { ...DEMO_STATUS, selected: id };
  return invoke<EngineStatus>("select_model", { modelId: id });
}

/**
 * Opt-in local API: the engine listens on a stable loopback port so other
 * programs can use it as an OpenAI-compatible endpoint. Refused while running.
 */
/** Demo list for the browser-only UI; the desktop app reads Credential Manager. */
let DEMO_KEYS: ApiKey[] = [
  {
    id: "demo-cursor",
    name: "Cursor",
    key: `nm_${"7194a0b2".repeat(6)}`,
    created_at: 1_765_000_000,
  },
];

/** Local API keys, newest last. Creation needs a stopped engine. */
export async function getApiKeys(): Promise<ApiKey[]> {
  if (!isDesktop) return DEMO_KEYS;
  return invoke<ApiKey[]>("list_api_keys");
}

export async function createApiKey(name: string): Promise<ApiKey[]> {
  if (!isDesktop) {
    DEMO_KEYS = [
      ...DEMO_KEYS,
      {
        id: `demo-${DEMO_KEYS.length + 1}`,
        name,
        key: `nm_${"0123456789abcdef".repeat(3)}`,
        created_at: Math.floor(Date.now() / 1000),
      },
    ];
    return DEMO_KEYS;
  }
  return invoke<ApiKey[]>("create_api_key", { name });
}

export async function deleteApiKey(id: string): Promise<ApiKey[]> {
  if (!isDesktop) {
    DEMO_KEYS = DEMO_KEYS.filter((key) => key.id !== id);
    return DEMO_KEYS;
  }
  return invoke<ApiKey[]>("delete_api_key", { id });
}

const DEMO_PACKS: PackStatus[] = [
  {
    id: "vulkan",
    label: "Vulkan",
    installed: false,
    active: false,
    bytes: 0,
    tag: "b13409",
  },
  { id: "cuda", label: "CUDA", installed: false, active: false, bytes: 0, tag: "b13409" },
];

let demoPacks: PackStatus[] = DEMO_PACKS;

export async function getPackStatus(): Promise<PackStatus[]> {
  if (!isDesktop) return demoPacks;
  return invoke<PackStatus[]>("pack_status");
}

/** Download a pinned pack; Rust checks each archive's SHA-256 before use. */
export async function installPack(
  pack: string,
  onEvent: (event: ModelProgress) => void,
): Promise<PackStatus[]> {
  if (!isDesktop) {
    const current = demoPacks.find((entry) => entry.id === pack);
    if (!current) throw new Error(`unknown engine pack ${pack}`);
    const total = pack === "cuda" ? 781_546_106 : 30_858_482;
    onEvent({
      kind: "start",
      done: 0,
      total,
      text: `Downloading the ${current.label} pack`,
    });
    for (let step = 1; step <= 10; step += 1) {
      await sleep(30);
      onEvent({
        kind: "progress",
        done: (total * step) / 10,
        total,
        text: "Downloading",
      });
    }
    demoPacks = demoPacks.map((entry) =>
      entry.id === pack ? { ...entry, installed: true, bytes: total } : entry,
    );
    onEvent({ kind: "done", done: total, total, text: "verified" });
    return demoPacks;
  }
  const channel = new Channel<ModelProgress>();
  channel.onmessage = onEvent;
  return invoke<PackStatus[]>("install_pack", { pack, onEvent: channel });
}

/** Choose `cpu` or one downloaded pack; takes effect at the next start. */
export async function setEnginePack(pack: string): Promise<PackStatus[]> {
  if (!isDesktop) {
    demoPacks = demoPacks.map((entry) => ({
      ...entry,
      active: pack === entry.id && entry.installed,
    }));
    return demoPacks;
  }
  return invoke<PackStatus[]>("set_engine_pack", { pack });
}

export async function setLocalApi(on: boolean): Promise<EngineStatus> {
  if (!isDesktop) {
    return {
      ...DEMO_STATUS,
      local_api: on,
      local_api_url: on ? "http://127.0.0.1:11435/v1" : null,
    };
  }
  return invoke<EngineStatus>("set_local_api", { on });
}

/**
 * Download one catalog model. The Rust side refuses entries without a verified
 * SHA-256, resumes `.part` files and deletes anything that fails the digest; the
 * channel only reports what actually happened.
 */
export async function downloadModel(
  id: string,
  onEvent: (event: ModelProgress) => void,
): Promise<string> {
  if (!isDesktop) {
    const entry = demoModels.find((item) => item.id === id);
    const total = (entry?.size_gb ?? 1) * 1_073_741_824;
    onEvent({ kind: "start", done: 0, total, text: "starting" });
    for (let step = 1; step <= 20; step += 1) {
      await sleep(60);
      onEvent({ kind: "progress", done: (total * step) / 20, total, text: "" });
    }
    demoModels = demoModels.map((item) =>
      item.id === id ? { ...item, installed: true, installed_gb: item.size_gb } : item,
    );
    onEvent({ kind: "done", done: total, total, text: "verified" });
    return `${id} (demo)`;
  }

  const channel = new Channel<ModelProgress>();
  channel.onmessage = onEvent;
  return invoke<string>("download_model", { modelId: id, onEvent: channel });
}

// --- hugging face search + local files ------------------------------------

/** Progress is keyed by repo and file, so two downloads can run label apart. */
export function hfKey(file: { repo: string; path: string }): string {
  return `hf:${file.repo}:${file.path}`;
}

const DEMO_HF: HfRepo[] = [
  {
    id: "unsloth/Qwen3.5-4B-GGUF",
    downloads: 1_732_934,
    likes: 612,
    updated: "2026-03-02",
  },
  {
    id: "unsloth/Qwen3.5-9B-GGUF",
    downloads: 940_211,
    likes: 318,
    updated: "2026-02-24",
  },
  {
    id: "unsloth/Phi-4-mini-instruct-GGUF",
    downloads: 611_004,
    likes: 205,
    updated: "2026-01-19",
  },
  {
    id: "unsloth/gemma-4-E4B-it-GGUF",
    downloads: 402_771,
    likes: 122,
    updated: "2026-02-02",
  },
];

const DEMO_HF_FILES: HfFile[] = [
  {
    repo: "unsloth/Qwen3.5-4B-GGUF",
    path: "Qwen3.5-4B-IQ4_XS.gguf",
    name: "Qwen3.5-4B-IQ4_XS.gguf",
    size_bytes: 2_477_053_088,
    sha256: "1".repeat(64),
    quant: "IQ4_XS",
  },
  {
    repo: "unsloth/Qwen3.5-4B-GGUF",
    path: "Qwen3.5-4B-Q4_K_M.gguf",
    name: "Qwen3.5-4B-Q4_K_M.gguf",
    size_bytes: 2_739_767_904,
    sha256: "2".repeat(64),
    quant: "Q4_K_M",
  },
  {
    repo: "unsloth/Qwen3.5-4B-GGUF",
    path: "Qwen3.5-4B-Q8_0.gguf",
    name: "Qwen3.5-4B-Q8_0.gguf",
    size_bytes: 4_311_000_000,
    sha256: "3".repeat(64),
    quant: "Q8_0",
  },
];

/** GGUF repos by download count, or the ones matching `query`. */
export async function hfSearch(query: string): Promise<HfRepo[]> {
  if (!isDesktop) {
    const needle = query.trim().toLowerCase();
    await sleep(180);
    return DEMO_HF.filter((repo) => !needle || repo.id.toLowerCase().includes(needle));
  }
  return invoke<HfRepo[]>("hf_search", { query });
}

/** Files in one repo. Only called when the user opens that repo. */
export async function hfFiles(repo: string): Promise<HfFile[]> {
  if (!isDesktop) {
    await sleep(150);
    return DEMO_HF_FILES.filter((file) => file.repo === repo);
  }
  return invoke<HfFile[]>("hf_files", { repo });
}

/** Download one file; the backend verifies its SHA-256 before it is usable. */
export async function hfDownload(
  file: HfFile,
  onEvent: (event: ModelProgress) => void,
): Promise<LocalModel> {
  if (!isDesktop) {
    onEvent({ kind: "start", done: 0, total: file.size_bytes, text: "starting" });
    for (let step = 1; step <= 20; step += 1) {
      await sleep(50);
      onEvent({
        kind: "progress",
        done: (file.size_bytes * step) / 20,
        total: file.size_bytes,
        text: "",
      });
    }
    const entry: LocalModel = {
      id: `local:${file.name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-demo`,
      name: file.name.replace(/\.gguf$/i, ""),
      path: `browser demo\\${file.name}`,
      size_bytes: file.size_bytes,
      sha256: file.sha256,
      repo: file.repo,
      added_at: Math.floor(Date.now() / 1000),
    };
    demoLocals = [entry, ...demoLocals.filter((item) => item.path !== entry.path)];
    onEvent({
      kind: "done",
      done: file.size_bytes,
      total: file.size_bytes,
      text: "verified",
    });
    return entry;
  }

  const channel = new Channel<ModelProgress>();
  channel.onmessage = onEvent;
  return invoke<LocalModel>("hf_download", {
    repo: file.repo,
    path: file.path,
    sha256: file.sha256,
    onEvent: channel,
  });
}

/** GGUFs added by hand, newest write wins; never copied or moved. */
export async function localModels(): Promise<LocalModel[]> {
  if (!isDesktop) return demoLocals.map((entry) => ({ ...entry }));
  return invoke<LocalModel[]>("local_models");
}

/** Register one GGUF from this machine; the file is hashed before it is listed. */
export async function addLocalModel(path: string): Promise<LocalModel> {
  if (!isDesktop) {
    const name = (path.split(/[\\/]/).pop() ?? "model.gguf").replace(/\.gguf$/i, "");
    const entry: LocalModel = {
      id: `local:${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-demo`,
      name,
      path,
      size_bytes: 2_550_000_000,
      sha256: "d".repeat(64),
      repo: "",
      added_at: Math.floor(Date.now() / 1000),
    };
    demoLocals = [entry, ...demoLocals.filter((item) => item.path !== path)];
    return entry;
  }
  return invoke<LocalModel>("add_local_model", { path });
}

/** GGUF files in a folder (default: Downloads) that can be added. */
export async function scanLocalModels(dir?: string): Promise<LocalCandidate[]> {
  if (!isDesktop) {
    return [
      {
        path: "C:\\Users\\you\\Downloads\\Qwen3.5-2B-Q4_K_M.gguf",
        name: "Qwen3.5-2B-Q4_K_M",
        size_bytes: 1_280_000_000,
        registered: false,
      },
      {
        path: "C:\\Users\\you\\Downloads\\Llama-3.2-3B-Q4_K_M.gguf",
        name: "Llama-3.2-3B-Q4_K_M",
        size_bytes: 2_020_000_000,
        registered: true,
      },
    ];
  }
  return invoke<LocalCandidate[]>("scan_local_models", { dir: dir ?? null });
}

/** Forget a local model; the user's file is left untouched. */
export async function removeLocalModel(id: string): Promise<void> {
  if (!isDesktop) {
    demoLocals = demoLocals.filter((entry) => entry.id !== id);
    return;
  }
  await invoke("remove_local_model", { id });
}

let demoLocals: LocalModel[] = [
  {
    id: "local:llama-3-2-3b-q4-k-m-demo",
    name: "Llama-3.2-3B-Q4_K_M",
    path: "C:\\Users\\you\\Downloads\\Llama-3.2-3B-Q4_K_M.gguf",
    size_bytes: 2_020_000_000,
    sha256: "a".repeat(64),
    repo: "",
    added_at: 0,
  },
];

let demoModels: ModelEntry[] = [
  {
    tier: 0,
    tier_name: "Rescue",
    ctx: 2048,
    gpu_layers: 0,
    slots: 1,
    id: "qwen3.5-0.8b",
    params: "0.8B",
    quant: "Q4_K_M",
    file: "Qwen3.5-0.8B-Q4_K_M.gguf",
    size_gb: 0.5,
    repo: "unsloth/Qwen3.5-0.8B-GGUF",
    verified: true,
    installed: true,
    installed_gb: 0.5,
    caps: ["chat", "think"],
    recommended: true,
  },
  {
    tier: 2,
    tier_name: "Standard",
    ctx: 8192,
    gpu_layers: 20,
    slots: 1,
    id: "qwen3.5-9b",
    params: "9B",
    quant: "Q4_K_M",
    file: "Qwen3.5-9B-Q4_K_M.gguf",
    size_gb: 5.29,
    repo: "unsloth/Qwen3.5-9B-GGUF",
    verified: true,
    installed: false,
    installed_gb: null,
    caps: ["chat", "think", "code"],
    recommended: true,
  },
  {
    tier: 2,
    tier_name: "Standard",
    ctx: 8192,
    gpu_layers: 20,
    slots: 1,
    id: "gemma-4-e4b",
    params: "4.5B eff",
    quant: "Q4_K_M",
    file: "gemma-4-E4B-it-Q4_K_M.gguf",
    size_gb: 4.64,
    repo: "unsloth/gemma-4-E4B-it-GGUF",
    verified: true,
    installed: false,
    installed_gb: null,
    caps: ["chat"],
    recommended: false,
  },
];

/** Mirrors `ollama list` on this machine for the browser demo. */
const DEMO_OLLAMA: OllamaModel[] = [
  { id: "ollama:llama3.2:1b", name: "llama3.2:1b", size_gb: 1.23, modified: 0 },
  { id: "ollama:qwen2.5:0.5b", name: "qwen2.5:0.5b", size_gb: 0.37, modified: 0 },
  {
    id: "ollama:ledgxprt-core-engine:latest",
    name: "ledgxprt-core-engine:latest",
    size_gb: 1.77,
    modified: 0,
  },
];

// --- history -------------------------------------------------------------

export async function getStoreStatus(): Promise<StoreStatus> {
  if (!isDesktop) {
    return {
      path: "browser demo (no database)",
      scheme: "not persisted",
      conversations: demoConversations.length,
      messages: [...demoMessages.values()].reduce(
        (total, list) => total + list.length,
        0,
      ),
    };
  }
  return invoke<StoreStatus>("store_status");
}

export async function listConversations(): Promise<Conversation[]> {
  if (!isDesktop) return [...demoConversations];
  return invoke<Conversation[]>("list_conversations");
}

/** Substring search over titles and message bodies; one hit per chat. */
export async function searchHistory(query: string, limit = 20): Promise<HistoryHit[]> {
  const needle = query.trim().toLowerCase();
  if (needle.length < 2) return [];

  if (!isDesktop) {
    const hits: HistoryHit[] = [];
    for (const conversation of demoConversations) {
      const messages = [...(demoMessages.get(conversation.id) ?? [])].reverse();
      const match = messages.find((message) =>
        message.content.toLowerCase().includes(needle),
      );
      if (match) {
        hits.push({
          conversation_id: conversation.id,
          title: conversation.title,
          updated_at: conversation.updated_at,
          role: match.role,
          snippet: demoSnippet(match.content, needle),
        });
      } else if (conversation.title.toLowerCase().includes(needle)) {
        hits.push({
          conversation_id: conversation.id,
          title: conversation.title,
          updated_at: conversation.updated_at,
          role: null,
          snippet: null,
        });
      }
      if (hits.length >= limit) break;
    }
    return hits;
  }
  return invoke<HistoryHit[]>("search_history", { query, limit });
}

export async function createConversation(title = "New chat"): Promise<Conversation> {
  if (!isDesktop) {
    const conversation: Conversation = {
      id: demoNextId(),
      title,
      updated_at: Math.floor(Date.now() / 1000),
      messages: 0,
    };
    demoConversations = [conversation, ...demoConversations];
    return conversation;
  }
  return invoke<Conversation>("create_conversation", { title });
}

export async function renameConversation(id: number, title: string): Promise<void> {
  if (!isDesktop) {
    demoConversations = demoConversations.map((item) =>
      item.id === id ? { ...item, title } : item,
    );
    return;
  }
  await invoke("rename_conversation", { id, title });
}

export async function deleteConversation(id: number): Promise<void> {
  if (!isDesktop) {
    demoConversations = demoConversations.filter((item) => item.id !== id);
    demoMessages.delete(id);
    return;
  }
  await invoke("delete_conversation", { id });
}

export async function conversationMessages(id: number): Promise<StoredMessage[]> {
  if (!isDesktop) return demoMessages.get(id) ?? [];
  return invoke<StoredMessage[]>("conversation_messages", { id });
}

export async function appendMessage(
  conversationId: number,
  role: Role,
  content: string,
): Promise<StoredMessage> {
  if (!isDesktop) {
    const list = demoMessages.get(conversationId) ?? [];
    const at = Math.floor(Date.now() / 1000);
    const message: StoredMessage = {
      id: list.length + 1,
      conversation_id: conversationId,
      role,
      content,
      created_at: at,
    };
    const next = [...list, message];
    demoMessages.set(conversationId, next);
    // The same rules as the Rust store, so the demo sidebar does not keep a
    // "New chat · 0 msgs" entry after the first reply: the first user line
    // names an untitled chat and every message moves it to the top.
    demoConversations = demoConversations
      .map((item) =>
        item.id === conversationId
          ? {
              ...item,
              title:
                role === "user" && item.title === "New chat"
                  ? demoExcerpt(content)
                  : item.title,
              updated_at: at,
              messages: next.length,
            }
          : item,
      )
      .sort((a, b) => b.updated_at - a.updated_at || b.id - a.id);
    return message;
  }
  return invoke<StoredMessage>("append_message", { conversationId, role, content });
}

/** Drop stored messages after the first `keep`; used by regenerate and edit. */
export async function truncateMessages(
  conversationId: number,
  keep: number,
): Promise<void> {
  if (!isDesktop) {
    const list = demoMessages.get(conversationId) ?? [];
    const kept = list.slice(0, Math.max(0, keep));
    demoMessages.set(conversationId, kept);
    demoConversations = demoConversations.map((item) =>
      item.id === conversationId ? { ...item, messages: kept.length } : item,
    );
    return;
  }
  await invoke("truncate_messages", { conversationId, keep });
}

/** Rewrite one stored message. Removing a file card uses this so the text leaves the database. */
export async function replaceMessage(id: number, content: string): Promise<void> {
  if (!isDesktop) {
    for (const list of demoMessages.values()) {
      const message = list.find((item) => item.id === id);
      if (message) message.content = content;
    }
    return;
  }
  await invoke("replace_message", { id, content });
}

export async function exportConversation(id: number): Promise<string> {
  if (!isDesktop) {
    const conversation = demoConversations.find((item) => item.id === id);
    const lines = (demoMessages.get(id) ?? []).map(
      (message) => `**${message.role}**\n\n${message.content}`,
    );
    return `# ${conversation?.title ?? "Chat"}\n\n${lines.join("\n\n")}\n`;
  }
  return invoke<string>("export_conversation", { id });
}

/** Save Markdown through the browser download path; works in the Tauri webview. */
export function saveMarkdown(name: string, markdown: string): void {
  const blob = new Blob([markdown], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  URL.revokeObjectURL(url);
}

let demoId = 0;
function demoNextId(): number {
  demoId += 1;
  return demoId;
}

/** Mirrors the backend's snippet: 30 characters before the match, 40 after. */
function demoSnippet(content: string, needle: string): string {
  const at = content.toLowerCase().indexOf(needle);
  const before = [...content.slice(0, at)].length;
  const start = Math.max(0, before - 30);
  const end = before + [...needle].length + 40;
  const chars = [...content];
  const text = chars.slice(start, end).join("").split(/\s+/).join(" ");
  return `${start > 0 ? "…" : ""}${text}${end < chars.length ? "…" : ""}`;
}

/** Mirrors the backend's excerpt: first line, 48 characters, ellipsised. */
function demoExcerpt(content: string): string {
  const shown = splitFile(content);
  const source = shown.note || shown.file?.name || content;
  const line = (source.split("\n")[0] ?? "").trim();
  const title = [...line].slice(0, 48).join("");
  if ([...line].length > 48) return `${title}…`;
  return title === "" ? "New chat" : title;
}

let demoConversations: Conversation[] = [];
const demoMessages = new Map<number, StoredMessage[]>();

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
