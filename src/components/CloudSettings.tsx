import type { FormEvent } from "react";
import { useEffect, useState } from "react";
import { formatUsd } from "../lib/cloud";
import type { CloudPrice, CloudScope, CloudStatus } from "../lib/types";

type Props = {
  status: CloudStatus;
  price: CloudPrice | null;
  priceError: string | null;
  /** Worst case for the next reply, priced from the draft in the chat footer. */
  estimate: number | null;
  scope: CloudScope;
  onScope: (scope: CloudScope) => void;
  onRetryPrice: () => void;
  onSaveKey: (key: string) => Promise<void>;
  onClearKey: () => Promise<void>;
  onProvider: (id: string, baseUrl?: string, model?: string) => Promise<void>;
  onBudget: (budget: number) => Promise<void>;
};

/**
 * Cloud configuration, on the Settings page. The chat footer keeps only the
 * one-shot switch; every choice that outlives a message lives here.
 */
export default function CloudSettings({
  status,
  price,
  priceError,
  estimate,
  scope,
  onScope,
  onRetryPrice,
  onSaveKey,
  onClearKey,
  onProvider,
  onBudget,
}: Props) {
  const [key, setKey] = useState("");
  const [saving, setSaving] = useState(false);
  const [keyError, setKeyError] = useState<string | null>(null);

  const [draft, setDraft] = useState({
    id: status.provider,
    baseUrl: status.custom ? status.base_url : "",
    model: status.model,
  });
  const [savingProvider, setSavingProvider] = useState(false);
  const [providerError, setProviderError] = useState<string | null>(null);

  const [budget, setBudget] = useState(status.budget > 0 ? String(status.budget) : "");
  const [savingBudget, setSavingBudget] = useState(false);
  const [budgetError, setBudgetError] = useState<string | null>(null);

  // The committed provider is the source of truth; a fresh status resets the
  // form, including after a failed save.
  useEffect(() => {
    setDraft({
      id: status.provider,
      baseUrl: status.custom ? status.base_url : "",
      model: status.model,
    });
  }, [status.provider, status.base_url, status.model, status.custom]);

  // A saved cap re-reads from the backend, so a rejected value cannot stick.
  useEffect(() => {
    setBudget(status.budget > 0 ? String(status.budget) : "");
  }, [status.budget]);

  const custom = draft.id === "custom";

  const choose = (id: string) => {
    const preset = status.presets.find((item) => item.id === id);
    setDraft((previous) => ({
      id,
      // A preset owns its URL; custom starts from whatever was typed before.
      baseUrl: id === "custom" ? previous.baseUrl : "",
      // A preset clears a model id it does not vouch for; custom keeps the text.
      model: preset ? preset.model : previous.model,
    }));
  };

  const saveProvider = async (event: FormEvent) => {
    event.preventDefault();
    if (savingProvider) return;
    setSavingProvider(true);
    setProviderError(null);
    try {
      await onProvider(
        draft.id,
        draft.id === "custom" ? draft.baseUrl : undefined,
        draft.model,
      );
    } catch (cause) {
      setProviderError(String(cause));
    } finally {
      setSavingProvider(false);
    }
  };

  const saveBudget = async (event: FormEvent) => {
    event.preventDefault();
    if (savingBudget) return;
    const value = budget.trim() === "" ? 0 : Number(budget);
    if (!Number.isFinite(value) || value < 0) {
      setBudgetError("enter 0 to turn the cap off, or a dollar amount");
      return;
    }
    setSavingBudget(true);
    setBudgetError(null);
    try {
      await onBudget(value);
    } catch (cause) {
      setBudgetError(String(cause));
    } finally {
      setSavingBudget(false);
    }
  };

  const saveKey = async (event: FormEvent) => {
    event.preventDefault();
    const value = key.trim();
    if (!value || saving) return;
    setSaving(true);
    setKeyError(null);
    try {
      await onSaveKey(value);
      setKey("");
    } catch (cause) {
      setKeyError(String(cause));
    } finally {
      setSaving(false);
    }
  };

  const remove = async () => {
    setKeyError(null);
    try {
      await onClearKey();
    } catch (cause) {
      setKeyError(String(cause));
    }
  };

  return (
    <div className="px-4 py-3">
      <p className="text-meta leading-relaxed text-ink-muted">
        Off by default. Nothing is sent until Cloud is ticked in the chat footer; the tick
        stays on until you clear it or close the app. The key is stored in Windows
        Credential Manager, one entry per provider, never in NanoMind's database.
      </p>

      <form onSubmit={(event) => void saveProvider(event)} className="mt-4 grid gap-3">
        <label className="flex flex-col gap-1 text-note">
          <span className="text-ink-soft">Provider</span>
          <select
            value={draft.id}
            onChange={(event) => choose(event.target.value)}
            className="h-8 rounded-key border border-line bg-surface px-2 font-mono text-meta outline-none focus:border-accent/60"
          >
            {status.presets.map((preset) => (
              <option key={preset.id} value={preset.id}>
                {preset.label}
              </option>
            ))}
            <option value="custom">Custom (OpenAI-compatible)</option>
          </select>
        </label>

        {custom && (
          <label className="flex flex-col gap-1 text-note">
            <span className="text-ink-soft">Base URL</span>
            <input
              type="text"
              value={draft.baseUrl}
              onChange={(event) =>
                setDraft((previous) => ({ ...previous, baseUrl: event.target.value }))
              }
              placeholder="https://host/v1"
              autoComplete="off"
              spellCheck={false}
              className="h-8 rounded-key border border-line bg-surface px-2.5 font-mono text-meta outline-none focus:border-accent/60"
            />
            <span className="text-meta text-ink-muted">
              https, or http only for localhost
            </span>
          </label>
        )}

        <label className="flex flex-col gap-1 text-note">
          <span className="text-ink-soft">Model id</span>
          <input
            type="text"
            value={draft.model}
            onChange={(event) =>
              setDraft((previous) => ({ ...previous, model: event.target.value }))
            }
            placeholder="model id from the provider"
            autoComplete="off"
            spellCheck={false}
            className="h-8 rounded-key border border-line bg-surface px-2.5 font-mono text-meta outline-none focus:border-accent/60"
          />
        </label>

        <div className="flex flex-wrap items-center gap-3">
          <button
            type="submit"
            disabled={savingProvider}
            className="h-8 rounded-control border border-line bg-surface px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
          >
            {savingProvider ? "Saving" : "Save provider"}
          </button>
          {providerError && (
            <p className="min-w-0 text-meta leading-relaxed text-danger">
              {providerError}
            </p>
          )}
        </div>
      </form>

      <div className="mt-5 border-t border-line pt-4">
        {status.configured ? (
          <div className="flex flex-wrap items-baseline justify-between gap-3">
            <p className="text-note text-ink-soft">
              Key saved for {status.label} in Credential Manager
            </p>
            <button
              type="button"
              onClick={() => void remove()}
              className="text-meta text-ink-muted transition-colors hover:text-danger"
            >
              Remove
            </button>
          </div>
        ) : (
          <form onSubmit={(event) => void saveKey(event)} className="flex flex-col gap-2">
            <label htmlFor="cloud-key" className="text-note text-ink-soft">
              API key for {status.label}
            </label>
            <div className="flex flex-wrap items-center gap-3">
              <input
                id="cloud-key"
                type="password"
                value={key}
                onChange={(event) => setKey(event.target.value)}
                placeholder="paste the provider key"
                autoComplete="off"
                spellCheck={false}
                className="h-8 min-w-0 flex-1 rounded-key border border-line bg-surface px-2.5 font-mono text-meta outline-none focus:border-accent/60"
              />
              <button
                type="submit"
                disabled={!key.trim() || saving}
                className="h-8 shrink-0 rounded-control border border-line bg-surface px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
              >
                {saving ? "Saving" : "Save key"}
              </button>
            </div>
          </form>
        )}

        {keyError && (
          <p className="mt-2 text-meta leading-relaxed text-danger">{keyError}</p>
        )}
      </div>

      <form
        onSubmit={(event) => void saveBudget(event)}
        className="mt-5 border-t border-line pt-4"
      >
        <label
          htmlFor="cloud-budget"
          className="flex flex-wrap items-center justify-between gap-3 text-note"
        >
          <span className="text-ink-soft">Monthly budget</span>
          <span className="flex items-center gap-2">
            <span className="font-mono text-meta text-ink-muted">$</span>
            <input
              id="cloud-budget"
              type="number"
              min="0"
              step="0.5"
              value={budget}
              onChange={(event) => setBudget(event.target.value)}
              placeholder="off"
              className="h-8 w-24 rounded-key border border-line bg-surface px-2 text-right font-mono text-meta tabular-nums outline-none focus:border-accent/60"
            />
            <button
              type="submit"
              disabled={savingBudget}
              className="h-8 rounded-control border border-line bg-surface px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
            >
              {savingBudget ? "Saving" : "Save"}
            </button>
          </span>
        </label>
        <p className="mt-2 text-meta leading-relaxed text-ink-muted">
          {status.spent > 0 ? (
            <>
              Spent this month:{" "}
              <span className="font-mono text-ink">{formatUsd(status.spent)}</span>
              {status.tokens > 0 && (
                <>
                  {" "}
                  over{" "}
                  <span className="tnum font-mono text-ink">
                    {status.tokens.toLocaleString()}
                  </span>{" "}
                  tokens
                </>
              )}
              .{" "}
            </>
          ) : (
            "No cloud spend recorded this month. "
          )}
          A reached cap refuses the next request before it is sent. Counted only where the
          provider publishes prices and token counts (OpenRouter); other providers report
          neither, so their spend is not capped. Leave empty or 0 to turn the cap off.
        </p>
        {budgetError && (
          <p className="mt-1 text-meta leading-relaxed text-danger">{budgetError}</p>
        )}
      </form>

      <fieldset className="mt-5 border-t border-line pt-4">
        <legend className="text-meta text-ink-muted">What the cloud sees</legend>
        <div className="mt-2 grid gap-2 sm:grid-cols-2">
          <label
            className={`relative cursor-pointer rounded-control border px-3 py-2 transition-colors ${
              scope === "prompt"
                ? "border-accent/60 bg-accent-soft"
                : "border-line hover:border-ink-muted/50"
            }`}
          >
            <input
              type="radio"
              name="cloud-scope"
              checked={scope === "prompt"}
              onChange={() => onScope("prompt")}
              className="sr-only"
            />
            <span className="block text-note">This prompt only</span>
            <span className="mt-0.5 block text-meta text-ink-muted">
              No earlier turns leave the machine
            </span>
          </label>
          <label
            className={`relative cursor-pointer rounded-control border px-3 py-2 transition-colors ${
              scope === "recent"
                ? "border-accent/60 bg-accent-soft"
                : "border-line hover:border-ink-muted/50"
            }`}
          >
            <input
              type="radio"
              name="cloud-scope"
              checked={scope === "recent"}
              onChange={() => onScope("recent")}
              className="sr-only"
            />
            <span className="block text-note">Recent turns</span>
            <span className="mt-0.5 block text-meta text-ink-muted">
              Last 6 messages, for context
            </span>
          </label>
        </div>
      </fieldset>

      <p className="mt-4 border-t border-line pt-4 text-meta leading-relaxed text-ink-muted">
        {!status.pricing ? (
          <>
            {status.label} publishes no price list NanoMind can read, so there is no
            estimate. You are billed by {status.label} directly.
          </>
        ) : price !== null ? (
          <>
            Next reply, at most:{" "}
            <span className="tnum font-mono text-ink">
              {estimate === null ? "—" : formatUsd(estimate)}
            </span>{" "}
            including the prompt on screen and a 512-token reply ceiling.
          </>
        ) : priceError ? (
          <>
            Price unavailable.{" "}
            <button
              type="button"
              onClick={onRetryPrice}
              className="underline underline-offset-2 transition-colors hover:text-ink"
            >
              Retry
            </button>
          </>
        ) : (
          "Checking the price..."
        )}
      </p>
    </div>
  );
}
