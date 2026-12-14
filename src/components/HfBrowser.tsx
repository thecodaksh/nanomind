import { useEffect, useState } from "react";
import { hfFiles, hfKey, hfSearch } from "../lib/api";
import type { Hardware, HfFile, HfRepo, LocalModel, ModelProgress } from "../lib/types";
import { Chevron } from "./icons";

const GIB = 1_073_741_824;

function gb(bytes: number): string {
  return (bytes / GIB).toFixed(2);
}

function downloads(count: number): string {
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
  if (count >= 1_000) return `${(count / 1_000).toFixed(1)}k`;
  return String(count);
}

/**
 * Search Hugging Face for GGUF repos and download one quant. Nothing is fetched
 * until this section asks for it; the list starts from the most-downloaded
 * GGUF repos, which is the closest thing to "everything that runs here".
 */
export default function HfBrowser({
  hardware,
  library,
  progress,
  busy,
  onDownload,
}: {
  hardware: Hardware | null;
  library: LocalModel[];
  progress: Record<string, ModelProgress>;
  busy: boolean;
  onDownload: (file: HfFile) => void;
}) {
  const [query, setQuery] = useState("");
  const [repos, setRepos] = useState<HfRepo[]>([]);
  const [files, setFiles] = useState<Record<string, HfFile[]>>({});
  const [searching, setSearching] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const run = async (text: string) => {
    setSearching(true);
    setError(null);
    try {
      setRepos(await hfSearch(text));
    } catch (cause) {
      setError(String(cause));
      setRepos([]);
    } finally {
      setSearching(false);
    }
  };

  // One request when the page opens: the popular list. Never on its own after.
  // biome-ignore lint/correctness/useExhaustiveDependencies: run once on mount
  useEffect(() => {
    void run("");
  }, []);

  const open = async (repo: string) => {
    if (files[repo]) return;
    try {
      const list = await hfFiles(repo);
      setFiles((previous) => ({ ...previous, [repo]: list }));
    } catch (cause) {
      setError(String(cause));
    }
  };

  const ramGb = hardware?.ram_gb ?? null;
  const has = (file: HfFile) =>
    library.some(
      (entry) =>
        entry.repo === file.repo &&
        entry.path.toLowerCase().endsWith(file.name.toLowerCase()),
    );

  return (
    <>
      <h2 className="mt-10 flex flex-wrap items-baseline gap-x-2 text-note font-medium">
        Hugging Face
        <span className="text-meta font-normal text-ink-muted">
          GGUF · every quant each repo publishes
        </span>
      </h2>

      <form
        onSubmit={(event) => {
          event.preventDefault();
          void run(query);
        }}
        className="mt-3 flex items-center gap-2"
      >
        <input
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Search GGUF repos, e.g. qwen3.5, gemma, phi"
          className="h-8 min-w-0 flex-1 rounded-control border border-line bg-surface px-3 text-note outline-none placeholder:text-ink-muted focus:border-accent/60"
        />
        <button
          type="submit"
          disabled={searching}
          className="h-8 shrink-0 rounded-control border border-line bg-surface px-3 text-note transition-colors hover:border-ink-muted/50 disabled:opacity-40"
        >
          {searching ? "searching" : "search"}
        </button>
      </form>

      <p className="mt-2 font-mono text-meta text-ink-muted">
        {query.trim() === ""
          ? "most downloaded GGUF repos"
          : `matches for ${query.trim()}`}
        {ramGb !== null ? ` · ${ramGb.toFixed(1)} GB RAM` : ""}
      </p>

      {error && (
        <p className="mt-3 border-l border-danger/40 pl-3 text-note leading-relaxed text-danger">
          {error}
        </p>
      )}

      {repos.length === 0 && !searching && !error && (
        <p className="mt-3 text-note text-ink-soft">No repo matched that search.</p>
      )}

      <ul className="mt-2 divide-y divide-line border-y border-line">
        {repos.map((repo) => {
          const list = files[repo.id];
          return (
            <li key={repo.id} className="py-3">
              <details
                className="group"
                onToggle={(event) => {
                  if (event.currentTarget.open) void open(repo.id);
                }}
              >
                <summary className="flex cursor-pointer list-none items-start gap-2 [&::-webkit-details-marker]:hidden">
                  <Chevron className="mt-0.5 size-4 shrink-0 text-ink-muted transition-transform group-open:rotate-90" />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-mono text-note">{repo.id}</span>
                    <span className="tnum mt-1 block font-mono text-meta text-ink-muted">
                      {downloads(repo.downloads)} downloads · {repo.likes} likes ·{" "}
                      {list ? `${list.length} GGUF` : "files on open"}
                    </span>
                  </span>
                </summary>

                {!list ? (
                  <p className="mt-2 ml-6 border-l border-line pl-3 text-meta text-ink-muted">
                    reading the file list…
                  </p>
                ) : (
                  <ul className="mt-2 ml-6 space-y-1 border-l border-line pl-3">
                    {list.map((file) => {
                      const key = hfKey(file);
                      const event = progress[key];
                      const here = has(file);
                      const fits =
                        ramGb !== null && file.size_bytes / GIB <= ramGb * 0.75;
                      return (
                        <li key={`${file.repo}:${file.path}`} className="py-1">
                          <div className="flex items-start justify-between gap-3">
                            <span className="min-w-0">
                              <span className="block truncate font-mono text-meta">
                                {file.name}
                              </span>
                              <span className="tnum mt-0.5 block font-mono text-meta text-ink-muted">
                                {file.quant || "quant"} · {gb(file.size_bytes)} GB
                                {ramGb !== null &&
                                  (fits ? "" : " · larger than this machine's memory")}
                                {here ? " · in library" : ""}
                              </span>
                            </span>
                            {here ? (
                              <span className="shrink-0 pt-0.5 font-mono text-meta text-ink-muted">
                                added
                              </span>
                            ) : (
                              <button
                                type="button"
                                onClick={() => onDownload(file)}
                                disabled={busy || event !== undefined}
                                className="h-7 shrink-0 rounded-control border border-line bg-surface px-2.5 text-meta transition-colors hover:border-ink-muted/50 disabled:opacity-40"
                              >
                                {event ? "downloading" : "download"}
                              </button>
                            )}
                          </div>
                          {event && (
                            <div className="mt-1.5">
                              <div className="relative h-0.5 w-full overflow-hidden bg-line">
                                <div
                                  className="absolute inset-0 origin-left bg-accent transition-transform duration-200"
                                  style={{
                                    transform: `scaleX(${
                                      event.total > 0
                                        ? Math.min(
                                            100,
                                            (event.done / event.total) * 100,
                                          ) / 100
                                        : 0
                                    })`,
                                  }}
                                />
                              </div>
                              <span className="tnum mt-1 block font-mono text-meta text-ink-muted">
                                {gb(event.done)} / {gb(event.total)} GB
                              </span>
                            </div>
                          )}
                        </li>
                      );
                    })}
                    {list.length === 0 && (
                      <li className="py-1 text-meta text-ink-muted">
                        No verifiable GGUF in this repo.
                      </li>
                    )}
                  </ul>
                )}
              </details>
            </li>
          );
        })}
      </ul>
    </>
  );
}
