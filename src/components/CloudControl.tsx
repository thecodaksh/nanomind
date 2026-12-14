import type { CloudScope, CloudStatus } from "../lib/types";

type Props = {
  status: CloudStatus;
  armed: boolean;
  busy: boolean;
  scope: CloudScope;
  estimate: number | null;
  priceError: string | null;
  onArm: (armed: boolean) => void;
  onOpenSettings: () => void;
};

/**
 * The cloud switch in the chat footer. Configuration lives on the Settings page;
 * this only says what the next send would use. It stays armed until it is
 * unticked, so a follow-up uses the same provider instead of quietly reverting
 * to the local engine.
 */
export default function CloudControl({
  status,
  armed,
  busy,
  scope,
  estimate,
  priceError,
  onArm,
  onOpenSettings,
}: Props) {
  const ready = status.configured && status.model.trim() !== "";
  const scopeLabel = scope === "prompt" ? "prompt only" : "recent 6";
  const price = !status.pricing
    ? "price unknown"
    : estimate !== null
      ? `up to ${estimate} USD`
      : priceError
        ? "price unavailable"
        : "checking price";

  return (
    <div className="flex min-w-0 items-center gap-x-2">
      <label className="flex shrink-0 items-center gap-2">
        <input
          type="checkbox"
          checked={armed}
          disabled={!ready || busy}
          title={
            !status.configured
              ? "Add a key in Settings"
              : !status.model.trim()
                ? "Set a model id in Settings"
                : undefined
          }
          onChange={(event) => onArm(event.target.checked)}
          className="size-3.5 accent-accent"
        />
        <span className="text-note whitespace-nowrap">Cloud</span>
      </label>

      <button
        type="button"
        onClick={onOpenSettings}
        title={status.label}
        className="min-w-0 truncate text-meta text-ink-muted underline-offset-2 transition-colors hover:text-ink hover:underline"
      >
        {status.label}
      </button>

      {/* The price note is the only elastic part: it truncates instead of
          wrapping the footer onto a second line. */}
      {armed && (
        <span
          className="tnum min-w-0 truncate text-meta text-ink-soft"
          title={`${scopeLabel} · ${price}`}
        >
          {scopeLabel} · {price}
        </span>
      )}
    </div>
  );
}
