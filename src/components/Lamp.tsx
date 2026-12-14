export type Tone = "accent" | "warn" | "quiet" | "danger";

const TONE: Record<Tone, string> = {
  accent: "bg-accent",
  warn: "bg-warn",
  quiet: "bg-ink-muted/60",
  danger: "bg-danger",
};

/**
 * NanoMind's one ornamental detail: a 6px square lamp. It means "this is live"
 * — the engine, the tier this machine runs on — and it is never decoration.
 */
export default function Lamp({
  tone = "accent",
  writing = false,
  className = "",
}: {
  tone?: Tone;
  /** A reply is being written: the lamp shifts warm and breathes until it ends. */
  writing?: boolean;
  className?: string;
}) {
  const color = writing ? TONE.warn : TONE[tone];
  return (
    <span
      aria-hidden="true"
      className={`lamp inline-block size-1.5 shrink-0 ${color} ${writing ? "lamp-writing" : ""} ${className}`}
    />
  );
}
