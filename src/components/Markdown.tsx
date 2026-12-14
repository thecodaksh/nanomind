import { type ReactNode, useEffect, useState } from "react";
import CopyButton from "./CopyButton";

/**
 * The Markdown subset a chat reply actually uses: headings, paragraphs,
 * emphasis, inline code, links, lists, quotes, rules and fenced code. It is
 * parsed into React elements, never HTML, so a model cannot inject markup, and
 * it works on a half-streamed answer (an unclosed fence renders as code).
 *
 * Blocks carry the character offset they started at, which is stable while more
 * text arrives and makes a real key — no array index is used as one.
 */

type Block =
  | { kind: "code"; at: number; lang: string; text: string }
  | { kind: "heading"; at: number; level: number; text: string }
  | { kind: "list"; at: number; ordered: boolean; start: number; items: Item[] }
  | { kind: "quote"; at: number; text: string }
  | { kind: "rule"; at: number }
  | { kind: "para"; at: number; text: string };

type Item = { at: number; text: string };

const FENCE = /^```\s*([\w+#.-]*)\s*$/;
const HEADING = /^(#{1,6})\s+(.*)$/;
const RULE = /^ {0,3}([-*_])(?:\s*\1){2,}\s*$/;
const ITEM = /^\s{0,3}(?:([-*+])|(\d{1,9})[.)])\s+(.*)$/;
const QUOTE = /^\s{0,3}>\s?(.*)$/;

function blockStart(line: string): boolean {
  return (
    FENCE.test(line.trim()) ||
    HEADING.test(line) ||
    RULE.test(line) ||
    QUOTE.test(line) ||
    ITEM.test(line)
  );
}

function parse(source: string): Block[] {
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  // Start offset of every line, so each block can key itself by position.
  const offsets = [0];
  for (const line of lines)
    offsets.push((offsets[offsets.length - 1] ?? 0) + line.length + 1);
  const offsetAt = (at: number) => offsets[at] ?? 0;

  const blocks: Block[] = [];
  let index = 0;

  while (index < lines.length) {
    const line = lines[index] ?? "";

    if (line.trim() === "") {
      index += 1;
      continue;
    }

    const fence = FENCE.exec(line.trim());
    if (fence) {
      const at = offsetAt(index);
      const code: string[] = [];
      index += 1;
      while (index < lines.length && (lines[index] ?? "").trim() !== "```") {
        code.push(lines[index] ?? "");
        index += 1;
      }
      if (index < lines.length) index += 1; // the closing fence
      blocks.push({ kind: "code", at, lang: fence[1] ?? "", text: code.join("\n") });
      continue;
    }

    const heading = HEADING.exec(line);
    if (heading) {
      blocks.push({
        kind: "heading",
        at: offsetAt(index),
        level: (heading[1] ?? "#").length,
        text: (heading[2] ?? "").trim(),
      });
      index += 1;
      continue;
    }

    if (RULE.test(line)) {
      blocks.push({ kind: "rule", at: offsetAt(index) });
      index += 1;
      continue;
    }

    if (QUOTE.test(line)) {
      const at = offsetAt(index);
      const quoted: string[] = [];
      while (index < lines.length) {
        const next = QUOTE.exec(lines[index] ?? "");
        if (!next) break;
        quoted.push(next[1] ?? "");
        index += 1;
      }
      blocks.push({ kind: "quote", at, text: quoted.join(" ").trim() });
      continue;
    }

    const item = ITEM.exec(line);
    if (item) {
      const ordered = item[2] !== undefined;
      const at = offsetAt(index);
      const items: Item[] = [];
      while (index < lines.length) {
        const next = ITEM.exec(lines[index] ?? "");
        if (!next || (next[2] !== undefined) !== ordered) break;
        items.push({ at: offsetAt(index), text: next[3] ?? "" });
        index += 1;
      }
      blocks.push({
        kind: "list",
        at,
        ordered,
        start: ordered ? Number.parseInt(item[2] ?? "1", 10) : 1,
        items,
      });
      continue;
    }

    const at = offsetAt(index);
    const paragraph = [line.trim()];
    index += 1;
    while (index < lines.length) {
      const next = lines[index] ?? "";
      if (next.trim() === "" || blockStart(next)) break;
      paragraph.push(next.trim());
      index += 1;
    }
    blocks.push({ kind: "para", at, text: paragraph.join(" ") });
  }

  return blocks;
}

const INLINE =
  /(`[^`\n]+`|\*\*[^*\n]+\*\*|__[^_\n]+__|\*[^*\n]+\*|_[^_\n]+_|\[[^\]\n]+\]\([^)\s]+\))/g;

function inline(text: string, key: string): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0;

  for (const match of text.matchAll(INLINE)) {
    const at = match.index ?? 0;
    if (at > last) out.push(text.slice(last, at));
    const token = match[0];
    const k = `${key}:${at}`;

    if (token.startsWith("`")) {
      out.push(
        <code key={k} className="rounded-key bg-surface px-1 py-0.5 font-mono text-meta">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith("**") || token.startsWith("__")) {
      out.push(
        <strong key={k} className="font-medium">
          {inline(token.slice(2, -2), k)}
        </strong>,
      );
    } else if (token.startsWith("[")) {
      const link = /^\[([^\]]+)\]\(([^)\s]+)\)$/.exec(token);
      const label = link?.[1] ?? "";
      const href = link?.[2] ?? "";
      if (link && /^https?:\/\//i.test(href)) {
        out.push(
          <a
            key={k}
            href={href}
            target="_blank"
            rel="noreferrer noopener"
            className="underline decoration-line underline-offset-2 hover:text-accent"
          >
            {inline(label, k)}
          </a>,
        );
      } else {
        // A relative or unknown scheme is shown as text, not as a live link.
        out.push(link ? label : token);
      }
    } else {
      out.push(<em key={k}>{inline(token.slice(1, -1), k)}</em>);
    }

    last = at + token.length;
  }

  if (last < text.length) out.push(text.slice(last));
  return out;
}

/** Sits at the end of the text being written, then fades once the reply stops. */
function Caret({ on }: { on: boolean }) {
  const [hold, setHold] = useState(on);

  useEffect(() => {
    if (on) {
      setHold(true);
      return;
    }
    const id = window.setTimeout(() => setHold(false), 180);
    return () => window.clearTimeout(id);
  }, [on]);

  if (!on && !hold) return null;
  return (
    <span aria-hidden="true" data-off={on ? undefined : ""} className="stream-caret" />
  );
}

function CodeBlock({ lang, text, end }: { lang: string; text: string; end?: ReactNode }) {
  return (
    <div className="mt-2 overflow-hidden rounded-control border border-line first:mt-0">
      <div className="flex items-center justify-between gap-3 border-b border-line bg-surface px-2.5 py-1 font-mono text-meta text-ink-muted">
        <span>{lang || "code"}</span>
        <CopyButton text={text} />
      </div>
      <pre className="overflow-x-auto px-3 py-2 font-mono text-meta leading-relaxed">
        <code>
          {text}
          {end}
        </code>
      </pre>
    </div>
  );
}

export default function Markdown({
  text,
  writing = false,
}: {
  text: string;
  writing?: boolean;
}) {
  const blocks = parse(text);
  const last = blocks.length - 1;
  const end = <Caret on={writing} />;

  return (
    <div>
      {blocks.map((block, index) => {
        const tail = index === last ? end : null;
        switch (block.kind) {
          case "code":
            return (
              <CodeBlock key={block.at} lang={block.lang} text={block.text} end={tail} />
            );
          case "heading": {
            const Tag = block.level <= 2 ? "h2" : "h3";
            return (
              <Tag
                key={block.at}
                className={
                  block.level <= 2
                    ? "mt-4 text-body font-medium first:mt-0"
                    : "mt-3 text-note font-medium first:mt-0"
                }
              >
                {inline(block.text, `h${block.at}`)}
                {tail}
              </Tag>
            );
          }
          case "list":
            return block.ordered ? (
              <ol
                key={block.at}
                start={block.start}
                className="mt-2 list-decimal space-y-1 pl-5 first:mt-0"
              >
                {block.items.map((item, itemIndex) => (
                  <li key={item.at}>
                    {inline(item.text, `l${item.at}`)}
                    {itemIndex === block.items.length - 1 ? tail : null}
                  </li>
                ))}
              </ol>
            ) : (
              <ul key={block.at} className="mt-2 list-disc space-y-1 pl-5 first:mt-0">
                {block.items.map((item, itemIndex) => (
                  <li key={item.at}>
                    {inline(item.text, `l${item.at}`)}
                    {itemIndex === block.items.length - 1 ? tail : null}
                  </li>
                ))}
              </ul>
            );
          case "quote":
            return (
              <blockquote
                key={block.at}
                className="mt-2 border-l border-line pl-3 text-ink-soft first:mt-0"
              >
                {inline(block.text, `q${block.at}`)}
                {tail}
              </blockquote>
            );
          case "rule":
            return (
              <div key={block.at}>
                <hr className="my-3 border-line" />
                {tail}
              </div>
            );
          default:
            return (
              <p key={block.at} className="mt-2 leading-relaxed first:mt-0">
                {inline(block.text, `p${block.at}`)}
                {tail}
              </p>
            );
        }
      })}
    </div>
  );
}
