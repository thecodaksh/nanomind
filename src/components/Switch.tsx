/** One switch, used everywhere a boolean setting is shown. */
export default function Switch({
  checked,
  onChange,
  disabled,
  label,
}: {
  checked: boolean;
  onChange: (on: boolean) => void;
  disabled?: boolean;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative h-5 w-9 shrink-0 rounded-full border transition-colors disabled:opacity-40 ${
        checked ? "border-accent bg-accent" : "border-line bg-ink-muted/20"
      }`}
    >
      <span
        aria-hidden="true"
        className={`absolute top-0.5 left-0.5 size-3.5 rounded-full bg-surface shadow-[0_1px_1px_rgb(0_0_0_/_0.18)] transition-transform ${
          checked ? "translate-x-4" : ""
        }`}
      />
    </button>
  );
}
