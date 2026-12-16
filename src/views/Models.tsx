import { type ReactNode, useEffect, useState } from "react";
import HfBrowser from "../components/HfBrowser";
import { Chat, Chevron, Code, Think, Tools, Vision } from "../components/icons";
import Lamp from "../components/Lamp";
import LocalFiles from "../components/LocalFiles";
import Switch from "../components/Switch";
import { fileFits, planFits } from "../lib/fit";
import type {
  EngineStatus,
  Hardware,
  HfFile,
  LocalModel,
  ModelEntry,
  ModelProgress,
  OllamaModel,
} from "../lib/types";

const GIB = 1_073_741_824;

function gb(bytes: number): string {
  return (bytes / GIB).toFixed(2);
}

/** One icon and one word per thing a model is for. */
const CAPS: Record<
  string,
  { label: string; Icon: (props: { className?: string }) => ReactNode }
> = {
  chat: { label: "chat", Icon: Chat },
  think: { label: "thinking", Icon: Think },
  code: { label: "code", Icon: Code },
  vision: { label: "images", Icon: Vision },
  tools: { label: "tools", Icon: Tools },
};

function CapTag({ cap }: { cap: string }) {
  const entry = CAPS[cap];
  if (!entry) return null;
  return (
    <span className="flex items-center gap-1">
      <entry.Icon className="size-4" />
      {entry.label}
    </span>
  );
}

function ProgressBar({ event }: { event: ModelProgress }) {
  const pct = event.total > 0 ? Math.min(100, (event.done / event.total) * 100) : 0;
  return (
    <div className="mt-2 pl-6">
      <div className="relative h-0.5 w-full overflow-hidden bg-line">
        <div
          className="absolute inset-0 origin-left bg-accent transition-transform duration-200"
          style={{ transform: `scaleX(${pct / 100})` }}
        />
      </div>
      <p className="tnum mt-2 font-mono text-meta text-ink-muted">
        {gb(event.done)} / {gb(event.total)} GB · {pct.toFixed(0)} %
      </p>
    </div>
  );
}

function Action({
  label,
  onClick,
  disabled,
}: {
  label: string;
  onClick: () => void;
  disabled: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className="h-7 shrink-0 rounded-control border border-line bg-surface px-2.5 text-meta transition-colors hover:border-ink-muted/50 disabled:opacity-40"
    >
      {label}
    </button>
  );
}

function Meta({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt className="text-ink-muted">{label}</dt>
      <dd className="font-mono break-words">{value}</dd>
    </>
  );
}

function Actions({
  active,
  isDefault,
  running,
  busy,
  confirming,
  held,
  onUse,
  onDefault,
  onDelete,
}: {
  active: boolean;
  isDefault: boolean;
  running: boolean;
  busy: boolean;
  confirming: boolean;
  /** This plan will not load the model. Use and default stay off; delete stays. */
  held: boolean;
  onUse: () => void;
  onDefault: () => void;
  onDelete?: () => void;
}) {
  return (
    <div className="flex shrink-0 items-start gap-2.5 pt-0.5">
      {isDefault ? (
        <span className="flex h-7 items-center font-mono text-meta text-ink">
          default
        </span>
      ) : (
        <button
          type="button"
          onClick={onDefault}
          disabled={busy || held}
          className="h-7 text-meta text-ink-muted transition-colors hover:text-ink disabled:opacity-40"
        >
          make default
        </button>
      )}
      {onDelete && (
        <button
          type="button"
          onClick={onDelete}
          disabled={busy || (running && active)}
          title={
            running && active ? "Stop the engine before deleting this model" : undefined
          }
          className={`h-7 text-meta transition-colors disabled:opacity-40 ${
            confirming ? "text-danger" : "text-ink-muted hover:text-danger"
          }`}
        >
          {confirming ? "confirm delete" : "delete"}
        </button>
      )}
      {active ? (
        <span className="flex h-7 items-center font-mono text-meta text-accent">
          in use
        </span>
      ) : (
        <Action label="use" onClick={onUse} disabled={busy || held} />
      )}
    </div>
  );
}

/**
 * The models page: every model NanoMind supports, from the pinned Hugging Face
 * catalog and from the Ollama store on this machine, with the full detail of
 * each entry one click away.
 */
export default function ModelsView({
  models,
  ollama,
  local,
  hardware,
  engine,
  busy,
  progress,
  defaultModel,
  autoLoad,
  writing = false,
  onDownload,
  onSelect,
  onRefresh,
  onSetDefault,
  onDelete,
  onAutoLoad,
  onHfDownload,
  onAddLocal,
  onRemoveLocal,
}: {
  models: ModelEntry[];
  ollama: OllamaModel[];
  local: LocalModel[];
  hardware: Hardware | null;
  engine: EngineStatus | null;
  busy: boolean;
  progress: Record<string, ModelProgress>;
  defaultModel: string | null;
  autoLoad: boolean;
  /** A reply is being written, so the loaded model warms with the header lamp. */
  writing?: boolean;
  onDownload: (id: string) => void;
  onSelect: (id: string) => void;
  onRefresh: () => void;
  onSetDefault: (id: string | null) => void;
  onDelete: (id: string) => void;
  onAutoLoad: (on: boolean) => void;
  onHfDownload: (file: HfFile) => void;
  onAddLocal: (path: string) => Promise<void>;
  onRemoveLocal: (id: string) => void;
}) {
  const running = engine?.running ?? false;
  const planTier = engine?.tier ?? hardware?.tier ?? null;
  const ramGb = hardware?.ram_gb ?? null;
  const installed = models.filter((model) => model.installed).length;
  const currentId = (running ? engine?.model : engine?.selected) || null;
  const catalogHit = currentId
    ? models.find((model) => model.id === currentId)
    : undefined;
  const ollamaHit = currentId
    ? ollama.find((model) => model.id === currentId)
    : undefined;
  const localHit = currentId ? local.find((entry) => entry.id === currentId) : undefined;
  const currentName =
    catalogHit?.id ??
    ollamaHit?.name ??
    localHit?.name ??
    (currentId ? currentId.replace(/^ollama:/, "") : null);
  const currentFacts = catalogHit
    ? `${catalogHit.params} · ${catalogHit.quant} · ${
        catalogHit.installed && catalogHit.installed_gb !== null
          ? catalogHit.installed_gb.toFixed(2)
          : catalogHit.size_gb.toFixed(2)
      } GB`
    : ollamaHit
      ? `${ollamaHit.size_gb.toFixed(2)} GB · from Ollama`
      : localHit
        ? `${gb(localHit.size_bytes)} GB · on disk`
        : null;
  // First run: nothing to show under Installed, so open the download list.
  const empty = installed === 0 && ollama.length === 0 && local.length === 0;
  const [tab, setTab] = useState<"installed" | "add">(empty ? "add" : "installed");
  const visible = models.filter((model) =>
    tab === "installed" ? model.installed : !model.installed,
  );
  const tiers = [...new Set(visible.map((model) => model.tier))].sort((a, b) => a - b);

  // Deleting a multi-gigabyte file takes one deliberate second click.
  const [confirming, setConfirming] = useState<string | null>(null);
  useEffect(() => {
    if (!confirming) return;
    const timer = window.setTimeout(() => setConfirming(null), 4000);
    return () => window.clearTimeout(timer);
  }, [confirming]);

  const confirmDelete = (id: string) => {
    if (confirming === id) {
      setConfirming(null);
      onDelete(id);
    } else {
      setConfirming(id);
    }
  };

  return (
    <section className="mx-auto w-full max-w-3xl px-8 py-10">
      <div className="flex flex-wrap items-baseline justify-between gap-3">
        <div>
          <h1 className="text-title font-medium tracking-[-0.01em]">Models</h1>
          <p className="tnum mt-1 font-mono text-meta text-ink-muted">
            {models.length} supported · {installed} installed · {ollama.length} from
            Ollama · {local.length} local
          </p>
        </div>
        <button
          type="button"
          onClick={onRefresh}
          className="h-8 rounded-control border border-line bg-surface px-3 text-note transition-colors hover:border-ink-muted/50"
        >
          Rescan
        </button>
      </div>

      <p className="mt-3 max-w-xl text-note leading-relaxed text-ink-soft">
        Downloads come from Hugging Face and are checked against the pinned SHA-256 before
        the file is loaded. Ollama models are read from Ollama's own store and never
        copied or changed.
      </p>

      <div className="mt-8 rounded-panel border border-line bg-surface">
        <div className="px-5 py-5">
          {currentName ? (
            <div key={currentName} className="rise-in">
              <div className="flex flex-wrap items-baseline justify-between gap-3">
                <span className="flex items-center gap-2 font-mono text-meta text-ink-muted">
                  <Lamp
                    tone={running ? "accent" : "quiet"}
                    writing={writing && running}
                  />
                  {writing && running ? "Writing" : running ? "Loaded" : "Selected"}
                </span>
                {catalogHit && (
                  <span className="font-mono text-meta text-ink-muted">
                    T{catalogHit.tier} · {catalogHit.tier_name}
                  </span>
                )}
              </div>
              <p className="mt-3 text-title font-medium tracking-[-0.01em]">
                {currentName}
              </p>
              {currentFacts && (
                <p className="tnum mt-2 font-mono text-meta text-ink-soft">
                  {currentFacts}
                </p>
              )}
              {catalogHit && catalogHit.caps.length > 0 && (
                <p className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-meta text-ink-soft">
                  {catalogHit.caps.map((cap) => (
                    <CapTag key={cap} cap={cap} />
                  ))}
                </p>
              )}
            </div>
          ) : (
            <p className="text-note leading-relaxed text-ink-soft">
              No model is selected. The list below is what this machine can run.
            </p>
          )}
        </div>

        <div className="divide-y divide-line border-t border-line">
          <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 px-5 py-3">
            <div className="min-w-0">
              <p className="text-note">Default model</p>
              <p className="mt-0.5 text-meta text-ink-muted">
                {defaultModel ? (
                  <span className="font-mono text-ink-soft">
                    {defaultModel.replace(/^ollama:/, "")}
                  </span>
                ) : (
                  "The best installed model for this machine"
                )}
              </p>
            </div>
            {defaultModel && (
              <button
                type="button"
                onClick={() => onSetDefault(null)}
                className="h-7 text-meta text-ink-muted transition-colors hover:text-ink"
              >
                clear
              </button>
            )}
          </div>
          <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 px-5 py-3">
            <div className="min-w-0">
              <p className="text-note">Auto-load on start</p>
              <p className="mt-0.5 text-meta text-ink-muted">
                Loads the default when the window opens
              </p>
            </div>
            <Switch checked={autoLoad} onChange={onAutoLoad} label="Auto-load on start" />
          </div>
        </div>
      </div>

      <div
        role="tablist"
        aria-label="Models"
        className="mt-7 flex gap-5 border-b border-line"
      >
        {(
          [
            { id: "installed", label: "Installed", count: installed },
            { id: "add", label: "Add models", count: models.length - installed },
          ] as const
        ).map((item) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            aria-selected={tab === item.id}
            onClick={() => setTab(item.id)}
            className={`-mb-px flex items-baseline gap-2 border-b-2 pb-2 text-note transition-colors ${
              tab === item.id
                ? "border-accent text-ink"
                : "border-transparent text-ink-muted hover:text-ink"
            }`}
          >
            {item.label}
            <span className="tnum font-mono text-meta text-ink-muted">{item.count}</span>
          </button>
        ))}
      </div>

      <div key={tab} className="rise-in">
        <h2 className="mt-8 flex items-baseline justify-between gap-3 text-note font-medium">
          {tab === "installed" ? "Installed from the catalog" : "Hugging Face catalog"}
          <span className="font-mono text-meta font-normal text-ink-muted">
            {tab === "installed" ? "on this machine" : "checksums pinned"}
          </span>
        </h2>

        {models.length === 0 ? (
          <p className="mt-3 text-note text-ink-soft">Reading the catalog…</p>
        ) : visible.length === 0 ? (
          <p className="mt-3 text-note text-ink-soft">
            {tab === "installed"
              ? "No catalog model is installed yet. Open Add models to download one."
              : "Every catalog model is installed already."}
          </p>
        ) : (
          <div className="mt-4 space-y-8">
            {tiers.map((tier) => {
              const entries = visible.filter((model) => model.tier === tier);
              const tierName = entries[0]?.tier_name ?? "tier";
              const plan = entries[0];
              const mine = hardware?.tier === tier;

              return (
                <div key={tier}>
                  <h3 className="flex flex-wrap items-baseline gap-x-3 gap-y-1 font-mono text-meta text-ink-muted">
                    <span className="flex items-center gap-2 text-ink">
                      {mine ? <Lamp /> : <span className="size-1.5 shrink-0" />}T{tier} ·{" "}
                      {tierName}
                      {mine && (
                        <span className="font-normal text-ink-muted">this machine</span>
                      )}
                    </span>
                    {plan && (
                      <span className="ml-auto">
                        ctx {plan.ctx.toLocaleString()} ·{" "}
                        {plan.gpu_layers > 0
                          ? `${plan.gpu_layers} GPU layers`
                          : "CPU only"}{" "}
                        · {plan.slots} slot{plan.slots === 1 ? "" : "s"}
                      </span>
                    )}
                  </h3>

                  <ul className="mt-2 divide-y divide-line border-y border-line">
                    {entries.map((model) => {
                      const active = running
                        ? engine?.model === model.id
                        : engine?.selected === model.id;
                      const event = progress[model.id];
                      const downloading = event !== undefined;
                      const isDefault = defaultModel === model.id;
                      const held = !planFits(model.tier, planTier);

                      return (
                        <li key={`${model.tier}-${model.id}`} className="py-3">
                          <div className="flex items-start justify-between gap-3">
                            <details className="group min-w-0 flex-1">
                              <summary className="flex cursor-pointer list-none items-start gap-2 [&::-webkit-details-marker]:hidden">
                                <Chevron className="mt-0.5 size-4 shrink-0 text-ink-muted transition-transform group-open:rotate-90" />
                                <span className="min-w-0">
                                  <span className="block truncate text-note">
                                    {model.id}
                                    {model.recommended && (
                                      <span className="ml-2 font-mono text-meta text-ink-muted">
                                        recommended
                                      </span>
                                    )}
                                    {held && (
                                      <span className="ml-2 font-mono text-meta text-ink-muted">
                                        needs T{model.tier}
                                      </span>
                                    )}
                                    {active && (
                                      <span
                                        className={`ml-2 font-mono text-meta ${
                                          running ? "text-accent" : "text-ink-muted"
                                        }`}
                                      >
                                        {running ? "loaded" : "next"}
                                      </span>
                                    )}
                                  </span>
                                  <span className="tnum mt-1 block font-mono text-meta text-ink-muted">
                                    {model.params} · {model.quant} ·{" "}
                                    {model.installed && model.installed_gb !== null
                                      ? `${model.installed_gb.toFixed(2)} GB on disk`
                                      : `${model.size_gb.toFixed(2)} GB`}
                                  </span>
                                  {model.caps.length > 0 && (
                                    <span className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-meta text-ink-soft">
                                      {model.caps.map((cap) => (
                                        <CapTag key={cap} cap={cap} />
                                      ))}
                                    </span>
                                  )}
                                </span>
                              </summary>

                              <dl className="mt-2.5 ml-6 grid grid-cols-[5.5rem_1fr] gap-x-3 gap-y-1.5 border-l border-line pl-3 text-meta">
                                <Meta
                                  label="Source"
                                  value={`Hugging Face · ${model.repo}`}
                                />
                                <Meta label="File" value={model.file} />
                                <Meta
                                  label="Checksum"
                                  value={
                                    model.verified
                                      ? "SHA-256 pinned"
                                      : "not pinned, downloads refused"
                                  }
                                />
                                <Meta
                                  label="Download"
                                  value={`${model.size_gb.toFixed(2)} GB`}
                                />
                                <Meta
                                  label="On disk"
                                  value={
                                    model.installed_gb !== null
                                      ? `${model.installed_gb.toFixed(2)} GB`
                                      : "not installed"
                                  }
                                />
                                <Meta
                                  label="Plan"
                                  value={`${model.ctx.toLocaleString()} ctx · ${
                                    model.gpu_layers > 0
                                      ? `${model.gpu_layers} GPU layers`
                                      : "CPU only"
                                  } · ${model.slots} slot${model.slots === 1 ? "" : "s"}`}
                                />
                              </dl>
                            </details>

                            {model.installed ? (
                              <Actions
                                active={active}
                                isDefault={isDefault}
                                running={running}
                                busy={busy || downloading}
                                confirming={confirming === model.id}
                                held={held}
                                onUse={() => onSelect(model.id)}
                                onDefault={() => onSetDefault(model.id)}
                                onDelete={() => confirmDelete(model.id)}
                              />
                            ) : model.verified ? (
                              <div className="flex shrink-0 items-start gap-2.5 pt-0.5">
                                {isDefault ? (
                                  <span className="flex h-7 items-center font-mono text-meta text-ink">
                                    default
                                  </span>
                                ) : (
                                  <button
                                    type="button"
                                    onClick={() => onSetDefault(model.id)}
                                    disabled={busy || held}
                                    className="h-7 text-meta text-ink-muted transition-colors hover:text-ink disabled:opacity-40"
                                  >
                                    make default
                                  </button>
                                )}
                                <Action
                                  label={downloading ? "downloading" : "download"}
                                  onClick={() => onDownload(model.id)}
                                  disabled={busy || downloading}
                                />
                              </div>
                            ) : (
                              <span className="shrink-0 pt-0.5 text-meta text-ink-muted">
                                unverified
                              </span>
                            )}
                          </div>

                          {event && <ProgressBar event={event} />}
                        </li>
                      );
                    })}
                  </ul>
                </div>
              );
            })}
          </div>
        )}

        {tab === "installed" && (
          <>
            <h2 className="mt-10 flex flex-wrap items-baseline gap-x-2 text-note font-medium">
              Ollama
              <span className="text-meta font-normal text-ink-muted">
                read-only, from this machine
              </span>
            </h2>

            {ollama.length === 0 ? (
              <p className="mt-2 text-note leading-relaxed text-ink-muted">
                No GGUF models found in Ollama's store. Pull one with Ollama, then Rescan.
              </p>
            ) : (
              <ul className="mt-2 divide-y divide-line border-y border-line">
                {ollama.map((model) => {
                  const active = running
                    ? engine?.model === model.id
                    : engine?.selected === model.id;
                  const big = !fileFits(model.size_gb * 1_073_741_824, ramGb);

                  return (
                    <li key={model.id} className="py-3">
                      <div className="flex items-start justify-between gap-3">
                        <details className="group min-w-0 flex-1">
                          <summary className="flex cursor-pointer list-none items-start gap-2 [&::-webkit-details-marker]:hidden">
                            <Chevron className="mt-0.5 size-4 shrink-0 text-ink-muted transition-transform group-open:rotate-90" />
                            <span className="min-w-0">
                              <span className="block truncate text-note">
                                {model.name}
                                {active && (
                                  <span
                                    className={`ml-2 font-mono text-meta ${
                                      running ? "text-accent" : "text-ink-muted"
                                    }`}
                                  >
                                    {running ? "loaded" : "next"}
                                  </span>
                                )}
                              </span>
                              <span className="tnum mt-1 block font-mono text-meta text-ink-muted">
                                {model.size_gb.toFixed(2)} GB · already on disk
                                {big ? " · larger than RAM" : ""}
                              </span>
                            </span>
                          </summary>

                          <dl className="mt-2.5 ml-6 grid grid-cols-[5.5rem_1fr] gap-x-3 gap-y-1.5 border-l border-line pl-3 text-meta">
                            <Meta label="Source" value="Ollama · local store" />
                            <Meta label="Ollama name" value={model.name} />
                            <Meta label="Size" value={`${model.size_gb.toFixed(2)} GB`} />
                            <Meta
                              label="Modified"
                              value={
                                model.modified > 0
                                  ? new Date(model.modified * 1000).toLocaleDateString()
                                  : "unknown"
                              }
                            />
                            <Meta label="Ownership" value="Ollama's file, never copied" />
                          </dl>
                        </details>

                        <Actions
                          active={active}
                          isDefault={defaultModel === model.id}
                          running={running}
                          busy={busy}
                          confirming={false}
                          held={false}
                          onUse={() => onSelect(model.id)}
                          onDefault={() => onSetDefault(model.id)}
                        />
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}
          </>
        )}

        {tab === "add" && (
          <>
            <HfBrowser
              hardware={hardware}
              library={local}
              progress={progress}
              busy={busy}
              onDownload={onHfDownload}
            />

            <p className="mt-6 text-meta leading-relaxed text-ink-muted">
              Already have a GGUF? Add it by path under Installed → Local files; NanoMind
              loads it where it sits and never copies it.
            </p>
          </>
        )}

        {tab === "installed" && (
          <LocalFiles
            local={local}
            defaultModel={defaultModel}
            running={running}
            engineModel={engine?.model ?? ""}
            ramGb={ramGb}
            busy={busy}
            onAdd={onAddLocal}
            onRemove={onRemoveLocal}
            onSelect={onSelect}
            onSetDefault={onSetDefault}
          />
        )}
      </div>

      <p className="mt-6 text-meta leading-relaxed text-ink-muted">
        Downloads resume after a dropped connection. A file that fails its SHA-256 check
        is deleted, never loaded. Deleting removes only NanoMind's own copy.
      </p>
    </section>
  );
}
