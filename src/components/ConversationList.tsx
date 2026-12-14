import { useEffect, useRef, useState } from "react";
import type { Conversation, HistoryHit } from "../lib/types";

type Props = {
  conversations: Conversation[];
  activeId: number | null;
  busy: boolean;
  /** Bumped by Ctrl+K in the shell so search takes focus on any view. */
  focus: number;
  /** Hits from the backend for a 2+ character query; null while it runs. */
  hits: HistoryHit[] | null;
  onSearch: (query: string) => void;
  onSelect: (id: number) => void;
  onNew: () => void;
  onRename: (id: number, title: string) => void;
  onDelete: (id: number) => void;
  onExport: (id: number) => void;
};

/** "just now", "12 min ago", "3 h ago", then a date. Times are unix seconds. */
function ago(updatedAt: number, now: number): string {
  const seconds = Math.max(0, now - updatedAt);
  if (seconds < 60) return "just now";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.floor(hours / 24);
  if (days === 1) return "yesterday";
  if (days < 7) return `${days} days ago`;
  return new Date(updatedAt * 1000).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
}

export default function ConversationList({
  conversations,
  activeId,
  busy,
  focus,
  hits,
  onSearch,
  onSelect,
  onNew,
  onRename,
  onDelete,
  onExport,
}: Props) {
  const [editing, setEditing] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const [query, setQuery] = useState("");
  const search = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (focus === 0) return;
    search.current?.focus();
    search.current?.select();
  }, [focus]);

  // The store decrypts every body it looks at, so typing is debounced rather
  // than searched per keystroke.
  useEffect(() => {
    const needle = query.trim();
    if (needle.length < 2) {
      onSearch("");
      return;
    }
    const timer = setTimeout(() => onSearch(needle), 220);
    return () => clearTimeout(timer);
  }, [query, onSearch]);

  const commit = () => {
    if (editing === null) return;
    const title = draft.trim();
    if (title) onRename(editing, title);
    setEditing(null);
  };

  const needle = query.trim().toLowerCase();
  /** Two or more characters search message bodies too, in Rust. */
  const deep = needle.length >= 2;
  const shown = needle
    ? conversations.filter((conversation) =>
        conversation.title.toLowerCase().includes(needle),
      )
    : conversations;
  const now = Math.floor(Date.now() / 1000);

  return (
    <aside className="flex h-full min-h-0 flex-col border-line md:border-r">
      <div className="flex items-center justify-between px-3 pt-4 pb-2">
        <h2 className="text-note text-ink-muted">History</h2>
        <button
          type="button"
          onClick={onNew}
          disabled={busy}
          className="h-7 rounded-control border border-line bg-surface px-2.5 text-meta transition-colors hover:border-ink-muted/50 disabled:opacity-40"
        >
          New chat
        </button>
      </div>

      <div className="px-2 pb-2">
        <div className="relative">
          <input
            ref={search}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                setQuery("");
                event.currentTarget.blur();
              }
            }}
            placeholder="Search history"
            aria-label="Search history"
            className="h-8 w-full rounded-control border border-line bg-surface pr-14 pl-2.5 text-note outline-none placeholder:text-ink-muted focus:border-accent/60"
          />
          <kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 rounded-key border border-line bg-paper px-1.5 py-0.5 font-mono text-meta leading-none text-ink-muted">
            Ctrl K
          </kbd>
        </div>
      </div>

      <div className="relative min-h-0 flex-1">
        <div className="h-full overflow-y-auto px-2 pb-6">
          {deep ? (
            hits === null ? (
              <p className="px-1 py-2 text-note text-ink-muted">Searching history…</p>
            ) : hits.length === 0 ? (
              <p className="px-1 py-2 text-note leading-relaxed text-ink-muted">
                No saved chat matches that.
              </p>
            ) : (
              <ul className="space-y-0.5">
                {hits.map((hit) => {
                  const active = hit.conversation_id === activeId;
                  return (
                    <li key={hit.conversation_id}>
                      <button
                        type="button"
                        onClick={() => onSelect(hit.conversation_id)}
                        className={`w-full rounded-control border px-2.5 py-2 text-left transition-colors ${
                          active
                            ? "border-line bg-surface text-ink"
                            : "border-transparent text-ink-soft hover:bg-surface hover:text-ink"
                        }`}
                      >
                        <span className="block truncate text-note leading-snug">
                          {hit.title}
                        </span>
                        <span className="mt-1 block truncate font-mono text-meta text-ink-muted">
                          {hit.snippet
                            ? `${hit.role === "user" ? "you · " : "reply · "}${hit.snippet}`
                            : "title match"}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            )
          ) : shown.length === 0 ? (
            <p className="px-1 py-2 text-note leading-relaxed text-ink-muted">
              {needle
                ? "No saved chat matches that."
                : "Nothing saved yet. The first message starts a conversation."}
            </p>
          ) : (
            <ul className="space-y-0.5">
              {shown.map((conversation) => {
                const active = conversation.id === activeId;
                return (
                  <li key={conversation.id}>
                    {editing === conversation.id ? (
                      <input
                        // biome-ignore lint/a11y/noAutofocus: renaming is keyboard-first
                        autoFocus
                        value={draft}
                        onChange={(event) => setDraft(event.target.value)}
                        onBlur={commit}
                        onKeyDown={(event) => {
                          if (event.key === "Enter") commit();
                          if (event.key === "Escape") setEditing(null);
                        }}
                        className="w-full rounded-control border border-accent/50 bg-surface px-2.5 py-1.5 text-note outline-none"
                      />
                    ) : (
                      <button
                        type="button"
                        onClick={() => onSelect(conversation.id)}
                        className={`w-full rounded-control border px-2.5 py-2 text-left transition-colors ${
                          active
                            ? "border-line bg-surface text-ink"
                            : "border-transparent text-ink-soft hover:bg-surface hover:text-ink"
                        }`}
                      >
                        <span className="block truncate text-note leading-snug">
                          {conversation.title}
                        </span>
                        <span className="tnum mt-1 block truncate font-mono text-meta text-ink-muted">
                          {conversation.messages}{" "}
                          {conversation.messages === 1 ? "msg" : "msgs"} ·{" "}
                          {ago(conversation.updated_at, now)}
                        </span>
                      </button>
                    )}

                    {active && editing !== conversation.id && (
                      <div className="flex gap-4 px-2.5 pt-1.5 pb-2 text-meta text-ink-muted">
                        <button
                          type="button"
                          onClick={() => {
                            setEditing(conversation.id);
                            setDraft(conversation.title);
                          }}
                          className="transition-colors hover:text-ink"
                        >
                          Rename
                        </button>
                        <button
                          type="button"
                          onClick={() => onExport(conversation.id)}
                          className="transition-colors hover:text-ink"
                        >
                          Export
                        </button>
                        <button
                          type="button"
                          onClick={() => onDelete(conversation.id)}
                          className="transition-colors hover:text-danger"
                        >
                          Delete
                        </button>
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
        {/* Rows fade under the list edge instead of ending on a hard cut. */}
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 h-5 bg-gradient-to-t from-paper to-transparent"
        />
      </div>
    </aside>
  );
}
