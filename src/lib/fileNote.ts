/** A text file carried inside a user message. The model still receives the text. */
export type FileNote = {
  name: string;
  bytes: number;
  text: string;
};

const START = "<<<file ";
const END = "\n<<<end file>>>";

/** Store a file after the typed note. The chat renders this as a file, not as text. */
export function packFile(
  note: string,
  file: { name: string; bytes: number; text: string },
): string {
  const block = `${START}${JSON.stringify({ name: file.name, bytes: file.bytes })}>>>\n${file.text}${END}`;
  const trimmed = note.trimEnd();
  return trimmed ? `${trimmed}\n\n${block}` : block;
}

/**
 * Split a user message into the words they typed and, if present, one file.
 * Messages saved before the file card used `Attached file name (N KiB):`.
 */
export function splitFile(content: string): { note: string; file: FileNote | null } {
  return splitPacked(content) ?? splitLegacy(content) ?? { note: content, file: null };
}

function splitPacked(content: string): { note: string; file: FileNote } | null {
  const at = content.indexOf(START);
  if (at < 0) return null;
  if (at !== 0 && !content.slice(0, at).endsWith("\n\n")) return null;
  const headerEnd = content.indexOf(">>>", at + START.length);
  if (headerEnd < 0) return null;
  let meta: { name?: unknown; bytes?: unknown };
  try {
    meta = JSON.parse(content.slice(at + START.length, headerEnd)) as {
      name?: unknown;
      bytes?: unknown;
    };
  } catch {
    return null;
  }
  if (typeof meta.name !== "string" || typeof meta.bytes !== "number") return null;
  const bodyStart = headerEnd + 4;
  const end = content.lastIndexOf(END);
  if (end < bodyStart || !content.endsWith(END)) return null;
  return {
    note: content.slice(0, at).trim(),
    file: { name: meta.name, bytes: meta.bytes, text: content.slice(bodyStart, end) },
  };
}

function splitLegacy(content: string): { note: string; file: FileNote } | null {
  const match = content.match(/(?:^|\n\n)Attached file (.+?) \((\d+) KiB\):\n([\s\S]*)$/);
  if (
    !match ||
    match.index === undefined ||
    match[1] === undefined ||
    match[2] === undefined
  ) {
    return null;
  }
  const kib = Number(match[2]);
  if (!Number.isFinite(kib)) return null;
  return {
    note: content.slice(0, match.index).trim(),
    file: {
      name: match[1],
      bytes: kib * 1024,
      text: match[3] ?? "",
    },
  };
}

/** The letters after the last dot, upper case, for the file card. */
export function fileExt(name: string): string {
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot === name.length - 1) return "FILE";
  return name.slice(dot + 1).toUpperCase();
}
