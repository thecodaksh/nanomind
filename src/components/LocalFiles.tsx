import { useState } from "react";
import { scanLocalModels } from "../lib/api";
import { fileFits } from "../lib/fit";
import type { LocalCandidate, LocalModel } from "../lib/types";

const GIB = 1_073_741_824;

function gb(bytes: number): string {
  return (bytes / GIB).toFixed(2);
}

/**
 * GGUFs the user already has: add one by path, or scan the Downloads folder for
 * files a browser put there. Registering never copies or moves the file.
 */
export default function LocalFiles({
  local,
  defaultModel,
  running,
  engineModel,
  ramGb,
  busy,
  onAdd,
  onRemove,
  onSelect,
  onSetDefault,
}: {
  local: LocalModel[];
  defaultModel: string | null;
  running: boolean;
  engineModel: string;
  ramGb: number | null;
  busy: boolean;
  onAdd: (path: string) => Promise<void>;
  onRemove: (id: string) => void;
  onSelect: (id: string) => void;
  onSetDefault: (id: string) => void;
}) {
  const [path, setPath] = useState("");
  const [scanning, setScanning] = useState(false);
  const [candidates, setCandidates] = useState<LocalCandidate[] | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    const value = path.trim();
    if (!value) return;
    setError(null);
    setNote(null);
    try {
      await onAdd(value);
      setPath("");
      setNote("added");
    } catch (cause) {
      setError(String(cause));
    }
  };

  const scan = async () => {
    setScanning(true);
    setError(null);
    setNote(null);
    try {
      const found = await scanLocalModels();
      setCandidates(found);
      if (found.length === 0) setNote("no GGUF files in Downloads");
    } catch (cause) {
      setError(String(cause));
    } finally {
      setScanning(false);
    }
  };

  return (
    <>
      <h2 className="mt-10 flex flex-wrap items-baseline gap-x-2 text-note font-medium">
        Local files
        <span className="text-meta font-normal text-ink-muted">
          any GGUF already on this machine
        </span>
      </h2>

      <p className="mt-2 max-w-xl text-note leading-relaxed text-ink-muted">
        Downloaded a model yourself? Point NanoMind at the file. It is hashed once, listed
        here, and loaded where it sits — never copied into NanoMind's folder.
      </p>

      <form
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
        className="mt-3 flex items-center gap-2"
      >
        <input
          value={path}
          onChange={(event) => setPath(event.target.value)}
          placeholder="C:\Users\you\Downloads\model-Q4_K_M.gguf"
          className="h-8 min-w-0 flex-1 rounded-control border border-line bg-surface px-3 font-mono text-meta outline-none placeholder:text-ink-muted focus:border-accent/60"
        />
        <button
          type="submit"
          disabled={busy || !path.trim()}
          className="h-8 shrink-0 rounded-control border border-line bg-surface px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
        >
          add file
        </button>
        <button
          type="button"
          onClick={() => void scan()}
          disabled={scanning}
          className="h-8 shrink-0 rounded-control border border-line bg-surface px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
        >
          {scanning ? "scanning" : "scan Downloads"}
        </button>
      </form>

      {error && (
        <p className="mt-2 border-l border-danger/40 pl-3 text-note leading-relaxed text-danger">
          {error}
        </p>
      )}
      {note && !error && (
        <p className="mt-2 font-mono text-meta text-ink-muted">{note}</p>
      )}

      {candidates && candidates.length > 0 && (
        <ul className="mt-3 divide-y divide-line border-y border-line">
          {candidates.map((candidate) => (
            <li
              key={candidate.path}
              className="flex items-start justify-between gap-3 py-2"
            >
              <span className="min-w-0">
                <span className="block truncate font-mono text-meta">
                  {candidate.path}
                </span>
                <span className="tnum mt-0.5 block font-mono text-meta text-ink-muted">
                  {gb(candidate.size_bytes)} GB
                </span>
              </span>
              {candidate.registered ? (
                <span className="shrink-0 font-mono text-meta text-ink-muted">added</span>
              ) : (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    setError(null);
                    void onAdd(candidate.path)
                      .then(() => {
                        setCandidates((previous) =>
                          (previous ?? []).map((item) =>
                            item.path === candidate.path
                              ? { ...item, registered: true }
                              : item,
                          ),
                        );
                      })
                      .catch((cause) => setError(String(cause)));
                  }}
                  className="h-7 shrink-0 rounded-control border border-line bg-surface px-2.5 text-meta transition-colors hover:border-ink-muted/50 disabled:opacity-40"
                >
                  add
                </button>
              )}
            </li>
          ))}
        </ul>
      )}

      {local.length === 0 ? (
        <p className="mt-3 text-note text-ink-soft">
          No local files added yet. Any GGUF works, whatever its quant or size.
        </p>
      ) : (
        <ul className="mt-3 divide-y divide-line border-y border-line">
          {local.map((entry) => {
            const active = running ? engineModel === entry.id : false;
            const isDefault = defaultModel === entry.id;
            return (
              <li key={entry.id} className="flex items-start justify-between gap-3 py-3">
                <span className="min-w-0">
                  <span className="block truncate text-note">
                    {entry.name}
                    <span className="ml-2 font-mono text-meta text-ink-muted">
                      {entry.repo || "local file"}
                    </span>
                    {active && (
                      <span className="ml-2 font-mono text-meta text-accent">loaded</span>
                    )}
                  </span>
                  <span className="tnum mt-1 block font-mono text-meta text-ink-muted">
                    {gb(entry.size_bytes)} GB
                    {fileFits(entry.size_bytes, ramGb) ? "" : " · larger than RAM"} ·{" "}
                    {entry.path}
                  </span>
                  <span className="mt-0.5 block font-mono text-meta text-ink-muted">
                    sha256 {entry.sha256.slice(0, 16)}…
                  </span>
                </span>

                <span className="flex shrink-0 items-start gap-2.5 pt-0.5">
                  {isDefault ? (
                    <span className="flex h-7 items-center font-mono text-meta text-ink">
                      default
                    </span>
                  ) : (
                    <button
                      type="button"
                      onClick={() => onSetDefault(entry.id)}
                      disabled={busy}
                      className="h-7 text-meta text-ink-muted transition-colors hover:text-ink disabled:opacity-40"
                    >
                      make default
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => onRemove(entry.id)}
                    disabled={busy || active}
                    className="h-7 text-meta text-ink-muted transition-colors hover:text-danger disabled:opacity-40"
                  >
                    remove
                  </button>
                  <button
                    type="button"
                    onClick={() => onSelect(entry.id)}
                    disabled={busy || active}
                    className="h-7 shrink-0 rounded-control border border-line bg-surface px-2.5 text-meta transition-colors hover:border-ink-muted/50 disabled:opacity-40"
                  >
                    {active ? "in use" : "use"}
                  </button>
                </span>
              </li>
            );
          })}
        </ul>
      )}

      <p className="mt-3 text-meta leading-relaxed text-ink-muted">
        Removing a local file only forgets it — the GGUF stays on disk.
      </p>
    </>
  );
}
