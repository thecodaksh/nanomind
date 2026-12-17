import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useCallback, useEffect, useRef, useState } from "react";
import CloudControl from "./components/CloudControl";
import ConversationList from "./components/ConversationList";
import CopyButton from "./components/CopyButton";
import EngineMenu from "./components/EngineMenu";
import ErrorNote from "./components/ErrorNote";
import FirstRun from "./components/FirstRun";
import { FileGlyph } from "./components/icons";
import Lamp from "./components/Lamp";
import Markdown from "./components/Markdown";
import Rail, { type View } from "./components/Rail";
import {
  addLocalModel,
  addToolRoot,
  appendMessage,
  completeOnboarding,
  conversationMessages,
  createApiKey,
  createConversation,
  deleteApiKey,
  deleteConversation,
  deleteModel,
  dismissGovernor,
  downloadModel,
  exportConversation,
  getApiKeys,
  getAttachmentLimit,
  getCloudPrice,
  getCloudStatus,
  getEngineStatus,
  getHardware,
  getModelSettings,
  getPackStatus,
  getStoreStatus,
  getToolAudit,
  getToolRoots,
  governorStatus,
  hfDownload,
  hfKey,
  installPack,
  isDesktop,
  listConversations,
  localModels,
  modelCatalog,
  ollamaModels,
  onboardingDone,
  pickAttachment,
  readAttachment,
  clearCloudKey as removeCloudKey,
  removeLocalModel,
  removeToolRoot,
  renameConversation,
  replaceMessage,
  respondToolApproval,
  saveMarkdown,
  searchHistory,
  selectModel,
  sendChat,
  sendCloud,
  setCloudBudget,
  setEnginePack,
  setLocalApi,
  startEngine,
  stopChat,
  stopEngine,
  setAutoLoad as storeAutoLoad,
  setAutostart as storeAutostart,
  setCloudKey as storeCloudKey,
  setCloudProvider as storeCloudProvider,
  setDefaultModel as storeDefaultModel,
  setRunInBackground as storeRunInBackground,
  systemSample,
  truncateMessages,
} from "./lib/api";
import { CLOUD_MAX_TOKENS, cloudMessages, estimateUsd } from "./lib/cloud";
import { packFile, splitFile } from "./lib/fileNote";
import { fileFits, planFits } from "./lib/fit";
import {
  bandBg,
  bandText,
  decodeBand,
  decodeTitle,
  memoryBand,
  memoryTitle,
} from "./lib/marks";
import { useSettled } from "./lib/settle";
import type {
  ApiKey,
  Attachment,
  ChatEvent,
  CloudPrice,
  CloudScope,
  CloudStatus,
  Conversation,
  EngineStatus,
  GovernorNotice,
  Hardware,
  HfFile,
  HistoryHit,
  LocalModel,
  Message,
  ModelEntry,
  ModelProgress,
  ModelSettings,
  OllamaModel,
  PackStatus,
  Role,
  StoreStatus,
  Telemetry,
  ToolAudit,
} from "./lib/types";
import HelpView from "./views/Help";
import ModelsView from "./views/Models";
import PlanView from "./views/Plan";
import SettingsView from "./views/Settings";
import ThisMachine from "./views/ThisMachine";

type Phase = "idle" | "starting" | "streaming";

type Turn = Message & {
  id: number;
  thinking?: string;
  at?: number;
  /** The reply was ended with Stop; the text above is what arrived. */
  stopped?: boolean;
  /** One line per read-only tool call, in the order the model made them. */
  tools?: { id: string; text: string }[];
};

const SUGGESTIONS = [
  "Summarise this machine's specs in two sentences",
  "Write a Rust function that finds the largest GGUF file in a folder",
  "Explain KV cache to someone who has never run a local model",
];

/**
 * The message as it will be sent: a dropped file's text rides in front of it,
 * so the cloud cost preview and the request agree on what leaves the machine.
 */
/** The governor's wire label is a verb (`ease`). The banner needs a noun. */
function noticeLabel(kind: string): string {
  switch (kind) {
    case "ease":
      return "Heat";
    case "pause":
      return "Stopped";
    case "downgrade":
      return "Tier";
    default:
      return kind;
  }
}

function withAttachment(text: string, file: Attachment | null): string {
  if (!file) return text;
  return packFile(text, file);
}

function FileTile({ name }: { name: string }) {
  return (
    <span className="flex w-40 min-w-0 flex-col gap-1.5 rounded-control border border-line bg-paper px-2 py-2">
      <FileGlyph name={name} className="size-4 text-accent" />
      <span className="truncate font-mono text-meta text-ink" title={name}>
        {shortName(name)}
      </span>
    </span>
  );
}

/** Keep the extension visible when the name is too long for the tile. */
function shortName(name: string): string {
  const max = 18;
  if (name.length <= max) return name;
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? name.slice(dot) : "";
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const keep = Math.max(4, max - ext.length - 1);
  return `${stem.slice(0, keep)}…${ext}`;
}

function UserFile({
  content,
  open,
  busy,
  onView,
  onDelete,
}: {
  content: string;
  open: boolean;
  busy: boolean;
  onView: () => void;
  onDelete: () => void;
}) {
  const shown = splitFile(content);
  const kib = shown.file ? Math.max(1, Math.round(shown.file.bytes / 1024)) : 0;
  return (
    <>
      {shown.note && <p className="whitespace-pre-wrap wrap-anywhere">{shown.note}</p>}
      {shown.file && (
        <div className={shown.note ? "mt-2" : ""}>
          <div className="group flex items-center gap-2">
            <FileTile name={shown.file.name} />
            <span className="tnum shrink-0 font-mono text-meta text-ink-muted">
              {kib} KiB
            </span>
            <span className="flex shrink-0 items-center gap-2 opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
              <button
                type="button"
                onClick={onView}
                className="font-mono text-meta text-ink-muted transition-colors hover:text-ink"
              >
                {open ? "Close" : "View"}
              </button>
              <button
                type="button"
                onClick={onDelete}
                disabled={busy}
                className="font-mono text-meta text-ink-muted transition-colors hover:text-danger disabled:opacity-40"
              >
                Delete
              </button>
            </span>
          </div>
          {open && (
            <pre className="mt-1.5 max-h-48 overflow-auto rounded-control border border-line bg-paper px-2.5 py-2 font-mono text-meta leading-relaxed whitespace-pre-wrap wrap-anywhere text-ink-soft">
              {shown.file.text}
            </pre>
          )}
        </div>
      )}
    </>
  );
}

/** Sentinel in the footer model picker: send the next message to the cloud. */
const CLOUD_CHOICE = "cloud:next-message";

let nextId = 1;

function turn(role: Role, content: string, id?: number, at?: number): Turn {
  if (id !== undefined) return { id, role, content, at };
  nextId += 1;
  return { id: nextId, role, content, at: at ?? Math.floor(Date.now() / 1000) };
}

/** Local wall-clock time for a turn, in the reader's locale. */
function clock(at: number): string {
  return new Date(at * 1000).toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
  });
}

export default function App() {
  const [view, setView] = useState<View>("chat");
  /** Bumped by Ctrl+K so history search focuses even when it just mounted. */
  const [searchSignal, setSearchSignal] = useState(0);

  // Ctrl+K opens history search from any view; the rail is shared, so the
  // shortcut should not depend on which view is showing.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setView("chat");
        setSearchSignal((signal) => signal + 1);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const [hardware, setHardware] = useState<Hardware | null>(null);
  const [engine, setEngine] = useState<EngineStatus | null>(null);
  const [telemetry, setTelemetry] = useState<Telemetry | null>(null);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [conversations, setConversations] = useState<Conversation[]>([]);
  const [activeId, setActiveId] = useState<number | null>(null);
  /** Search results for the sidebar; null while a search runs. */
  const [hits, setHits] = useState<HistoryHit[] | null>(null);
  const searchTicket = useRef(0);
  const [draft, setDraft] = useState("");
  /** A dropped or picked file waiting to go out with the next message. */
  const [attachment, setAttachment] = useState<Attachment | null>(null);
  /** The native picker is open; a second click must not open another. */
  const [picking, setPicking] = useState(false);
  /** Bytes one attachment may have on this machine; Rust decides the number. */
  const [attachLimit, setAttachLimit] = useState(32 * 1024);
  const [phase, setPhase] = useState<Phase>("idle");
  const [error, setError] = useState<string | null>(null);
  const [rate, setRate] = useState<number | null>(null);
  const settledRate = useSettled(rate);
  const settledFree = useSettled(
    telemetry?.free_ram_mb != null ? telemetry.free_ram_mb / 1024 : null,
  );
  const settledDecode = useSettled(telemetry?.tok_per_s ?? null);
  const [trimmed, setTrimmed] = useState<string | null>(null);
  const [models, setModels] = useState<ModelEntry[]>([]);
  const [ollama, setOllama] = useState<OllamaModel[]>([]);
  const [local, setLocal] = useState<LocalModel[]>([]);
  const [progress, setProgress] = useState<Record<string, ModelProgress>>({});
  const [settings, setSettings] = useState<ModelSettings | null>(null);
  const [packs, setPacks] = useState<PackStatus[]>([]);
  const [packProgress, setPackProgress] = useState<{
    id: string;
    event: ModelProgress;
  } | null>(null);
  const [notice, setNotice] = useState<GovernorNotice | null>(null);
  const [toolRoots, setToolRoots] = useState<string[]>([]);
  const [toolCalls, setToolCalls] = useState<ToolAudit[]>([]);
  /** Writes the model asked for, waiting for the user's click. */
  const [approvals, setApprovals] = useState<{ id: number; text: string }[]>([]);
  const [apiKeys, setApiKeys] = useState<ApiKey[]>([]);
  const [cloud, setCloud] = useState<CloudStatus | null>(null);
  const [cloudPrice, setCloudPrice] = useState<CloudPrice | null>(null);
  const [cloudPriceError, setCloudPriceError] = useState<string | null>(null);
  const [cloudScope, setCloudScope] = useState<CloudScope>("prompt");
  const [cloudArmed, setCloudArmed] = useState(false);
  const [store, setStore] = useState<StoreStatus | null>(null);
  const [switching, setSwitching] = useState(false);
  /** null while the settings database is being read. */
  const [onboarded, setOnboarded] = useState<boolean | null>(null);
  /** The user turn being rewritten in place, if any. */
  const [editing, setEditing] = useState<{ id: number; text: string } | null>(null);
  const [openFile, setOpenFile] = useState<number | null>(null);

  const scroller = useRef<HTMLDivElement>(null);
  const tokens = useRef(0);
  const startedAt = useRef(0);
  /** The assistant turn that is streaming, so Stop can mark it. */
  const streamingReply = useRef<number | null>(null);
  /** Client turn id → the stored row id, so Delete can wait for the insert. */
  const pendingSave = useRef(new Map<number, Promise<number>>());
  /** Turns whose file was removed before the insert finished swapping the id. */
  const droppedFiles = useRef(new Set<number>());

  const refreshHistory = useCallback(async () => {
    try {
      setConversations(await listConversations());
    } catch (cause) {
      setError(String(cause));
    }
  }, []);

  /** An empty query clears the hits; a newer query wins over a slower older one. */
  const runSearch = useCallback(async (query: string) => {
    const ticket = ++searchTicket.current;
    if (!query) {
      setHits(null);
      return;
    }
    try {
      const found = await searchHistory(query);
      if (ticket === searchTicket.current) setHits(found);
    } catch (cause) {
      if (ticket === searchTicket.current) setError(String(cause));
    }
  }, []);

  const onSearch = useCallback(
    (query: string) => {
      setHits(null);
      void runSearch(query);
    },
    [runSearch],
  );

  const refreshModels = useCallback(async () => {
    try {
      setModels(await modelCatalog());
    } catch (cause) {
      setError(String(cause));
    }
  }, []);

  const refreshOllama = useCallback(async () => {
    try {
      setOllama(await ollamaModels());
    } catch (cause) {
      setError(String(cause));
    }
  }, []);

  const refreshLocal = useCallback(async () => {
    try {
      setLocal(await localModels());
    } catch (cause) {
      setError(String(cause));
    }
  }, []);

  const refreshTelemetry = useCallback(async () => {
    try {
      setTelemetry(await systemSample());
    } catch {
      // Readings are advisory; a failed probe must not break the chat.
    }
  }, []);

  const loadCloudPrice = useCallback(async () => {
    setCloudPriceError(null);
    try {
      setCloudPrice(await getCloudPrice());
    } catch (cause) {
      setCloudPriceError(String(cause));
    }
  }, []);

  // Arming is the only thing that contacts OpenRouter for pricing; the app
  // stays offline until the user asks for a cloud reply.
  const armCloud = (next: boolean) => {
    setCloudArmed(next);
    // Only providers that publish prices are asked for them.
    if (next && cloud?.pricing && cloudPrice === null) void loadCloudPrice();
  };

  // Switching provider disarms: one provider's consent is not another's.
  const saveCloudProvider = async (id: string, baseUrl?: string, model?: string) => {
    const next = await storeCloudProvider(id, baseUrl, model);
    setCloud(next);
    setCloudArmed(false);
    setCloudPrice(null);
    setCloudPriceError(null);
    if (next.pricing) await loadCloudPrice();
  };

  const addRoot = async (path: string) => {
    setToolRoots(await addToolRoot(path));
    setToolCalls(await getToolAudit(20));
  };

  const removeRoot = async (path: string) => {
    setToolRoots(await removeToolRoot(path));
  };

  const answerApproval = async (id: number, allow: boolean) => {
    setApprovals((previous) => previous.filter((item) => item.id !== id));
    try {
      await respondToolApproval(id, allow);
    } catch (cause) {
      setError(String(cause));
    }
  };

  const saveCloudBudget = async (budget: number) => {
    setCloud(await setCloudBudget(budget));
  };

  const saveCloudKey = async (key: string) => {
    const next = await storeCloudKey(key);
    setCloud(next);
    setCloudArmed(false);
    await loadCloudPrice();
  };

  const clearCloudKey = async () => {
    setCloud(await removeCloudKey());
    setCloudArmed(false);
  };

  useEffect(() => {
    void (async () => {
      try {
        const [hw, status] = await Promise.all([getHardware(), getEngineStatus()]);
        setHardware(hw);
        setEngine(status);
      } catch (cause) {
        setError(String(cause));
      }
      try {
        setApiKeys(await getApiKeys());
      } catch {
        // The Local API is optional; an unreadable list leaves it empty.
      }
      try {
        setPacks(await getPackStatus());
      } catch {
        // The packs are optional; no status just hides the rows as off.
      }
      try {
        setCloud(await getCloudStatus());
      } catch {
        // Cloud is optional; an unreadable keyring leaves it unavailable.
      }
      try {
        setToolRoots(await getToolRoots());
        setToolCalls(await getToolAudit(20));
      } catch {
        // File tools are optional; without them the chat is a plain reply.
      }
      try {
        setSettings(await getModelSettings());
      } catch {
        // Preferences are optional; the engine still picks the best model.
      }
      try {
        setOnboarded(await onboardingDone());
      } catch {
        // A database that cannot answer must not block the app behind a screen.
        setOnboarded(true);
      }
      await Promise.all([
        refreshHistory(),
        refreshModels(),
        refreshOllama(),
        refreshLocal(),
      ]);
    })();
  }, [refreshHistory, refreshModels, refreshOllama, refreshLocal]);

  // Free memory, battery and temperature for the header menu and This machine.
  useEffect(() => {
    void refreshTelemetry();
    const timer = window.setInterval(() => void refreshTelemetry(), 5000);
    return () => window.clearInterval(timer);
  }, [refreshTelemetry]);

  // While a process exists, poll it: a crashed sidecar must demote the header
  // from "ready" to "engine error" with the reason, not keep claiming ready.
  useEffect(() => {
    if (!isDesktop || !engine?.running) return;
    const timer = window.setInterval(() => {
      void (async () => {
        try {
          setEngine(await getEngineStatus());
        } catch {
          // Keep the last known state; the next tick tries again.
        }
      })();
    }, 5000);
    return () => window.clearInterval(timer);
  }, [engine?.running]);

  // The governor runs in Rust every 30 s; a light poll keeps the banner honest
  // without pushing events the rest of the UI does not use.
  useEffect(() => {
    if (!isDesktop) return;
    let cancelled = false;

    const check = async () => {
      try {
        const next = await governorStatus();
        if (cancelled) return;
        setNotice(next);
        // A pause or downgrade changes the engine behind the UI's back.
        if (next) setEngine(await getEngineStatus());
      } catch {
        // The governor is advisory: never break a chat over it.
      }
    };

    void check();
    const timer = window.setInterval(() => void check(), 5000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, []);

  // Rust auto-loads the default model in the background; pick the state up as
  // soon as the engine answers so the header never stays on "idle".
  useEffect(() => {
    if (!settings?.auto_load || engine?.ready) return;
    let attempts = 0;
    const timer = window.setInterval(() => {
      attempts += 1;
      void (async () => {
        try {
          const status = await getEngineStatus();
          setEngine(status);
          if (status.ready || attempts >= 30) window.clearInterval(timer);
        } catch {
          // Not up yet; the next tick tries again.
        }
      })();
    }, 2000);
    return () => window.clearInterval(timer);
  }, [settings?.auto_load, engine?.ready]);

  // Keep the newest turn in view. `turns` is a trigger, not a value read here,
  // so the extra dependency is intentional.
  // biome-ignore lint/correctness/useExhaustiveDependencies: re-scroll on each new turn
  useEffect(() => {
    const node = scroller.current;
    if (node) node.scrollTop = node.scrollHeight;
  }, [turns]);

  useEffect(() => {
    void getStoreStatus()
      .then(setStore)
      .catch(() => setStore(null));
  }, []);

  // The cap follows the model window and the machine, so it is read from Rust
  // rather than guessed here. A failure keeps the conservative 32 KiB.
  useEffect(() => {
    void getAttachmentLimit()
      .then(setAttachLimit)
      .catch(() => {});
  }, []);

  const ready = engine?.ready ?? false;
  const busy = phase !== "idle" || switching;
  const attachKib = Math.max(1, Math.round(attachLimit / 1024));

  // The plan Start will use. A governor drop sticks until restart, so the
  // list follows the engine tier, not the hardware probe from launch.
  const planTier = engine?.tier ?? hardware?.tier ?? null;
  const ramGb = hardware?.ram_gb ?? null;
  // Installed models, with a mark on anything this plan will not load. Ollama
  // and local files have no tier: a large one stays selectable and is marked.
  const modelChoices = [
    ...models
      .filter((model) => model.installed)
      .map((model) => {
        const blocked = !planFits(model.tier, planTier);
        return {
          id: model.id,
          label: model.id,
          meta: `${model.size_gb.toFixed(2)} GB`,
          group: `T${model.tier} · ${model.tier_name}`,
          blocked,
          mark: blocked ? `needs T${model.tier}` : null,
        };
      }),
    ...ollama.map((model) => {
      const big = !fileFits(model.size_gb * 1_073_741_824, ramGb);
      return {
        id: model.id,
        label: model.name,
        meta: `${model.size_gb.toFixed(2)} GB`,
        group: "Ollama",
        blocked: false,
        mark: big ? "larger than RAM" : null,
      };
    }),
    ...local.map((entry) => {
      const big = !fileFits(entry.size_bytes, ramGb);
      return {
        id: entry.id,
        label: entry.name,
        meta: `${(entry.size_bytes / 1_073_741_824).toFixed(2)} GB`,
        group: "Local files",
        blocked: false,
        mark: big ? "larger than RAM" : null,
      };
    }),
  ].filter(
    (choice, index, all) => all.findIndex((item) => item.id === choice.id) === index,
  );
  const currentModel = (engine?.running ? engine.model : engine?.selected) ?? "";
  const currentTier = engine?.tier ?? hardware?.tier ?? null;
  const freeMark = memoryBand(
    settledFree === null ? null : settledFree * 1024,
    currentTier,
  );
  const speedMark = decodeBand(settledDecode, currentTier);
  // The engine starts with the machine tier's window even when the selected
  // model belongs to a smaller tier (a T0 model on a T2 machine still runs at
  // 8192), so the card reports the machine's plan, not the model's.
  const machinePlan = models.find((model) => model.tier === currentTier);
  const modelKnown = modelChoices.some((choice) => choice.id === currentModel);
  const modelGroups = [...new Set(modelChoices.map((choice) => choice.group))];
  // Nothing to run yet: the empty chat says so instead of waiting for Start to
  // fail with a model error.
  const noModels = modelChoices.length === 0;
  // A cloud entry exists only when there is something to send to: a saved key
  // and a model id. Without both, the Cloud panel is the place to fix it.
  const cloudChoice = cloud?.configured && cloud.model.trim() !== "" ? cloud : null;
  const cloudEstimate = cloudPrice
    ? estimateUsd(
        cloudMessages(
          turns.map(({ role, content }) => ({ role, content })),
          withAttachment(draft, attachment).trim(),
          cloudScope,
        ),
        cloudPrice,
      )
    : null;

  const openConversation = useCallback(
    async (id: number) => {
      if (busy) return;
      setError(null);
      setEditing(null);
      setActiveId(id);
      try {
        const stored = await conversationMessages(id);
        setTurns(
          stored.map((message) =>
            turn(message.role, message.content, message.id, message.created_at),
          ),
        );
      } catch (cause) {
        setError(String(cause));
      }
    },
    [busy],
  );

  const newConversation = useCallback(async () => {
    if (busy) return;
    setError(null);
    setTurns([]);
    setRate(null);
    setEditing(null);
    try {
      const created = await createConversation();
      setActiveId(created.id);
      await refreshHistory();
    } catch (cause) {
      setError(String(cause));
    }
  }, [busy, refreshHistory]);

  const run = useCallback(
    async (
      text: string,
      mode: "local" | "cloud" = "local",
      options: { base?: Turn[]; userTurn?: boolean } = {},
    ) => {
      const prompt = text.trim();
      const base = options.base ?? turns;
      const addUser = options.userTurn ?? true;
      if ((addUser && !prompt) || phase !== "idle") return;

      setError(null);
      setTrimmed(null);
      setDraft("");
      setPhase("starting");

      let conversationId = activeId;
      if (conversationId === null) {
        try {
          const created = await createConversation();
          conversationId = created.id;
          setActiveId(created.id);
        } catch (cause) {
          setError(String(cause));
          setPhase("idle");
          return;
        }
      }

      let current = engine;
      if (mode === "local" && !current?.ready) {
        try {
          current = await startEngine();
          setEngine(current);
        } catch (cause) {
          setError(String(cause));
          setPhase("idle");
          return;
        }
      }

      const reply = turn("assistant", "");
      streamingReply.current = reply.id;
      const outgoing: Message[] = base.map(({ role, content }) => ({ role, content }));
      const history: Message[] =
        mode === "cloud"
          ? cloudMessages(
              outgoing,
              addUser ? prompt : (outgoing.at(-1)?.content ?? ""),
              cloudScope,
            )
          : addUser
            ? [...outgoing, { role: "user", content: prompt }]
            : outgoing;

      const userTurn = addUser ? turn("user", prompt) : null;
      if (userTurn) userTurn.id = -userTurn.id;
      setTurns([...base, ...(userTurn ? [userTurn] : []), reply]);
      setPhase("streaming");
      tokens.current = 0;
      startedAt.current = performance.now();

      let answer = "";
      let failed = false;
      const store = conversationId;

      // A regenerated or edited turn replaces the tail of the conversation, so
      // storage is cut back to the same point before the new user line lands.
      if (options.base) {
        try {
          await truncateMessages(store, base.length);
        } catch (cause) {
          setError(String(cause));
        }
      }

      if (userTurn) {
        const saving = appendMessage(store, "user", prompt)
          .then((saved) => {
            const dropped = droppedFiles.current.has(userTurn.id);
            setTurns((previous) =>
              previous.map((item) =>
                item.id === userTurn.id
                  ? {
                      ...item,
                      id: saved.id,
                      at: saved.created_at,
                      content: dropped ? splitFile(item.content).note : item.content,
                    }
                  : item,
              ),
            );
            setOpenFile((current) => (current === userTurn.id ? saved.id : current));
            return saved.id;
          })
          .finally(() => {
            pendingSave.current.delete(userTurn.id);
          });
        pendingSave.current.set(userTurn.id, saving);
        try {
          await saving;
        } catch (cause) {
          setError(String(cause));
        }
      }

      const onEvent = (event: ChatEvent) => {
        if (event.kind === "reasoning") {
          setTurns((previous) =>
            previous.map((item) =>
              item.id === reply.id
                ? { ...item, thinking: (item.thinking ?? "") + event.text }
                : item,
            ),
          );
        } else if (event.kind === "token") {
          tokens.current += 1;
          answer += event.text;
          setTurns((previous) =>
            previous.map((item) =>
              item.id === reply.id
                ? { ...item, content: item.content + event.text }
                : item,
            ),
          );
        } else if (event.kind === "tool") {
          setTurns((previous) =>
            previous.map((item) =>
              item.id === reply.id
                ? {
                    ...item,
                    tools: [
                      ...(item.tools ?? []),
                      { id: `${item.id}-${item.tools?.length ?? 0}`, text: event.text },
                    ],
                  }
                : item,
            ),
          );
        } else if (event.kind === "approval") {
          setApprovals((previous) => [
            ...previous,
            { id: event.id ?? 0, text: event.text },
          ]);
        } else if (event.kind === "trimmed") {
          setTrimmed(event.text);
        } else if (event.kind === "error") {
          failed = true;
          setError(event.text);
        } else if (event.kind === "done") {
          const seconds = (performance.now() - startedAt.current) / 1000;
          setRate(seconds > 0 ? tokens.current / seconds : null);
        }
      };

      try {
        if (mode === "cloud") {
          await sendCloud({ messages: history, max_tokens: CLOUD_MAX_TOKENS }, onEvent);
        } else {
          await sendChat(history, onEvent);
        }
      } catch (cause) {
        // A rejected command is a failure too: it must not be overwritten below
        // by the "returned no text" message.
        failed = true;
        setError(String(cause));
      } finally {
        // Cloud stays armed for the session: flipping back to the local model
        // after a reply looked like the app choosing a model for the user. The
        // tick, the scope line and the "Send to cloud" button stay visible.
        setPhase("idle");
        streamingReply.current = null;
      }

      // An empty reply must not leave a dangling "assistant" label. The error
      // above the composer says what happened, so the placeholder turn goes.
      if (!answer) {
        setTurns((previous) => previous.filter((item) => item.id !== reply.id));
        if (!failed) {
          setError(
            "The model returned no text. Try again, or pick another model in Models.",
          );
        }
      }

      if (answer) {
        try {
          await appendMessage(store, "assistant", answer);
        } catch (cause) {
          setError(String(cause));
        }
      }
      await refreshHistory();
      await refreshTelemetry();
    },
    [activeId, cloudScope, engine, phase, refreshHistory, refreshTelemetry, turns],
  );

  /** End the streaming reply; what arrived stays and is marked, not discarded. */
  const stopGeneration = useCallback(async () => {
    const id = streamingReply.current;
    if (id !== null) {
      setTurns((previous) =>
        previous.map((item) => (item.id === id ? { ...item, stopped: true } : item)),
      );
    }
    try {
      await stopChat();
    } catch (cause) {
      setError(String(cause));
    }
  }, []);

  // Escape ends the reply the same way the Stop button does, so an unwanted or
  // runaway answer can be cut without reaching for the pointer.
  useEffect(() => {
    if (phase !== "streaming") return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      void stopGeneration();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [phase, stopGeneration]);

  // A file dropped on the window is read once, here, and its text rides with
  // the next message. A drop is consent for that one file: the folders in
  // Settings still decide what the model may read on its own.
  useEffect(() => {
    if (!isDesktop) return;
    let off: (() => void) | null = null;
    let gone = false;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type !== "drop") return;
        const [path, ...rest] = event.payload.paths;
        if (!path) return;
        if (rest.length > 0) {
          setError("Drop one file at a time.");
          return;
        }
        void readAttachment(path)
          .then((file) => {
            setError(null);
            setAttachment(file);
          })
          .catch((cause) => setError(String(cause)));
      })
      .then((unlisten) => {
        if (gone) unlisten();
        else off = unlisten;
      });
    return () => {
      gone = true;
      off?.();
    };
  }, []);

  /** Send what is typed, with the dropped file's text ahead of it. */
  /** The paperclip: same read path as a drop, chosen through the OS dialog. */
  const doPickAttachment = async () => {
    setError(null);
    setPicking(true);
    try {
      const picked = await pickAttachment();
      if (picked) setAttachment(picked);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setPicking(false);
    }
  };

  const sendDraft = useCallback(() => {
    const text = withAttachment(draft, attachment);
    setAttachment(null);
    void run(text, cloudArmed ? "cloud" : "local");
  }, [attachment, cloudArmed, draft, run]);

  /** Ask for the same answer again, from the turns above it. */
  const regenerate = async (index: number) => {
    const base = turns.slice(0, index);
    const lastUser = [...base].reverse().find((item) => item.role === "user");
    if (!lastUser) return;
    await run(lastUser.content, cloudArmed && cloudChoice ? "cloud" : "local", {
      base,
      userTurn: false,
    });
  };

  /** Rewrite a prompt and continue from there; everything after it goes. */
  const editAndResend = async (index: number, text: string) => {
    const prompt = text.trim();
    if (!prompt) return;
    const base = turns.slice(0, index);
    setEditing(null);
    await run(prompt, cloudArmed && cloudChoice ? "cloud" : "local", { base });
  };

  const removeFile = async (item: Turn) => {
    const shown = splitFile(item.content);
    if (!shown.file) return;
    droppedFiles.current.add(item.id);
    setTurns((previous) =>
      previous.map((turnItem) =>
        turnItem.id === item.id ? { ...turnItem, content: shown.note } : turnItem,
      ),
    );
    setOpenFile((current) => (current === item.id ? null : current));
    const pending = pendingSave.current.get(item.id);
    let storedId = item.id;
    if (pending) {
      try {
        storedId = await pending;
      } catch {
        return;
      }
    }
    if (storedId < 0) return;
    try {
      await replaceMessage(storedId, shown.note);
    } catch (cause) {
      setError(String(cause));
    }
  };

  const toggleEngine = async () => {
    setError(null);
    try {
      setEngine(ready ? await stopEngine() : await startEngine());
    } catch (cause) {
      setError(String(cause));
    }
  };

  const doRename = async (id: number, title: string) => {
    try {
      await renameConversation(id, title);
      await refreshHistory();
    } catch (cause) {
      setError(String(cause));
    }
  };

  const doDelete = async (id: number) => {
    try {
      await deleteConversation(id);
      if (id === activeId) {
        setActiveId(null);
        setTurns([]);
        setRate(null);
      }
      await refreshHistory();
    } catch (cause) {
      setError(String(cause));
    }
  };

  const doDownload = async (modelId: string) => {
    setError(null);
    try {
      await downloadModel(modelId, (event) => {
        setProgress((previous) => ({ ...previous, [modelId]: event }));
      });
      await refreshModels();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setProgress((previous) => {
        const next = { ...previous };
        delete next[modelId];
        return next;
      });
    }
  };

  /** Download one Hugging Face file; the backend verifies it before it is usable. */
  const doHfDownload = async (file: HfFile) => {
    setError(null);
    const key = hfKey(file);
    try {
      await hfDownload(file, (event) => {
        setProgress((previous) => ({ ...previous, [key]: event }));
      });
      await refreshLocal();
    } catch (cause) {
      setError(String(cause));
    } finally {
      setProgress((previous) => {
        const next = { ...previous };
        delete next[key];
        return next;
      });
    }
  };

  /** Register a GGUF from this machine; the caller shows a path error inline. */
  const doAddLocal = async (path: string) => {
    await addLocalModel(path);
    await refreshLocal();
  };

  const doRemoveLocal = async (id: string) => {
    setError(null);
    try {
      await removeLocalModel(id);
      await refreshLocal();
      setEngine(await getEngineStatus());
      setSettings(await getModelSettings());
    } catch (cause) {
      setError(String(cause));
    }
  };

  /**
   * Choose a model. A running engine is reloaded with the new one, so a switch
   * is one action instead of stop → pick → Start. Two models are never held in
   * memory at once: on a 6–8 GB laptop that is the failure mode, not a feature.
   */
  const doSelect = async (modelId: string) => {
    setError(null);
    const wasRunning = engine?.running ?? false;
    setSwitching(wasRunning);
    try {
      if (wasRunning) setEngine(await stopEngine());
      setEngine(await selectModel(modelId));
      if (wasRunning) setEngine(await startEngine());
    } catch (cause) {
      setError(String(cause));
      // The engine may be stopped or mid-start; show what is actually true.
      void getEngineStatus()
        .then(setEngine)
        .catch(() => {});
    } finally {
      setSwitching(false);
    }
  };

  /** A cloud pick arms the footer; a local pick disarms and switches model. */
  const doPickModel = async (value: string) => {
    if (value === CLOUD_CHOICE) {
      armCloud(true);
      return;
    }
    if (cloudArmed) armCloud(false);
    await doSelect(value);
  };

  const doDeleteModel = async (modelId: string) => {
    setError(null);
    try {
      await deleteModel(modelId);
      await refreshModels();
      setEngine(await getEngineStatus());
      setSettings(await getModelSettings());
    } catch (cause) {
      setError(String(cause));
    }
  };

  const doSetDefault = async (modelId: string | null) => {
    setError(null);
    try {
      setSettings(await storeDefaultModel(modelId));
      // The backend makes the default the engine's selection too; refresh it so
      // the chat model picker and the Models "next" marker follow immediately.
      setEngine(await getEngineStatus());
    } catch (cause) {
      setError(String(cause));
    }
  };

  const doAutoLoad = async (on: boolean) => {
    setError(null);
    try {
      setSettings(await storeAutoLoad(on));
    } catch (cause) {
      setError(String(cause));
    }
  };

  const doRunInBackground = async (on: boolean) => {
    setError(null);
    try {
      setSettings(await storeRunInBackground(on));
    } catch (cause) {
      setError(String(cause));
    }
  };

  const doAutostart = async (on: boolean) => {
    setError(null);
    try {
      setSettings(await storeAutostart(on));
    } catch (cause) {
      setError(String(cause));
    }
  };

  /** The first-run screen shows its own error, so this one throws instead. */
  const setUpLocalApi = async (on: boolean) => {
    setEngine(await setLocalApi(on));
  };

  /** The local API needs a stopped engine; the backend says so if it is not. */
  const doLocalApi = async (on: boolean) => {
    setError(null);
    try {
      setEngine(await setLocalApi(on));
    } catch (cause) {
      setError(String(cause));
    }
  };

  /** Download a pack. Errors are shown by the Settings form. */
  const doInstallPack = async (id: string) => {
    setPackProgress(null);
    try {
      setPacks(await installPack(id, (event) => setPackProgress({ id, event })));
    } finally {
      setPackProgress(null);
    }
  };

  /** Turn a pack on, or go back to the CPU engine; applies at the next start. */
  const doPack = async (id: string, on: boolean) => {
    setPacks(await setEnginePack(on ? id : "cpu"));
    setEngine(await getEngineStatus());
  };

  /** The Settings form shows a failed create or remove beside the list. */
  const doCreateKey = async (name: string) => {
    setApiKeys(await createApiKey(name));
  };

  const doDeleteKey = async (id: string) => {
    setApiKeys(await deleteApiKey(id));
  };

  const rescan = useCallback(() => {
    void Promise.all([refreshModels(), refreshOllama(), refreshLocal()]);
  }, [refreshModels, refreshOllama, refreshLocal]);

  const dismissNotice = async () => {
    setNotice(null);
    try {
      await dismissGovernor();
    } catch {
      // Already gone.
    }
  };

  const doExport = async (id: number) => {
    try {
      const markdown = await exportConversation(id);
      const title = conversations.find((item) => item.id === id)?.title ?? "chat";
      saveMarkdown(`${title.replace(/[\\/:*?"<>|]/g, "-")}.md`, markdown);
    } catch (cause) {
      setError(String(cause));
    }
  };

  /** Delete every saved conversation, for the first-run "start clean" choice. */
  const clearHistory = async () => {
    for (const conversation of conversations) {
      await deleteConversation(conversation.id);
    }
    setActiveId(null);
    setTurns([]);
    await refreshHistory();
  };

  const finishFirstRun = async () => {
    try {
      await completeOnboarding();
    } catch (cause) {
      setError(String(cause));
    }
    setOnboarded(true);
  };

  const engineFailed = !ready && Boolean(engine?.error);
  const hold = engine?.hold;

  const state =
    error || engineFailed
      ? "error"
      : phase === "starting"
        ? "starting"
        : hold === "cooling"
          ? "cooling"
          : ready
            ? "ready"
            : hold === "idle"
              ? "idle"
              : "stopped";

  // A failure should carry its fix. The wording comes from Rust, so these
  // patterns are narrow on purpose: a wrong hint is worse than no hint.
  const errorActions: { label: string; onClick: () => void }[] = [];
  if (error) {
    const cloudIssue =
      /\(429\)|rate-limit|no credit|rejected the API key|no endpoint for that model|budget/.test(
        error,
      );
    if (cloudIssue) {
      if (modelChoices.length > 0) {
        errorActions.push({
          label: "Retry locally",
          onClick: () => {
            // Put the failed prompt back and answer it on this machine, so the
            // suggestion has a visible result instead of only disarming cloud.
            armCloud(false);
            const last = [...turns].reverse().find((item) => item.role === "user");
            if (last) setDraft(last.content);
            if (!ready) void toggleEngine();
          },
        });
      }
      errorActions.push({
        label: "Cloud settings",
        onClick: () => setView("settings"),
      });
    } else if (/engine is not running|still starting/.test(error)) {
      errorActions.push({
        label: "Start engine",
        onClick: () => void toggleEngine(),
      });
    } else if (/no model|not downloaded|selected but/.test(error)) {
      errorActions.push({ label: "Open Models", onClick: () => setView("models") });
    }
  }

  const engineLabel =
    phase === "streaming"
      ? "writing"
      : hold === "cooling"
        ? "cooling"
        : ready
          ? "loaded"
          : hold === "idle"
            ? "idle"
            : phase === "starting"
              ? "starting"
              : engineFailed
                ? "engine error"
                : "engine idle";

  // A fresh database gets the first-run screen, not a chat shell that already
  // shows a history sidebar. Blank while the settings database is read so the
  // sidebar cannot flash before the answer arrives.
  if (onboarded === null) return <div className="h-full bg-paper" />;
  if (!onboarded) {
    return (
      <FirstRun
        hardware={hardware}
        modelCount={modelChoices.length}
        model={currentModel}
        conversations={conversations.length}
        localApi={engine?.local_api ?? false}
        engineRunning={engine?.running ?? false}
        onLocalApi={setUpLocalApi}
        onDeleteHistory={clearHistory}
        onOpenModels={() => {
          setView("models");
          void finishFirstRun();
        }}
        onFinish={finishFirstRun}
      />
    );
  }

  return (
    <div className="flex h-full">
      <Rail view={view} onChange={setView} />

      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <header className="flex h-14 shrink-0 items-center gap-4 border-b border-line px-6">
          <div className="ml-auto flex shrink-0 items-center gap-3">
            <EngineMenu
              state={state}
              writing={phase === "streaming"}
              label={engineLabel}
              engine={engine}
              hardware={hardware}
              telemetry={telemetry}
            />
            <button
              type="button"
              onClick={() => void toggleEngine()}
              aria-label={ready ? "Stop engine" : "Start engine"}
              className="h-8 rounded-control border border-line bg-surface px-3 text-note transition-colors hover:border-ink-muted/50"
            >
              {ready ? "Stop" : "Start"}
            </button>
          </div>
        </header>

        <div key={view} className="rise-in flex min-h-0 min-w-0 flex-1 flex-col">
          {/* Chat errors belong beside the conversation, not in a page-wide band
            that pushes the sidebar down. Other views keep this banner. */}
          {error && view !== "chat" && (
            <div className="mx-6 mt-3 shrink-0 rounded-control border border-danger/25 bg-danger-soft px-4 py-2.5 text-note leading-relaxed text-danger">
              {error}
            </div>
          )}

          {view === "chat" ? (
            <div className="grid min-h-0 flex-1 grid-cols-1 md:grid-cols-[15rem_1fr]">
              <ConversationList
                conversations={conversations}
                activeId={activeId}
                busy={busy}
                focus={searchSignal}
                hits={hits}
                onSearch={onSearch}
                onSelect={(id) => void openConversation(id)}
                onNew={() => void newConversation()}
                onRename={(id, title) => void doRename(id, title)}
                onDelete={(id) => void doDelete(id)}
                onExport={(id) => void doExport(id)}
              />

              {/* min-w-0: a grid item defaults to min-width auto, which let the
                composer row push the whole column past the window edge. */}
              <main className="flex min-h-0 min-w-0 flex-col">
                <div
                  ref={scroller}
                  className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-6 py-7"
                >
                  {turns.length === 0 ? (
                    <div className="mx-auto flex min-h-full w-full max-w-xl flex-col justify-center pb-12">
                      <h1 className="text-display font-medium tracking-[-0.02em]">
                        A model that fits this machine
                      </h1>
                      <p className="mt-2 text-body leading-relaxed text-ink-soft">
                        NanoMind picks a model and backend from your hardware, then runs
                        it locally. No account, no upload, no GPU required.
                      </p>

                      {noModels && (
                        <div className="mt-6 border-l border-accent/40 pl-3.5">
                          <p className="text-body leading-relaxed">
                            No model is on this machine yet. Download one first — the
                            catalog is pinned to your tier, so the smallest download is
                            the one that fits.
                          </p>
                          <button
                            type="button"
                            onClick={() => setView("models")}
                            className="mt-3 h-9 rounded-control bg-accent px-3.5 text-note font-medium text-white transition-colors hover:bg-accent/90"
                          >
                            Download a model
                          </button>
                        </div>
                      )}

                      <dl className="mt-8 grid grid-cols-2 gap-px border-y border-line bg-line sm:grid-cols-[1.5fr_1fr_1fr_1fr]">
                        <div className="bg-paper px-3 py-2.5">
                          <dt className="text-meta text-ink-muted">Tier</dt>
                          <dd className="mt-1 flex min-w-0 items-center gap-1.5 font-mono text-note">
                            <Lamp />
                            <span className="leading-snug">
                              {currentTier !== null
                                ? `T${currentTier} · ${hardware?.tier_name ?? "unknown"}`
                                : "—"}
                            </span>
                          </dd>
                        </div>
                        <div className="bg-paper px-3 py-2.5">
                          <dt className="text-meta text-ink-muted">Context</dt>
                          <dd className="tnum mt-1 font-mono text-note">
                            {machinePlan
                              ? `${machinePlan.ctx.toLocaleString()} tok`
                              : "—"}
                          </dd>
                        </div>
                        <div
                          title={memoryTitle(freeMark, currentTier)}
                          className={`px-3 py-2.5 ${bandBg(freeMark) || "bg-paper"}`}
                        >
                          <dt className="text-meta text-ink-muted">Memory free</dt>
                          <dd
                            className={`tnum mt-1 font-mono text-note ${bandText(freeMark)}`}
                          >
                            {settledFree !== null ? `${settledFree.toFixed(1)} GB` : "—"}
                          </dd>
                        </div>
                        <div
                          title={decodeTitle(speedMark, currentTier)}
                          className={`px-3 py-2.5 ${bandBg(speedMark) || "bg-paper"}`}
                        >
                          <dt className="text-meta text-ink-muted">Decode</dt>
                          <dd
                            className={`tnum mt-1 font-mono text-note ${bandText(speedMark)}`}
                          >
                            {settledDecode !== null
                              ? `${settledDecode.toFixed(0)} tok/s`
                              : "—"}
                          </dd>
                        </div>
                      </dl>

                      <p className="mt-8 text-meta text-ink-muted">Try</p>
                      <ul className="mt-1.5">
                        {SUGGESTIONS.map((suggestion) => (
                          <li
                            key={suggestion}
                            className="border-b border-line first:border-t"
                          >
                            <button
                              type="button"
                              onClick={() => void run(suggestion)}
                              className="w-full py-2.5 text-left text-body transition-colors hover:text-accent"
                            >
                              {suggestion}
                            </button>
                          </li>
                        ))}
                      </ul>
                    </div>
                  ) : (
                    <ol className="mx-auto min-w-0 max-w-2xl space-y-6">
                      {turns.map((item, index) => (
                        <li key={item.id} className="flex min-w-0 flex-col gap-1.5">
                          <div className="flex items-baseline justify-between gap-3">
                            <span className="font-mono text-meta text-ink-muted">
                              {item.role}
                            </span>
                            <span className="flex items-baseline gap-3">
                              {!busy &&
                                item.role === "user" &&
                                editing?.id !== item.id &&
                                splitFile(item.content).note.trim() !== "" && (
                                  <button
                                    type="button"
                                    onClick={() =>
                                      setEditing({
                                        id: item.id,
                                        text: splitFile(item.content).note,
                                      })
                                    }
                                    className="font-mono text-meta text-ink-muted transition-colors hover:text-ink"
                                  >
                                    edit
                                  </button>
                                )}
                              {!busy &&
                                item.role === "assistant" &&
                                item.content !== "" &&
                                index === turns.length - 1 && (
                                  <button
                                    type="button"
                                    onClick={() => void regenerate(index)}
                                    className="font-mono text-meta text-ink-muted transition-colors hover:text-ink"
                                  >
                                    regenerate
                                  </button>
                                )}
                              {item.role === "assistant" && item.content !== "" && (
                                <CopyButton text={item.content} />
                              )}
                              {item.at !== undefined && (
                                <span className="tnum font-mono text-meta text-ink-muted">
                                  {clock(item.at)}
                                </span>
                              )}
                            </span>
                          </div>
                          {item.thinking && (
                            <details className="mb-1 text-note leading-relaxed text-ink-soft">
                              <summary className="cursor-pointer font-mono text-meta select-none">
                                thinking
                              </summary>
                              <p className="mt-2 border-l border-line pl-3 whitespace-pre-wrap">
                                {item.thinking}
                              </p>
                            </details>
                          )}
                          {editing?.id === item.id ? (
                            <form
                              onSubmit={(event) => {
                                event.preventDefault();
                                void editAndResend(index, editing.text);
                              }}
                              className="pl-3.5"
                            >
                              <textarea
                                value={editing.text}
                                onChange={(event) =>
                                  setEditing({ id: item.id, text: event.target.value })
                                }
                                rows={3}
                                // biome-ignore lint/a11y/noAutofocus: the editor only exists because the user asked for it
                                autoFocus
                                className="w-full resize-y rounded-control border border-line bg-paper px-3 py-2 text-body leading-relaxed outline-none focus:border-accent/60"
                              />
                              <div className="mt-2 flex items-center gap-3">
                                <button
                                  type="submit"
                                  disabled={!editing.text.trim() || busy}
                                  className="h-8 rounded-key bg-accent px-3 text-note font-medium text-white transition-colors hover:bg-accent/90 disabled:opacity-40"
                                >
                                  Resend
                                </button>
                                <button
                                  type="button"
                                  onClick={() => setEditing(null)}
                                  className="text-note text-ink-muted transition-colors hover:text-ink"
                                >
                                  Cancel
                                </button>
                              </div>
                            </form>
                          ) : (
                            <div
                              className={
                                item.role === "user"
                                  ? "min-w-0 border-l border-line pl-3.5 text-body leading-relaxed"
                                  : "min-w-0 border-l border-accent/40 pl-3.5 text-body leading-relaxed"
                              }
                            >
                              {item.content ? (
                                item.role === "assistant" ? (
                                  <Markdown
                                    text={item.content}
                                    writing={
                                      phase === "streaming" && index === turns.length - 1
                                    }
                                  />
                                ) : (
                                  <UserFile
                                    content={item.content}
                                    open={openFile === item.id}
                                    busy={busy}
                                    onView={() =>
                                      setOpenFile((current) =>
                                        current === item.id ? null : item.id,
                                      )
                                    }
                                    onDelete={() => void removeFile(item)}
                                  />
                                )
                              ) : busy && index === turns.length - 1 ? (
                                // Waiting for the first token: a quiet spinner reads
                                // as "working" where three dots read as punctuation.
                                <span
                                  className="inline-flex items-center gap-2 align-middle"
                                  role="status"
                                >
                                  <span
                                    aria-hidden="true"
                                    className="size-3.5 animate-spin rounded-full border border-line border-t-accent motion-reduce:animate-none"
                                  />
                                  <span className="font-mono text-meta text-ink-muted">
                                    thinking
                                  </span>
                                </span>
                              ) : (
                                ""
                              )}
                            </div>
                          )}
                          {item.stopped && (
                            <p className="pl-3.5 font-mono text-meta text-ink-muted">
                              stopped by you
                            </p>
                          )}
                          {item.tools && item.tools.length > 0 && (
                            <ul className="flex flex-col gap-1 border-l border-line pl-3.5">
                              {item.tools.map((tool) => (
                                <li
                                  key={tool.id}
                                  className="font-mono text-meta text-ink-muted"
                                >
                                  tool · {tool.text}
                                </li>
                              ))}
                            </ul>
                          )}
                        </li>
                      ))}
                    </ol>
                  )}
                </div>

                {engine?.error && (
                  <div className="mx-6 mb-3 flex items-start gap-2 border border-line bg-surface px-4 py-2.5 text-note leading-relaxed">
                    <Lamp tone="warn" />
                    <span className="min-w-0 flex-1">{engine.error}</span>
                  </div>
                )}

                {trimmed && (
                  <p className="mx-6 mb-3 font-mono text-meta text-ink-muted">
                    {trimmed}
                  </p>
                )}

                {notice && (
                  <div className="mx-6 mb-3 flex items-start justify-between gap-4 border border-line bg-surface px-4 py-2.5 text-note leading-relaxed">
                    <span className="flex min-w-0 flex-1 items-start gap-2">
                      <Lamp tone="warn" />
                      <span className="shrink-0 font-mono text-meta text-warn">
                        {noticeLabel(notice.kind)}
                      </span>
                      <span className="min-w-0 flex-1">{notice.text}</span>
                    </span>
                    <button
                      type="button"
                      onClick={() => void dismissNotice()}
                      className="shrink-0 text-meta text-ink-muted transition-colors hover:text-ink"
                    >
                      Dismiss
                    </button>
                  </div>
                )}

                {/* A write never happens on its own: it waits here for a click. */}
                {approvals.map((ask) => (
                  <div key={ask.id} className="mx-6 mb-3">
                    <div className="mx-auto flex max-w-2xl flex-wrap items-center justify-between gap-3 border border-line bg-surface px-4 py-2.5 text-note leading-relaxed">
                      <span className="flex min-w-0 items-baseline gap-2">
                        <span className="shrink-0 font-mono text-meta text-ink-muted">
                          write
                        </span>
                        <span className="min-w-0 font-mono text-meta break-all">
                          {ask.text}
                        </span>
                      </span>
                      <span className="flex shrink-0 items-center gap-2">
                        <button
                          type="button"
                          onClick={() => void answerApproval(ask.id, false)}
                          className="h-7 rounded-key border border-line bg-paper px-2.5 text-note text-ink-soft transition-colors hover:text-ink"
                        >
                          Deny
                        </button>
                        <button
                          type="button"
                          onClick={() => void answerApproval(ask.id, true)}
                          className="h-7 rounded-key bg-accent px-2.5 text-note font-medium text-white transition-colors hover:bg-accent/90"
                        >
                          Allow
                        </button>
                      </span>
                    </div>
                  </div>
                ))}

                {error && (
                  <div className="mx-6 mb-3">
                    <div className="mx-auto max-w-2xl">
                      <ErrorNote
                        key={error}
                        text={error}
                        actions={errorActions}
                        onDismiss={() => setError(null)}
                      />
                    </div>
                  </div>
                )}

                {/* The composer is its own form: Cloud settings contains forms
                  too, and nested forms are invalid HTML that makes Enter in a
                  key field submit the chat as well. */}
                <div className="border-t border-line px-6 py-4">
                  <div className="mx-auto max-w-2xl rounded-panel border border-line bg-surface p-2 transition-colors focus-within:border-accent/50">
                    {attachment && (
                      <div className="mb-1.5 flex items-start gap-2 px-1">
                        <FileTile name={attachment.name} />
                        <button
                          type="button"
                          onClick={() => setAttachment(null)}
                          className="shrink-0 pt-1 font-mono text-meta text-ink-muted transition-colors hover:text-ink"
                        >
                          Remove
                        </button>
                      </div>
                    )}
                    <form
                      onSubmit={(event) => {
                        event.preventDefault();
                        sendDraft();
                      }}
                      className="flex items-end gap-2"
                    >
                      <button
                        type="button"
                        onClick={() => void doPickAttachment()}
                        disabled={picking || busy}
                        title={`Attach a text file (up to ${attachKib} KiB)`}
                        aria-label={`Attach a text file (up to ${attachKib} KiB)`}
                        className="flex size-9 shrink-0 items-center justify-center rounded-key border border-line bg-paper text-ink-muted transition-colors hover:border-ink-muted/50 hover:text-ink disabled:opacity-40"
                      >
                        <svg
                          viewBox="0 0 24 24"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="1.6"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          aria-hidden="true"
                          className="size-4"
                        >
                          <path d="M21.4 11.1 12.2 20.3a6 6 0 0 1-8.5-8.5l9.2-9.2a4 4 0 0 1 5.7 5.7l-9.2 9.2a2 2 0 0 1-2.8-2.8l8.5-8.5" />
                        </svg>
                      </button>
                      <textarea
                        value={draft}
                        onChange={(event) => setDraft(event.target.value)}
                        onKeyDown={(event) => {
                          if (event.key === "Enter" && !event.shiftKey) {
                            event.preventDefault();
                            sendDraft();
                          }
                        }}
                        rows={1}
                        // biome-ignore lint/a11y/noAutofocus: the composer is where typing goes
                        autoFocus
                        placeholder="Message"
                        title="Enter to send, Shift+Enter for a new line, Esc stops the reply, or press the paperclip to attach a text file"
                        className="max-h-40 min-h-10 flex-1 resize-none rounded-key bg-transparent px-2.5 py-2 text-body leading-relaxed outline-none placeholder:text-ink-muted"
                      />
                      {phase === "streaming" ? (
                        <button
                          type="button"
                          onClick={() => void stopGeneration()}
                          className="h-9 shrink-0 rounded-key border border-line bg-paper px-3 text-note font-medium text-ink-soft transition-colors hover:border-ink-muted/50 hover:text-ink"
                        >
                          Stop
                        </button>
                      ) : (
                        <button
                          type="submit"
                          disabled={
                            (!draft.trim() && !attachment) ||
                            busy ||
                            (cloudArmed && Boolean(cloud?.pricing) && cloudPrice === null)
                          }
                          className="h-9 shrink-0 rounded-key bg-accent px-3 text-note font-medium text-white transition-colors hover:bg-accent/90 disabled:opacity-40"
                        >
                          {cloudArmed ? "Send to cloud" : "Send"}
                        </button>
                      )}
                    </form>
                    {/* One row on purpose: the footer must not grow when cloud is
                    armed, or the composer jumps as the scope line appears. */}
                    <div className="mt-1.5 flex items-center justify-between gap-x-6 px-1 font-mono text-meta text-ink-soft">
                      <div className="flex min-w-0 flex-1 items-center gap-x-5">
                        <label className="flex min-w-0 shrink items-center gap-2">
                          <select
                            aria-label="Model"
                            value={
                              cloudArmed && cloudChoice ? CLOUD_CHOICE : currentModel
                            }
                            onChange={(event) => void doPickModel(event.target.value)}
                            disabled={busy || (modelChoices.length === 0 && !cloudChoice)}
                            className="h-7 min-w-0 max-w-[13rem] truncate rounded-key border border-line bg-surface px-2 font-mono text-meta text-ink outline-none focus:border-accent/60 disabled:opacity-50"
                          >
                            {!modelKnown && (
                              <option value={currentModel} disabled={currentModel === ""}>
                                {currentModel
                                  ? `${currentModel.replace(/^ollama:/, "")} · current`
                                  : modelChoices.length > 0
                                    ? "choose one"
                                    : "no model installed"}
                              </option>
                            )}
                            {modelGroups.map((group) => (
                              <optgroup key={group} label={group}>
                                {modelChoices
                                  .filter((choice) => choice.group === group)
                                  .map((choice) => (
                                    <option
                                      key={choice.id}
                                      value={choice.id}
                                      disabled={choice.blocked}
                                    >
                                      {choice.label} · {choice.meta}
                                      {choice.mark ? ` · ${choice.mark}` : ""}
                                    </option>
                                  ))}
                              </optgroup>
                            ))}
                            {cloudChoice && (
                              <optgroup label="Cloud">
                                <option value={CLOUD_CHOICE}>
                                  {cloudChoice.label} · {cloudChoice.model} · cloud
                                </option>
                              </optgroup>
                            )}
                          </select>
                        </label>
                        {cloud && (
                          <CloudControl
                            status={cloud}
                            armed={cloudArmed}
                            busy={busy}
                            scope={cloudScope}
                            estimate={cloudEstimate}
                            priceError={cloudPriceError}
                            onArm={armCloud}
                            onOpenSettings={() => setView("settings")}
                          />
                        )}
                      </div>
                      <span className="flex shrink-0 items-center gap-4">
                        {!isDesktop && (
                          <span className="text-ink-muted">browser demo</span>
                        )}
                        <span className="flex items-baseline gap-1.5">
                          <span className="text-ink-muted">decode</span>
                          <span className="tnum text-ink">
                            {settledRate !== null
                              ? `${settledRate.toFixed(1)} tok/s`
                              : "—"}
                          </span>
                        </span>
                      </span>
                    </div>
                  </div>
                </div>
              </main>
            </div>
          ) : (
            <div className="min-h-0 flex-1 overflow-y-auto">
              {view === "machine" && (
                <ThisMachine
                  hardware={hardware}
                  engine={engine}
                  telemetry={telemetry}
                  demo={!isDesktop}
                />
              )}
              {view === "plan" && (
                <PlanView hardware={hardware} engine={engine} models={models} />
              )}
              {view === "settings" && (
                <SettingsView
                  hardware={hardware}
                  engine={engine}
                  settings={settings}
                  choices={modelChoices.map(({ id, label, meta, mark, blocked }) => ({
                    id,
                    label,
                    meta,
                    mark,
                    blocked,
                  }))}
                  store={store}
                  apiKeys={apiKeys}
                  cloud={cloud}
                  cloudPrice={cloudPrice}
                  cloudPriceError={cloudPriceError}
                  cloudEstimate={cloudEstimate}
                  cloudScope={cloudScope}
                  busy={busy}
                  toolRoots={toolRoots}
                  toolCalls={toolCalls}
                  onAddRoot={addRoot}
                  onRemoveRoot={removeRoot}
                  onDefaultModel={(id) => void doSetDefault(id)}
                  onAutoLoad={(on) => void doAutoLoad(on)}
                  onRunInBackground={(on) => void doRunInBackground(on)}
                  onAutostart={(on) => void doAutostart(on)}
                  onToggleEngine={() => void toggleEngine()}
                  packs={packs}
                  packProgress={packProgress}
                  onInstallPack={doInstallPack}
                  onPack={doPack}
                  onLocalApi={(on) => void doLocalApi(on)}
                  onCreateKey={doCreateKey}
                  onDeleteKey={doDeleteKey}
                  onCloudScope={setCloudScope}
                  onRetryPrice={() => void loadCloudPrice()}
                  onSaveKey={saveCloudKey}
                  onClearKey={clearCloudKey}
                  onProvider={saveCloudProvider}
                  onBudget={saveCloudBudget}
                />
              )}
              {view === "help" && <HelpView />}
              {view === "models" && (
                <ModelsView
                  models={models}
                  ollama={ollama}
                  local={local}
                  hardware={hardware}
                  engine={engine}
                  busy={busy}
                  progress={progress}
                  defaultModel={settings?.default_model ?? null}
                  autoLoad={settings?.auto_load ?? false}
                  writing={phase === "streaming"}
                  onDownload={(id) => void doDownload(id)}
                  onSelect={(id) => void doSelect(id)}
                  onRefresh={rescan}
                  onSetDefault={(id) => void doSetDefault(id)}
                  onDelete={(id) => void doDeleteModel(id)}
                  onAutoLoad={(on) => void doAutoLoad(on)}
                  onHfDownload={(file) => void doHfDownload(file)}
                  onAddLocal={doAddLocal}
                  onRemoveLocal={(id) => void doRemoveLocal(id)}
                />
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
