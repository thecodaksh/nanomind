// Generates src-tauri/app-icon.png (1024x1024 RGBA) with no dependencies.
// Run: node scripts/make-icon.mjs, then `bun run icon` to derive the icon set.

import { writeFileSync } from "node:fs";
import { deflateSync } from "node:zlib";

const SIZE = 1024;
const SAMPLES = 3; // 3x3 supersampling per pixel
const INK = [23, 22, 15];
const PAPER = [247, 246, 243];
const ACCENT = [31, 95, 80];

const CRC_TABLE = (() => {
  const table = new Int32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c;
  }
  return table;
})();

function crc32(buffer) {
  let c = -1;
  for (const byte of buffer) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8);
  return (c ^ -1) >>> 0;
}

function chunk(type, data) {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const typed = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(typed));
  return Buffer.concat([length, typed, crc]);
}

const half = SIZE / 2;
const radius = 224; // corner radius of the tile
const inner = half - 0.5;

function insideTile(x, y) {
  const dx = Math.abs(x - inner) - (inner - radius);
  const dy = Math.abs(y - inner) - (inner - radius);
  if (dx <= 0 && dy <= 0) return true;
  const ox = Math.max(dx, 0);
  const oy = Math.max(dy, 0);
  return Math.hypot(ox, oy) <= radius;
}

function colorAt(x, y) {
  if (!insideTile(x, y)) return [0, 0, 0, 0];
  const d = Math.hypot(x - half, y - half);
  if (d <= 88) return [...ACCENT, 255];
  if (d >= 236 && d <= 300) return [...PAPER, 255];
  return [...INK, 255];
}

const raw = Buffer.alloc(SIZE * (SIZE * 4 + 1));
let offset = 0;

for (let y = 0; y < SIZE; y += 1) {
  raw[offset] = 0; // filter: none
  offset += 1;
  for (let x = 0; x < SIZE; x += 1) {
    let r = 0;
    let g = 0;
    let b = 0;
    let a = 0;
    for (let sy = 0; sy < SAMPLES; sy += 1) {
      for (let sx = 0; sx < SAMPLES; sx += 1) {
        const [cr, cg, cb, ca] = colorAt(
          x + (sx + 0.5) / SAMPLES,
          y + (sy + 0.5) / SAMPLES,
        );
        const alpha = ca / 255;
        r += cr * alpha;
        g += cg * alpha;
        b += cb * alpha;
        a += alpha;
      }
    }
    const count = SAMPLES * SAMPLES;
    if (a > 0) {
      raw[offset] = Math.round(r / a);
      raw[offset + 1] = Math.round(g / a);
      raw[offset + 2] = Math.round(b / a);
    }
    raw[offset + 3] = Math.round((a / count) * 255);
    offset += 4;
  }
}

const header = Buffer.alloc(13);
header.writeUInt32BE(SIZE, 0);
header.writeUInt32BE(SIZE, 4);
header[8] = 8; // bit depth
header[9] = 6; // RGBA
header[10] = 0;
header[11] = 0;
header[12] = 0;

const png = Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk("IHDR", header),
  chunk("IDAT", deflateSync(raw, { level: 9 })),
  chunk("IEND", Buffer.alloc(0)),
]);

writeFileSync("src-tauri/app-icon.png", png);
console.log(`wrote src-tauri/app-icon.png (${(png.length / 1024).toFixed(1)} KB)`);
