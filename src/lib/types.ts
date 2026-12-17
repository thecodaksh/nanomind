export type Hardware = {
  cpu: string;
  cores: number;
  threads: number;
  ram_gb: number;
  gpu: string | null;
  npu: boolean;
  avx2: boolean;
  tier: number;
  tier_name: string;
  backend: string;
  summary: string;
};

export type EngineStatus = {
  running: boolean;
  ready: boolean;
  model: string;
  tier: number;
  /** What is actually serving, probed from the sidecar's device list. */
  backend: string;
  /** What the tier plan asks for; a mismatch means offload was not available. */
  planned_backend: string;
  port: number;
  /** The engine is on the stable port so other programs can use it. */
  local_api: boolean;
  /** OpenAI-compatible base URL for clients, when `local_api` is on. */
  local_api_url: string | null;
  selected: string | null;
  /** Why the engine stopped or failed to start, if it did. */
  error: string | null;
  /** `loaded`, `idle`, `cooling`, or `off`. */
  hold: "loaded" | "idle" | "cooling" | "off";
};

/** An optional acceleration pack (ADR-005). */
export type PackStatus = {
  /** `vulkan` or `cuda`. */
  id: string;
  /** Display name: `Vulkan` or `CUDA`. */
  label: string;
  /** The pack is in app data and its server binary is present. */
  installed: boolean;
  /** Turned on; the next engine start uses it. */
  active: boolean;
  /** Bytes on disk; 0 when not installed. */
  bytes: number;
  /** Pinned llama.cpp release tag. */
  tag: string;
};

/** A Local API key; the value is sent as a Bearer token by client programs. */
export type ApiKey = {
  id: string;
  name: string;
  /** Empty when Credential Manager no longer has it. */
  key: string;
  /** Unix seconds, when the key was created. */
  created_at: number;
};

export type ChatEvent = {
  /**
   * `reasoning` is the model thinking out loud; `token` is the answer;
   * `trimmed` says older turns were dropped to fit the context window;
   * `approval` asks the user to allow a file write.
   */
  kind: "token" | "reasoning" | "trimmed" | "done" | "error" | "tool" | "approval";
  text: string;
  /** Set on `approval`: pass it to `respondToolApproval`. */
  id?: number;
};

/** One agent tool call, as recorded for the audit list. */
export type ToolAudit = {
  at: number;
  tool: string;
  detail: string;
  ok: boolean;
};

export type Role = "user" | "assistant" | "system";

export type Message = {
  role: Role;
  content: string;
};

export type Conversation = {
  id: number;
  title: string;
  updated_at: number;
  messages: number;
};

/** A conversation that matched a history search. */
export type HistoryHit = {
  conversation_id: number;
  title: string;
  updated_at: number;
  /** Set when a message matched: the message's role and a snippet around it. */
  role: Role | null;
  snippet: string | null;
};

export type StoredMessage = {
  id: number;
  conversation_id: number;
  role: Role;
  content: string;
  created_at: number;
};

export type StoreStatus = {
  path: string;
  scheme: string;
  conversations: number;
  messages: number;
};

export type ModelEntry = {
  tier: number;
  tier_name: string;
  /** Tier plan the engine uses for every model in this tier. */
  ctx: number;
  gpu_layers: number;
  slots: number;
  id: string;
  params: string;
  quant: string;
  file: string;
  size_gb: number;
  repo: string;
  verified: boolean;
  installed: boolean;
  installed_gb: number | null;
  /** What the model is for: `chat`, `think`, `code`, `vision`, `tools`. */
  caps: string[];
  /** NanoMind's suggested pick for this tier. */
  recommended: boolean;
};

/**
 * A file dropped onto the window. Its text travels with the next message, so
 * it is the one place a file leaves the machine without a folder allowlist.
 */
export type Attachment = {
  name: string;
  bytes: number;
  text: string;
};

/** Startup preferences, stored beside the encrypted history. */
export type ModelSettings = {
  default_model: string | null;
  auto_load: boolean;
  run_in_background: boolean;
  autostart: boolean;
};

export type ModelProgress = {
  /** `start`, `progress`, `done` — download phases from the Rust side. */
  kind: string;
  done: number;
  total: number;
  text: string;
};

/** A live reading of the machine, used by the header menu and This machine. */
export type Telemetry = {
  /** Measured on the last reply; `null` until one is streamed. */
  tok_per_s: number | null;
  free_ram_mb: number | null;
  battery_percent: number | null;
  on_ac: boolean;
  temp_c: number | null;
};

/** A cloud provider NanoMind ships a preset for. */
export type CloudPreset = {
  id: string;
  label: string;
  base_url: string;
  /** Suggested model id; empty when the provider's ids are not guessed. */
  model: string;
};

/**
 * The selected cloud provider; the key itself never crosses the IPC boundary.
 * Any OpenAI-compatible endpoint works — a preset or `custom`.
 */
export type CloudStatus = {
  configured: boolean;
  provider: string;
  label: string;
  base_url: string;
  model: string;
  /** This provider publishes a price list NanoMind can read. */
  pricing: boolean;
  custom: boolean;
  presets: CloudPreset[];
  /** Monthly cap in US dollars; `0` means no cap. */
  budget: number;
  /** Spend recorded this UTC month, on providers that publish prices. */
  spent: number;
  /** Tokens this month, on providers that report usage. */
  tokens: number;
};

/** OpenRouter pricing in US dollars per token, read live when cloud is armed. */
export type CloudPrice = {
  model: string;
  prompt: number;
  completion: number;
};

/** How much of the conversation a cloud request carries. */
export type CloudScope = "prompt" | "recent";

/** A governor decision the user has not dismissed yet. */
export type GovernorNotice = {
  /** `downgrade` or `pause`. */
  kind: string;
  text: string;
  at: number;
};

/** A GGUF repo on Hugging Face, as the public API reports it. */
export type HfRepo = {
  id: string;
  downloads: number;
  likes: number;
  /** Last change, ISO-8601. */
  updated: string;
};

/** One downloadable GGUF inside a Hugging Face repo. */
export type HfFile = {
  repo: string;
  /** Path inside the repo; may contain a folder. */
  path: string;
  name: string;
  size_bytes: number;
  /** SHA-256 of exactly this file; the downloader refuses it otherwise. */
  sha256: string;
  /** Parsed from the file name, e.g. `Q4_K_M`; empty when unknown. */
  quant: string;
};

/** A GGUF the user added by hand or downloaded from Hugging Face. */
export type LocalModel = {
  /** Passed to `select_model`, e.g. `local:qwen3-5-4b-q4-k-m-01234567`. */
  id: string;
  name: string;
  /** Where the file lives; it is never copied or moved. */
  path: string;
  size_bytes: number;
  sha256: string;
  /** Repo it came from; empty for a hand-added file. */
  repo: string;
  added_at: number;
};

/** A GGUF found by scanning a folder, before it is added. */
export type LocalCandidate = {
  path: string;
  name: string;
  size_bytes: number;
  registered: boolean;
};

/** A GGUF that Ollama already downloaded; NanoMind loads it in place. */
export type OllamaModel = {
  /** Passed to `select_model`, e.g. `ollama:llama3.2:1b`. */
  id: string;
  /** What Ollama calls it, e.g. `llama3.2:1b`. */
  name: string;
  size_gb: number;
  modified: number;
};
