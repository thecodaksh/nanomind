import { useState } from "react";

/** What the reader can do about this failure, supplied by the caller. */
export type ErrorAction = { label: string; onClick: () => void };

/**
 * One failure, read in place. Provider messages (429s especially) can be a wall
 * of text, so anything long is clamped to two lines with an explicit Details
 * toggle, and the fix is offered as a small action beside it.
 */
export default function ErrorNote({
  text,
  actions = [],
  onDismiss,
}: {
  text: string;
  actions?: ErrorAction[];
  onDismiss: () => void;
}) {
  const [open, setOpen] = useState(false);
  const long = text.length > 120;

  return (
    <div className="flex items-start justify-between gap-4">
      <div className="min-w-0">
        <p
          className={`border-l border-danger/50 pl-3.5 text-note leading-relaxed break-words text-danger ${
            long && !open ? "line-clamp-2" : ""
          }`}
        >
          {text}
        </p>
        {(long || actions.length > 0) && (
          <div className="mt-1.5 flex flex-wrap items-baseline gap-x-4 gap-y-1 pl-3.5">
            {long && (
              <button
                type="button"
                onClick={() => setOpen(!open)}
                className="text-meta text-ink-muted transition-colors hover:text-ink"
              >
                {open ? "Less" : "Details"}
              </button>
            )}
            {actions.map((action) => (
              <button
                key={action.label}
                type="button"
                onClick={action.onClick}
                className="text-meta text-ink-soft transition-colors hover:text-ink"
              >
                {action.label}
              </button>
            ))}
          </div>
        )}
      </div>
      <button
        type="button"
        onClick={onDismiss}
        className="shrink-0 text-meta text-ink-muted transition-colors hover:text-ink"
      >
        Dismiss
      </button>
    </div>
  );
}
