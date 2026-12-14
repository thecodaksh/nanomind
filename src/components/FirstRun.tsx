import { useState } from "react";
import type { Hardware } from "../lib/types";
import BuiltBy from "./BuiltBy";
import Switch from "./Switch";

type Props = {
  hardware: Hardware | null;
  /** Installed models the engine can load right now. */
  modelCount: number;
  /** The model the first message will load. */
  model: string;
  /** Conversations already saved from an earlier run. */
  conversations: number;
  /** The Local API switch, as the engine reports it. */
  localApi: boolean;
  /** The port is fixed at spawn, so the switch is locked while it runs. */
  engineRunning: boolean;
  onLocalApi: (on: boolean) => Promise<void>;
  onDeleteHistory: () => Promise<void>;
  onOpenModels: () => void;
  onFinish: () => Promise<void>;
};

const PRIMARY =
  "h-9 rounded-control bg-accent px-3.5 text-note font-medium text-white transition-colors hover:bg-accent/90 disabled:opacity-40";
const SECONDARY =
  "h-9 rounded-control border border-line bg-surface px-3.5 text-note text-ink-soft transition-colors hover:border-ink-muted/50 hover:text-ink disabled:opacity-40";

/**
 * What a fresh database sees before the chat shell: the machine's tier, the
 * model that will load, the ways another tool can reach the model, and what
 * happens to conversations left by an earlier install. No history sidebar
 * exists behind this screen, which is the point.
 */
export default function FirstRun({
  hardware,
  modelCount,
  model,
  conversations,
  localApi,
  engineRunning,
  onLocalApi,
  onDeleteHistory,
  onOpenModels,
  onFinish,
}: Props) {
  const [step, setStep] = useState(0);
  const [busy, setBusy] = useState(false);
  const [apiBusy, setApiBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const last = conversations > 0 ? 3 : 2;
  const name = model.replace(/^ollama:/, "");
  const tier = hardware
    ? `T${hardware.tier} · ${hardware.tier_name} · ${hardware.ram_gb.toFixed(1)} GB RAM`
    : "Reading this machine…";

  const finish = async () => {
    setBusy(true);
    setError(null);
    try {
      await onFinish();
    } catch (cause) {
      setError(String(cause));
      setBusy(false);
    }
  };

  const startClean = async () => {
    setBusy(true);
    setError(null);
    try {
      await onDeleteHistory();
      await onFinish();
    } catch (cause) {
      setError(String(cause));
      setBusy(false);
    }
  };

  /** The switch is a setting, not a step: a failure shows here and keeps the step. */
  const toggleLocalApi = async (on: boolean) => {
    setApiBusy(true);
    setError(null);
    try {
      await onLocalApi(on);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setApiBusy(false);
    }
  };

  const modelNote =
    modelCount > 0
      ? `${name} loads the first time you send a message. You can change it in the footer or on the Models page.`
      : "NanoMind only runs models that are already on this machine. The Models page is pinned to your tier, so the smallest download there is the one that fits.";

  const heading =
    step === 0
      ? "This machine gets its own model"
      : step === 1
        ? modelCount > 0
          ? "A model is ready"
          : "No model yet"
        : step === 2
          ? "Other tools can use the model"
          : "Chats from an earlier install";

  return (
    <div className="flex h-full items-center justify-center bg-paper px-6">
      <div className="w-full max-w-md pb-12">
        <p className="font-mono text-meta text-ink-muted">
          Setup · {step + 1} of {last + 1}
        </p>
        <h1 className="mt-3 text-display font-medium tracking-[-0.02em]">{heading}</h1>

        {step === 0 ? (
          <>
            <p className="mt-2 text-body leading-relaxed text-ink-soft">
              The model and the conversations stay on this disk. No account, no upload,
              nothing running anywhere else.
            </p>
            <p className="mt-4 font-mono text-note">{tier}</p>
          </>
        ) : step === 1 ? (
          <p className="mt-2 text-body leading-relaxed text-ink-soft">{modelNote}</p>
        ) : step === 2 ? (
          <>
            <p className="mt-2 text-body leading-relaxed text-ink-soft">
              The app is complete on its own. These are optional doors for an editor, a
              script or an agent.
            </p>

            <div className="mt-5 divide-y divide-line rounded-panel border border-line bg-surface">
              <div className="flex items-start justify-between gap-4 px-4 py-3">
                <div className="min-w-0">
                  <p className="text-note text-ink">Local API</p>
                  <p className="mt-1 text-meta leading-relaxed text-ink-muted">
                    {localApi
                      ? "On. An OpenAI-compatible endpoint at 127.0.0.1:11435/v1, with no key unless you add one in Settings."
                      : "Off. It answers only programs on this machine, on a private port, and needs a stopped engine to turn on."}
                  </p>
                </div>
                <Switch
                  checked={localApi}
                  disabled={apiBusy || engineRunning}
                  onChange={(on) => void toggleLocalApi(on)}
                  label="Local API"
                />
              </div>

              <p className="px-4 py-3 text-meta leading-relaxed text-ink-muted">
                <span className="text-ink-soft">CLI</span> —{" "}
                <span className="font-mono">scripts/nanomind.sh</span> and{" "}
                <span className="font-mono">scripts/nanomind.cmd</span> in the source tree
                send one question to that URL. Any OpenAI client works the same way once
                the engine is running.
              </p>

              <p className="px-4 py-3 text-meta leading-relaxed text-ink-muted">
                <span className="text-ink-soft">MCP</span> — build{" "}
                <span className="font-mono">nanomind-mcp.exe</span> from{" "}
                <span className="font-mono">mcp/</span> in the source tree. It calls the
                same URL and reads a key from{" "}
                <span className="font-mono">NANOMIND_API_KEY</span> when the list has one.
              </p>
            </div>

            {engineRunning && (
              <p className="mt-3 text-meta leading-relaxed text-ink-muted">
                The engine is running, so the switch is locked. Stop it in the header to
                change this.
              </p>
            )}
          </>
        ) : (
          <p className="mt-2 text-body leading-relaxed text-ink-soft">
            {conversations}{" "}
            {conversations === 1 ? "conversation is" : "conversations are"} saved from a
            previous run. Starting clean deletes them from this machine; keeping them
            leaves the History sidebar as it is.
          </p>
        )}

        <div className="mt-8 flex flex-wrap items-center gap-3">
          {step === 0 && (
            <button type="button" onClick={() => setStep(1)} className={PRIMARY}>
              Continue
            </button>
          )}

          {step === 1 && modelCount === 0 && (
            <button type="button" onClick={onOpenModels} className={PRIMARY}>
              Open Models
            </button>
          )}

          {step === 1 && modelCount > 0 && (
            <button type="button" onClick={() => setStep(2)} className={PRIMARY}>
              Continue
            </button>
          )}

          {step === 2 && (
            <button
              type="button"
              disabled={busy || apiBusy}
              onClick={() => (last === 2 ? void finish() : setStep(3))}
              className={PRIMARY}
            >
              Continue
            </button>
          )}

          {step === 3 && (
            <>
              <button
                type="button"
                disabled={busy}
                onClick={() => void startClean()}
                className={PRIMARY}
              >
                {busy ? "Clearing…" : "Delete them and start clean"}
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void finish()}
                className={SECONDARY}
              >
                Keep them
              </button>
            </>
          )}

          {step > 0 && (
            <button
              type="button"
              disabled={busy}
              onClick={() => setStep(step - 1)}
              className="text-note text-ink-muted transition-colors hover:text-ink disabled:opacity-40"
            >
              Back
            </button>
          )}
        </div>

        {error && <p className="mt-4 text-note leading-relaxed text-danger">{error}</p>}
        <div className="mt-8">
          <BuiltBy />
        </div>
      </div>
    </div>
  );
}
