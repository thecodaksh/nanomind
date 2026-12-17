import type { FormEvent, ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import BuiltBy from "../components/BuiltBy";
import CloudSettings from "../components/CloudSettings";
import CopyButton from "../components/CopyButton";
import Switch from "../components/Switch";
import { checkUpdate, openRelease, type UpdateNotice } from "../lib/api";
import type {
  ApiKey,
  CloudPrice,
  CloudScope,
  CloudStatus,
  EngineStatus,
  Hardware,
  ModelProgress,
  ModelSettings,
  PackStatus,
  StoreStatus,
  ToolAudit,
} from "../lib/types";

type Choice = {
  id: string;
  label: string;
  meta: string;
  mark: string | null;
  blocked: boolean;
};

const SECTIONS = [
  { id: "engine", label: "Engine" },
  { id: "local-api", label: "Local API" },
  { id: "files", label: "File access" },
  { id: "cloud", label: "Cloud" },
  { id: "storage", label: "Storage" },
  { id: "privacy", label: "Privacy" },
] as const;

/** A card with the section's title above it; every section is the same shape. */
function Section({
  id,
  title,
  note,
  children,
}: {
  id: string;
  title: string;
  note?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section id={id} className="scroll-mt-6">
      <h2 className="text-body font-medium">{title}</h2>
      <div className="mt-3 rounded-panel border border-line bg-surface">{children}</div>
      {note && <p className="mt-2 text-meta leading-relaxed text-ink-muted">{note}</p>}
    </section>
  );
}

/** Label and explanation on the left, one control on the right. */
function Row({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 px-4 py-3">
      <div className="min-w-0">
        <p className="text-note">{label}</p>
        {hint && (
          <p className="mt-0.5 max-w-[46ch] text-meta leading-relaxed text-ink-muted">
            {hint}
          </p>
        )}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

/** A reading, not a control: label on the left, mono value on the right. */
function InfoRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-6 px-4 py-2.5">
      <dt className="shrink-0 text-note text-ink-muted">{label}</dt>
      <dd className="tnum max-w-[70%] text-right font-mono text-note break-words">
        {value}
      </dd>
    </div>
  );
}

/** The last characters are enough to tell two keys apart on screen. */
function maskKey(key: string): string {
  if (!key) return "not readable";
  return `${key.slice(0, 3)}…${key.slice(-4)}`;
}

/**
 * Settings: the things that outlive one message. The chat footer keeps the
 * per-message switch; startup, cloud and storage choices live here.
 */
export default function Settings({
  hardware,
  engine,
  settings,
  choices,
  store,
  apiKeys,
  cloud,
  cloudPrice,
  cloudPriceError,
  cloudEstimate,
  cloudScope,
  busy,
  toolRoots,
  toolCalls,
  onAddRoot,
  onRemoveRoot,
  onDefaultModel,
  onAutoLoad,
  onRunInBackground,
  onAutostart,
  onToggleEngine,
  packs,
  packProgress,
  onInstallPack,
  onPack,
  onLocalApi,
  onCreateKey,
  onDeleteKey,
  onCloudScope,
  onRetryPrice,
  onSaveKey,
  onClearKey,
  onProvider,
  onBudget,
}: {
  hardware: Hardware | null;
  engine: EngineStatus | null;
  settings: ModelSettings | null;
  choices: Choice[];
  store: StoreStatus | null;
  apiKeys: ApiKey[];
  cloud: CloudStatus | null;
  cloudPrice: CloudPrice | null;
  cloudPriceError: string | null;
  cloudEstimate: number | null;
  cloudScope: CloudScope;
  busy: boolean;
  toolRoots: string[];
  toolCalls: ToolAudit[];
  onAddRoot: (path: string) => Promise<void>;
  onRemoveRoot: (path: string) => Promise<void>;
  onDefaultModel: (id: string | null) => void;
  onAutoLoad: (on: boolean) => void;
  onRunInBackground: (on: boolean) => void;
  onAutostart: (on: boolean) => void;
  onToggleEngine: () => void;
  packs: PackStatus[];
  packProgress: { id: string; event: ModelProgress } | null;
  onInstallPack: (id: string) => Promise<void>;
  onPack: (id: string, on: boolean) => Promise<void>;
  onLocalApi: (on: boolean) => void;
  onCreateKey: (name: string) => Promise<void>;
  onDeleteKey: (id: string) => Promise<void>;
  onCloudScope: (scope: CloudScope) => void;
  onRetryPrice: () => void;
  onSaveKey: (key: string) => Promise<void>;
  onClearKey: () => Promise<void>;
  onProvider: (id: string, baseUrl?: string, model?: string) => Promise<void>;
  onBudget: (budget: number) => Promise<void>;
}) {
  const selected = settings?.default_model ?? "";
  const [rootDraft, setRootDraft] = useState("");
  const [addingRoot, setAddingRoot] = useState(false);
  const [rootError, setRootError] = useState<string | null>(null);
  const [keyName, setKeyName] = useState("");
  const [creatingKey, setCreatingKey] = useState(false);
  const [keyError, setKeyError] = useState<string | null>(null);
  const [packBusy, setPackBusy] = useState(false);
  const [packError, setPackError] = useState<string | null>(null);
  const [active, setActive] = useState<string>("engine");
  const [update, setUpdate] = useState<UpdateNotice | null>(null);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let cancel = false;
    void checkUpdate().then((notice) => {
      if (!cancel) setUpdate(notice);
    });
    return () => {
      cancel = true;
    };
  }, []);

  // The index follows the scroll position: the last section whose top has
  // passed the reading line wins, and the end of the page always selects the
  // final section (it can be too short to ever reach that line).
  useEffect(() => {
    const scroller = root.current?.parentElement;
    if (!scroller) return;

    const update = () => {
      const line = scroller.getBoundingClientRect().top + 120;
      let current: string = SECTIONS[0]?.id ?? "engine";
      for (const section of SECTIONS) {
        const element = document.getElementById(section.id);
        if (element && element.getBoundingClientRect().top <= line) current = section.id;
      }
      const last = SECTIONS[SECTIONS.length - 1];
      if (
        last &&
        scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 8
      ) {
        current = last.id;
      }
      setActive(current);
    };
    scroller.addEventListener("scroll", update, { passive: true });
    update();
    return () => scroller.removeEventListener("scroll", update);
  }, []);

  /** A running Local API keeps its key list, so changes wait for a stop. */
  const keysLocked = Boolean(engine?.local_api && engine.running);

  // Pack rows matter on a machine whose plan wants a GPU, or once a pack is
  // already on disk. Both packs are opt-in.
  const gpuPlan = Boolean(
    hardware && (hardware.backend === "vulkan" || hardware.backend === "cuda"),
  );
  const visiblePacks = packs.filter((pack) => gpuPlan || pack.installed || pack.active);
  const packPercent =
    packProgress && packProgress.event.total > 0
      ? Math.min(
          100,
          Math.floor((packProgress.event.done / packProgress.event.total) * 100),
        )
      : 0;

  const downloadPack = async (id: string) => {
    if (packBusy) return;
    setPackBusy(true);
    setPackError(null);
    try {
      await onInstallPack(id);
    } catch (cause) {
      setPackError(String(cause));
    } finally {
      setPackBusy(false);
    }
  };

  const togglePack = async (id: string, on: boolean) => {
    setPackError(null);
    try {
      await onPack(id, on);
    } catch (cause) {
      setPackError(String(cause));
    }
  };

  const addKey = async (event: FormEvent) => {
    event.preventDefault();
    const name = keyName.trim();
    if (!name || creatingKey) return;
    setCreatingKey(true);
    setKeyError(null);
    try {
      await onCreateKey(name);
      setKeyName("");
    } catch (cause) {
      setKeyError(String(cause));
    } finally {
      setCreatingKey(false);
    }
  };

  const removeKey = async (id: string) => {
    setKeyError(null);
    try {
      await onDeleteKey(id);
    } catch (cause) {
      setKeyError(String(cause));
    }
  };

  const addRoot = async (event: FormEvent) => {
    event.preventDefault();
    if (addingRoot) return;
    setAddingRoot(true);
    setRootError(null);
    try {
      await onAddRoot(rootDraft);
      setRootDraft("");
    } catch (cause) {
      setRootError(String(cause));
    } finally {
      setAddingRoot(false);
    }
  };

  return (
    <div ref={root} className="mx-auto flex w-full max-w-5xl gap-12 px-8 py-10">
      <aside className="sticky top-6 hidden w-36 shrink-0 self-start md:block">
        <nav aria-label="Settings sections" className="flex flex-col gap-0.5">
          {SECTIONS.map((section) => (
            <button
              key={section.id}
              type="button"
              onClick={() => {
                setActive(section.id);
                document.getElementById(section.id)?.scrollIntoView({ block: "start" });
              }}
              aria-current={active === section.id ? "true" : undefined}
              className={`rounded-key px-2.5 py-1.5 text-left text-note transition-colors ${
                active === section.id
                  ? "bg-surface text-ink"
                  : "text-ink-muted hover:bg-surface hover:text-ink"
              }`}
            >
              {section.label}
            </button>
          ))}
        </nav>
      </aside>

      <div className="min-w-0 flex-1">
        <h1 className="text-title font-medium tracking-[-0.01em]">Settings</h1>
        <p className="mt-1 text-note text-ink-soft">
          {hardware ? `T${hardware.tier} · ${hardware.summary}` : "Reading hardware…"}
        </p>

        {update && (
          <div className="mt-6 flex flex-wrap items-center justify-between gap-3 rounded-panel border border-line bg-surface px-4 py-3">
            <div className="min-w-0">
              <p className="text-note">NanoMind {update.version} is available.</p>
              {update.notes && (
                <p className="mt-1 text-meta leading-relaxed text-ink-muted">
                  {update.notes}
                </p>
              )}
            </div>
            <button
              type="button"
              onClick={() => void openRelease(update.url)}
              className="h-8 shrink-0 rounded-control border border-line bg-paper px-3 text-note transition-colors hover:border-ink-muted/50"
            >
              Download
            </button>
          </div>
        )}

        <div className="mt-8 flex flex-col gap-8">
          <Section id="engine" title="Engine">
            <div className="divide-y divide-line">
              <Row
                label="Default model"
                hint="Also the engine's selection; it loads the next time the engine starts. Ollama models are used in place, never copied."
              >
                <select
                  value={selected}
                  onChange={(event) => onDefaultModel(event.target.value || null)}
                  disabled={busy}
                  className="h-8 w-64 max-w-full rounded-key border border-line bg-paper px-2 font-mono text-meta text-ink outline-none focus:border-accent/60 disabled:opacity-50"
                >
                  <option value="">automatic — best installed model</option>
                  {choices.map((choice) => (
                    <option key={choice.id} value={choice.id} disabled={choice.blocked}>
                      {choice.label} · {choice.meta}
                      {choice.mark ? ` · ${choice.mark}` : ""}
                    </option>
                  ))}
                </select>
              </Row>

              <Row
                label="Load the default model on open"
                hint="Costs memory as soon as the window appears; off means the engine waits for the first message."
              >
                <Switch
                  checked={settings?.auto_load ?? false}
                  onChange={onAutoLoad}
                  label="Load the default model on open"
                />
              </Row>

              <Row
                label="Keep running in the tray"
                hint="Closing the window hides it instead of quitting, so the loaded model and the Local API stay up for MCP and CLI clients. Quit in the tray ends the app."
              >
                <Switch
                  checked={settings?.run_in_background ?? false}
                  onChange={onRunInBackground}
                  label="Keep running in the tray"
                />
              </Row>

              <Row
                label="Start with Windows"
                hint="Opens NanoMind in the tray when you sign in, with no window. Windows per-user Run key; the uninstaller removes the entry."
              >
                <Switch
                  checked={settings?.autostart ?? false}
                  onChange={onAutostart}
                  label="Start with Windows"
                />
              </Row>

              <Row
                label="Engine"
                hint={
                  engine?.ready
                    ? `${engine.model.replace(/^ollama:/, "")} on ${engine.backend}`
                    : (engine?.error ?? "not loaded")
                }
              >
                <button
                  type="button"
                  onClick={onToggleEngine}
                  className="h-8 rounded-control border border-line bg-paper px-3 text-note transition-colors hover:border-ink-muted/50"
                >
                  {engine?.ready ? "Stop engine" : "Start engine"}
                </button>
              </Row>

              {visiblePacks.map((pack) => {
                const packMb = Math.round(pack.bytes / (1024 * 1024));
                const downloading = packProgress?.id === pack.id;
                return (
                  <Row
                    key={pack.id}
                    label={`${pack.label} engine pack`}
                    hint={
                      pack.active
                        ? `On: the next engine start uses the downloaded ${pack.tag} ${pack.label} build (${packMb} MB, SHA-256 checked).`
                        : pack.installed
                          ? `Downloaded ${pack.tag} (${packMb} MB, SHA-256 checked). Turn on to serve on the ${pack.label} GPU backend.`
                          : pack.id === "cuda"
                            ? `Optional download of llama.cpp ${pack.tag} for Windows with CUDA 12.4 (about 780 MB; engine and runtime archives). Needs an NVIDIA card. SHA-256 is checked before use.`
                            : `Optional download of llama.cpp ${pack.tag} for Windows with Vulkan (about 30 MB). SHA-256 is checked before use.`
                    }
                  >
                    <div className="flex shrink-0 items-center gap-3">
                      {pack.installed && (
                        <Switch
                          checked={pack.active}
                          onChange={(on) => void togglePack(pack.id, on)}
                          disabled={Boolean(engine?.running)}
                          label={`Use the ${pack.label} pack`}
                        />
                      )}
                      <button
                        type="button"
                        onClick={() => void downloadPack(pack.id)}
                        disabled={Boolean(engine?.running) || packBusy}
                        className="h-8 rounded-control border border-line bg-paper px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
                      >
                        {downloading
                          ? `${packPercent}%`
                          : pack.installed
                            ? "Download again"
                            : "Download pack"}
                      </button>
                    </div>
                  </Row>
                );
              })}
              {packError && (
                <p className="px-4 py-3 text-meta leading-relaxed text-danger">
                  {packError}
                </p>
              )}
            </div>
          </Section>

          <Section id="local-api" title="Local API">
            <div className="divide-y divide-line">
              <Row
                label="Let other programs on this PC use the loaded model"
                hint={
                  engine?.local_api && engine.local_api_url
                    ? `OpenAI-compatible base URL ${engine.local_api_url}`
                    : "Turning this on needs a stopped engine, because the port is chosen when it starts."
                }
              >
                <Switch
                  checked={engine?.local_api ?? false}
                  onChange={onLocalApi}
                  disabled={!engine || engine.running}
                  label="Let other programs on this PC use the loaded model"
                />
              </Row>
              <p className="px-4 py-3 text-meta leading-relaxed text-ink-muted">
                {engine?.local_api && engine.local_api_url
                  ? apiKeys.length > 0
                    ? `${apiKeys.length} key${apiKeys.length === 1 ? "" : "s"}: a client must send one. NanoMind's own chat keeps working.`
                    : "No key: any program running as you can use the model while this is on."
                  : "Off: the engine stays private to NanoMind on a random port with a per-session key."}
              </p>

              <div className="px-4 py-3">
                <div className="flex items-baseline justify-between gap-3">
                  <p className="text-note">API keys</p>
                  <span className="tnum text-meta text-ink-muted">
                    {apiKeys.length === 0 ? "none" : `${apiKeys.length} of 20`}
                  </span>
                </div>
                <p className="mt-1 text-meta leading-relaxed text-ink-muted">
                  With at least one key, a client must send{" "}
                  <span className="font-mono">Authorization: Bearer &lt;key&gt;</span>.
                  Keys take effect the next time the engine starts.
                </p>

                {apiKeys.length > 0 && (
                  <ul className="mt-3 divide-y divide-line border-y border-line">
                    {apiKeys.map((key) => (
                      <li
                        key={key.id}
                        className="flex flex-wrap items-center gap-x-4 gap-y-1 py-2"
                      >
                        <div className="min-w-0 flex-1">
                          <p className="truncate text-note">{key.name}</p>
                          <p className="mt-0.5 font-mono text-meta text-ink-muted">
                            {maskKey(key.key)} ·{" "}
                            {new Date(key.created_at * 1000).toLocaleDateString(
                              undefined,
                              {
                                year: "numeric",
                                month: "short",
                                day: "numeric",
                              },
                            )}
                          </p>
                        </div>
                        {key.key && <CopyButton text={key.key} />}
                        <button
                          type="button"
                          onClick={() => void removeKey(key.id)}
                          disabled={keysLocked}
                          className="shrink-0 text-meta text-ink-muted transition-colors hover:text-danger disabled:opacity-40"
                        >
                          remove
                        </button>
                      </li>
                    ))}
                  </ul>
                )}

                <form
                  onSubmit={(event) => void addKey(event)}
                  className="mt-3 flex flex-wrap items-center gap-2"
                >
                  <input
                    type="text"
                    value={keyName}
                    onChange={(event) => setKeyName(event.target.value)}
                    placeholder="Key name, e.g. Cursor"
                    autoComplete="off"
                    spellCheck={false}
                    disabled={keysLocked}
                    className="h-8 min-w-0 flex-1 rounded-key border border-line bg-paper px-2.5 text-meta outline-none focus:border-accent/60 disabled:opacity-40"
                  />
                  <button
                    type="submit"
                    disabled={!keyName.trim() || creatingKey || keysLocked}
                    className="h-8 shrink-0 rounded-control border border-line bg-paper px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
                  >
                    {creatingKey ? "Creating" : "Create key"}
                  </button>
                </form>

                {keysLocked && (
                  <p className="mt-2 text-meta leading-relaxed text-ink-muted">
                    Stop the engine to add or remove a key.
                  </p>
                )}
                {keyError && (
                  <p className="mt-2 text-meta leading-relaxed text-danger">{keyError}</p>
                )}
                {apiKeys.length === 0 && !keyError && (
                  <p className="mt-2 text-meta leading-relaxed text-ink-muted">
                    No key yet. Add one to require a key from every client.
                  </p>
                )}
              </div>
            </div>
          </Section>

          <Section id="files" title="File access">
            <div className="divide-y divide-line">
              <div className="px-4 py-3">
                {toolRoots.length > 0 ? (
                  <ul className="flex flex-col gap-2">
                    {toolRoots.map((root) => (
                      <li
                        key={root}
                        className="flex items-baseline justify-between gap-3"
                      >
                        <span className="min-w-0 font-mono text-meta break-all text-ink-soft">
                          {root}
                        </span>
                        <button
                          type="button"
                          onClick={() => void onRemoveRoot(root)}
                          className="shrink-0 text-meta text-ink-muted transition-colors hover:text-danger"
                        >
                          Remove
                        </button>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p className="text-note text-ink-soft">
                    No folder is allowed, so the model has no file tools.
                  </p>
                )}

                <form
                  onSubmit={(event) => void addRoot(event)}
                  className="mt-3 flex flex-wrap items-center gap-2"
                >
                  <input
                    type="text"
                    value={rootDraft}
                    onChange={(event) => setRootDraft(event.target.value)}
                    placeholder="C:\Users\you\Documents\notes"
                    autoComplete="off"
                    spellCheck={false}
                    className="h-8 min-w-0 flex-1 rounded-key border border-line bg-paper px-2.5 font-mono text-meta outline-none focus:border-accent/60"
                  />
                  <button
                    type="submit"
                    disabled={!rootDraft.trim() || addingRoot}
                    className="h-8 shrink-0 rounded-control border border-line bg-paper px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
                  >
                    {addingRoot ? "Adding" : "Add folder"}
                  </button>
                </form>
                {rootError && (
                  <p className="mt-2 text-meta leading-relaxed text-danger">
                    {rootError}
                  </p>
                )}
              </div>

              <p className="px-4 py-3 text-meta leading-relaxed text-ink-muted">
                Only while a local model answers:{" "}
                <span className="font-mono">list_files</span>,{" "}
                <span className="font-mono">read_file</span> and{" "}
                <span className="font-mono">search_files</span>, at most 32 KiB a file,
                inside these folders. <span className="font-mono">write_file</span>{" "}
                creates or replaces a text file up to 64 KiB and{" "}
                <span className="font-mono">make_folder</span> creates one folder, but
                only after you press Allow in the chat, and a replaced file's previous
                version is copied to{" "}
                <span className="font-mono">%APPDATA%\NanoMind\trash</span> first. A path
                that climbs out with <span className="font-mono">..</span> is refused.
                Nothing is deleted, renamed or run.
              </p>

              {toolCalls.length > 0 && (
                <dl>
                  {toolCalls.slice(0, 5).map((call) => (
                    <div
                      key={`${call.at}-${call.tool}-${call.detail}`}
                      className="flex items-baseline justify-between gap-6 px-4 py-1.5"
                    >
                      <dt className="tnum shrink-0 font-mono text-meta text-ink-muted">
                        {new Date(call.at * 1000).toLocaleTimeString([], {
                          hour: "2-digit",
                          minute: "2-digit",
                        })}
                      </dt>
                      <dd
                        className={`min-w-0 truncate text-right font-mono text-meta ${
                          call.ok ? "text-ink-soft" : "text-danger"
                        }`}
                      >
                        {call.tool} · {call.detail}
                      </dd>
                    </div>
                  ))}
                </dl>
              )}
            </div>
          </Section>

          <Section id="cloud" title="Cloud">
            {cloud ? (
              <CloudSettings
                status={cloud}
                price={cloudPrice}
                priceError={cloudPriceError}
                estimate={cloudEstimate}
                scope={cloudScope}
                onScope={onCloudScope}
                onRetryPrice={onRetryPrice}
                onSaveKey={onSaveKey}
                onClearKey={onClearKey}
                onProvider={onProvider}
                onBudget={onBudget}
              />
            ) : (
              <p className="px-4 py-3 text-note text-ink-soft">Reading cloud settings…</p>
            )}
          </Section>

          <Section
            id="storage"
            title="Storage"
            note="Chat history is written on this machine only, encrypted at rest with a random key kept in Credential Manager. Deleting a conversation removes it and truncates the write-ahead log."
          >
            {store ? (
              <dl className="divide-y divide-line">
                <InfoRow label="Database" value={store.path} />
                <InfoRow label="Encryption" value={store.scheme} />
                <InfoRow label="Conversations" value={String(store.conversations)} />
                <InfoRow label="Messages" value={String(store.messages)} />
              </dl>
            ) : (
              <p className="px-4 py-3 text-note text-ink-soft">Reading storage…</p>
            )}
          </Section>

          <Section id="privacy" title="Privacy">
            <p className="px-4 py-3 text-note leading-relaxed text-ink-soft">
              No telemetry and no account. Nothing is polled on a timer. Opening Settings
              reads the public GitHub release list once and sends nothing about this
              machine. The app does not download or install an update. Local replies never
              leave the machine. A cloud reply happens only when Cloud is ticked in the
              chat footer; the tick stays on until you clear it, and the footer shows the
              provider, what it will see and, where the provider publishes prices, the
              worst-case cost before you send.
            </p>
            {engine && (
              <dl className="divide-y divide-line border-t border-line">
                <InfoRow label="Port" value={engine.ready ? String(engine.port) : "—"} />
                <InfoRow label="Tier plan" value={engine.planned_backend} />
                <InfoRow label="Serving" value={engine.running ? engine.backend : "—"} />
              </dl>
            )}
          </Section>
        </div>
        <div className="mt-10">
          <BuiltBy />
        </div>
      </div>
    </div>
  );
}
