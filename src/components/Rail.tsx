import type { ComponentType } from "react";
import { Chat, Gauge, Help as HelpIcon, Layers, Memory, Sliders } from "./icons";

export type View = "chat" | "machine" | "plan" | "models" | "settings" | "help";

type Item = { id: View; label: string; icon: ComponentType<{ className?: string }> };

/** Work views sit at the top; Settings sits apart, at the bottom. */
const ITEMS: Item[] = [
  { id: "chat", label: "Chat", icon: Chat },
  { id: "machine", label: "This machine", icon: Memory },
  { id: "plan", label: "Plan", icon: Gauge },
  { id: "models", label: "Models", icon: Layers },
];

const SETTINGS: Item = { id: "settings", label: "Settings", icon: Sliders };
const HELP: Item = { id: "help", label: "Help", icon: HelpIcon };

function RailButton({
  item,
  active,
  onClick,
}: {
  item: Item;
  active: boolean;
  onClick: () => void;
}) {
  const Icon = item.icon;
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={active ? "page" : undefined}
      aria-label={item.label}
      title={item.label}
      className={`flex size-10 items-center justify-center rounded-control border transition-colors ${
        active
          ? "border-line bg-surface text-ink"
          : "border-transparent text-ink-muted hover:bg-surface hover:text-ink"
      }`}
    >
      <Icon className="size-[18px]" />
    </button>
  );
}

/**
 * One column for the whole app. The rail carries the view switch so the header
 * line belongs to the engine state alone.
 */
export default function Rail({
  view,
  onChange,
}: {
  view: View;
  onChange: (view: View) => void;
}) {
  return (
    <nav
      aria-label="Views"
      className="flex w-14 shrink-0 flex-col items-center gap-1 border-r border-line bg-paper py-3"
    >
      {ITEMS.map((item) => (
        <RailButton
          key={item.id}
          item={item}
          active={view === item.id}
          onClick={() => onChange(item.id)}
        />
      ))}

      <div className="mt-auto flex flex-col items-center gap-1">
        <RailButton
          item={HELP}
          active={view === "help"}
          onClick={() => onChange("help")}
        />
        <RailButton
          item={SETTINGS}
          active={view === "settings"}
          onClick={() => onChange("settings")}
        />
      </div>
    </nav>
  );
}
