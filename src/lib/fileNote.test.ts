import { expect, test } from "bun:test";
import { fileExt, packFile, splitFile } from "./fileNote";

test("a packed file renders as a card, not as the file body", () => {
  const stored = packFile("check this", {
    name: "notes.json",
    bytes: 1800,
    text: '{"ok":true}',
  });
  const shown = splitFile(stored);
  expect(shown.note).toBe("check this");
  expect(shown.file?.name).toBe("notes.json");
  expect(shown.file?.text).toBe('{"ok":true}');
  expect(shown.note.includes('{"ok":true}')).toBe(false);
});

test("a file-only message has no typed note", () => {
  const stored = packFile("  ", { name: "a.ts", bytes: 4, text: "let a" });
  expect(splitFile(stored).note).toBe("");
  expect(splitFile(stored).file?.name).toBe("a.ts");
});

test("older attached-file lines still split", () => {
  const stored = 'look\n\nAttached file key.json (2 KiB):\n{"a":1}';
  const shown = splitFile(stored);
  expect(shown.note).toBe("look");
  expect(shown.file?.name).toBe("key.json");
  expect(shown.file?.text).toBe('{"a":1}');
});

test("plain text stays plain text", () => {
  expect(splitFile("hello").file).toBeNull();
  expect(fileExt("notes.json")).toBe("JSON");
  expect(fileExt("Makefile")).toBe("FILE");
});
