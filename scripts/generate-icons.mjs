#!/usr/bin/env node
/**
 * ConsultingCraft — Deterministic Brand & Ribbon Toolbar Icon PNG Generator
 *
 * Pure Node.js (node:zlib + node:fs + node:path + node:url) with zero external
 * dependencies. Emits valid RGBA PNG files (color type 6, bit depth 8) with
 * deterministic DEFLATE output (no timestamps or random bytes).
 *
 * Outputs (under --out-dir, default artifacts/icons):
 *   - icon-{16,32,64,80,96,192}.png
 *   - favicon.png (32x32)
 *   - ribbon/<name>-64.png (large buttons), -32.png (small buttons), -16.png (menus)
 */

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { deflateSync } from "node:zlib";

const PNG_SIGNATURE = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
const ICON_SIZES = [16, 32, 64, 80, 96, 192];

const NAVY_MID = [0x1b, 0x36, 0x5d, 0xff];
const TEAL = [0x00, 0xa8, 0x96, 0xff];
const WHITE = [0xff, 0xff, 0xff, 0xff];
const TRANSPARENT = [0x00, 0x00, 0x00, 0x00];

const CRC_TABLE = new Uint32Array(256);
for (let i = 0; i < 256; i++) {
  let c = i;
  for (let k = 0; k < 8; k++) {
    c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  CRC_TABLE[i] = c >>> 0;
}

function crc32(buffer) {
  let crc = 0xffffffff;
  for (let i = 0; i < buffer.length; i++) {
    crc = CRC_TABLE[(crc ^ buffer[i]) & 0xff] ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function makeChunk(type, data) {
  const typeBuf = Buffer.from(type, "ascii");
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcInput = Buffer.concat([typeBuf, data]);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function encodePngRgba(width, height, rgba) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc(height * (1 + stride));
  for (let y = 0; y < height; y++) {
    const rowOffset = y * (1 + stride);
    raw[rowOffset] = 0;
    rgba.copy(raw, rowOffset + 1, y * stride, (y + 1) * stride);
  }

  const compressed = deflateSync(raw, { level: 9 });
  return Buffer.concat([
    PNG_SIGNATURE,
    makeChunk("IHDR", ihdr),
    makeChunk("IDAT", compressed),
    makeChunk("IEND", Buffer.alloc(0)),
  ]);
}

function inRoundedRect(u, v, x, y, w, h, r) {
  const cx = Math.min(Math.max(u, x + r), x + w - r);
  const cy = Math.min(Math.max(v, y + r), y + h - r);
  const dx = u - cx;
  const dy = v - cy;
  return dx * dx + dy * dy <= r * r;
}

function inCircle(u, v, cx, cy, r) {
  const dx = u - cx;
  const dy = v - cy;
  return dx * dx + dy * dy <= r * r;
}

function distToSegment(u, v, x1, y1, x2, y2) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const lenSq = dx * dx + dy * dy;
  if (lenSq === 0) return Math.hypot(u - x1, v - y1);
  const t = Math.max(0, Math.min(1, ((u - x1) * dx + (v - y1) * dy) / lenSq));
  return Math.hypot(u - (x1 + t * dx), v - (y1 + t * dy));
}

function sampleBrandIcon(u, v) {
  if (!inRoundedRect(u, v, 0.04, 0.04, 0.92, 0.92, 0.18)) return TRANSPARENT;
  if (inRoundedRect(u, v, 0.18, 0.78, 0.64, 0.055, 0.027)) return TEAL;
  if (inRoundedRect(u, v, 0.21, 0.51, 0.15, 0.23, 0.025)) return WHITE;
  if (inRoundedRect(u, v, 0.425, 0.36, 0.15, 0.38, 0.025)) return TEAL;
  if (inRoundedRect(u, v, 0.64, 0.21, 0.15, 0.53, 0.025)) return WHITE;
  return NAVY_MID;
}

// The ribbon: a grey line holds the picture, the solid shape is what you get, the pale one its second part.
// Both colors read on the light and the dark ribbon; MARK is the one of the panels (`Look.mark`).
const MARK = [0x00, 0x9e, 0x8d, 0xff];
const PALE = [0x00, 0x9e, 0x8d, 0x80];
const GREY = [0x82, 0x8a, 0x94, 0xff];
/** The one line weight, in points. */
const LINE = 1.5;

/** Layers are `[color, test]` in points; the first one that covers the point wins. `TRANSPARENT` cuts a hole. */
const glyph = (points, layers) => (u, v) => layers.find(([, covers]) => covers(u * points, v * points))?.[0] ?? TRANSPARENT;
const any = (...tests) => (x, y) => tests.some((t) => t(x, y));
const both = (...tests) => (x, y) => tests.every((t) => t(x, y));
const not = (a) => (x, y) => !a(x, y);
const box = (x, y, w, h, r = 1) => (u, v) => inRoundedRect(u, v, x, y, w, h, Math.min(r, w / 2, h / 2));
const frame = (x, y, w, h, r = 2, t = LINE) => both(box(x, y, w, h, r), not(box(x + t, y + t, w - 2 * t, h - 2 * t, Math.max(r - t, 0))));
const disc = (cx, cy, r) => (u, v) => inCircle(u, v, cx, cy, r);
const ring = (cx, cy, r, t = LINE) => both(disc(cx, cy, r), not(disc(cx, cy, r - t)));
const oval = (cx, cy, rx, ry) => (x, y) => ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1;
/** Everything between two angles around a point, in degrees clockwise from twelve o'clock. */
const sector = (cx, cy, from, to) => (x, y) => {
  const angle = ((Math.atan2(x - cx, cy - y) * 180) / Math.PI + 360) % 360;
  return from < to ? angle >= from && angle < to : angle >= from || angle < to;
};

/** A path of M, L, H, V, C and Z as lists of points, one for each M; a curve becomes 16 short lines. */
function polylines(d) {
  const lists = [];
  let [x, y] = [0, 0];
  const to = (nx, ny) => lists.at(-1).push(([x, y] = [nx, ny]));
  for (const [, command, rest] of d.matchAll(/([MLHVCZ])([^MLHVCZ]*)/g)) {
    const n = rest.split(/[ ,]+/).filter(Boolean).map(Number);
    if (command === "M") lists.push([]);
    if (command === "M" || command === "L") to(n[0], n[1]);
    if (command === "H") to(n[0], y);
    if (command === "V") to(x, n[0]);
    if (command === "Z") to(...lists.at(-1)[0]);
    if (command === "C") {
      const [x0, y0] = [x, y];
      const at = (t, a, b, c, e) => a * (1 - t) ** 3 + 3 * b * t * (1 - t) ** 2 + 3 * c * t ** 2 * (1 - t) + e * t ** 3;
      for (let i = 1; i <= 16; i++) to(at(i / 16, x0, n[0], n[2], n[4]), at(i / 16, y0, n[1], n[3], n[5]));
    }
  }
  return lists;
}
const segments = (d) => polylines(d).flatMap((list) => list.slice(1).map((point, i) => [...list[i], ...point]));
/** A line along a path, with round ends and corners. */
const stroke = (d, t = LINE) => {
  const lines = segments(d);
  return (x, y) => lines.some((l) => distToSegment(x, y, ...l) <= t / 2);
};
/** The inside of a closed path, grown by `r` all round, which also rounds its corners. */
const area = (d, r = 0) => {
  const [lines, edge] = [segments(d), stroke(d, 2 * r)];
  const inside = (x, y) => lines.reduce((is, [x1, y1, x2, y2]) => (y1 > y !== y2 > y && x < x1 + ((x2 - x1) * (y - y1)) / (y2 - y1) ? !is : is), false);
  return (x, y) => inside(x, y) || (r > 0 && edge(x, y));
};
const letterA = (x, y, w, h, t = LINE) =>
  stroke(`M${x} ${y + h}L${x + w / 2} ${y}L${x + w} ${y + h}M${x + w * 0.19} ${y + h * 0.62}H${x + w * 0.81}`, t);

/** The same picture seen another way: `to` says where a point of the new one lies in the old one. */
const seen = (layers, to) => layers.map(([color, covers]) => [color, (x, y) => covers(...to(x, y))]);
const mirrored = (layers) => seen(layers, (x, y) => [16 - x, y]);
const upright = (layers) => seen(layers, (x, y) => [y, x]);
const upsideDown = (layers) => seen(layers, (x, y) => [x, 16 - y]);
const turned = (covers, degrees, cx, cy) => {
  const [c, s] = [Math.cos((degrees * Math.PI) / 180), Math.sin((degrees * Math.PI) / 180)];
  return (x, y) => covers(cx + (x - cx) * c + (y - cy) * s, cy - (x - cx) * s + (y - cy) * c);
};

/** The cells a chart comes from, in the ribbon of Excel. */
const cells = [GREY, any(frame(1.5, 2.5, 17, 14, 2.5), stroke("M2.5 7.75H17.5M2.5 12H17.5M9.5 3.5V15.5"))];

/** Large buttons, on 32 points. */
const LARGE_ICONS = {
  // From the cells to a chart.
  "xl-create-chart": [
    [MARK, any(box(15.5, 23, 4, 7, 1.25), box(21, 18.5, 4, 11.5, 1.25), box(26.5, 21, 4, 9, 1.25))],
    [GREY, stroke("M6.75 20V26H11.5M8.75 23.25L11.75 26L8.75 28.75")],
    cells,
  ],
  // The same chart, fetched again.
  "xl-update-chart": [
    [MARK, any(box(15.5, 23, 4, 7, 1.25), box(21, 18.5, 4, 11.5, 1.25), box(26.5, 21, 4, 9, 1.25))],
    [GREY, any(both(ring(7, 24.5, 5.5), not(sector(7, 24.5, 20, 100))), stroke("M12.75 18.75V22.75H8.75"))],
    cells,
  ],
  charts: [
    [GREY, any(stroke("M2.75 27.75H29.25M7 11.5L16 7.5L25 3.5"), disc(7, 11.5, 2), disc(16, 7.5, 2), disc(25, 3.5, 2))],
    [MARK, any(box(4, 18, 6, 8.5, 2), box(13, 14, 6, 12.5, 2), box(22, 10, 6, 16.5, 2))],
  ],
  diagrams: [
    [MARK, any(disc(16, 18, 5.5), disc(16, 6, 4.25), disc(5.5, 25.5, 4.25), disc(26.5, 25.5, 4.25))],
    [GREY, stroke("M16 6V18L5.5 25.5M16 18L26.5 25.5")],
  ],
  agenda: [
    [TRANSPARENT, any(disc(8, 16, 1.25), stroke("M12.25 15.75H22.25"))],
    [MARK, box(5, 13, 22, 6, 2)],
    [GREY, any(frame(2, 5, 28, 22, 3.5), disc(8, 9.75, 1.25), disc(8, 22.25, 1.25), stroke("M12.25 9.75H24.25M12.25 22.25H24.25"))],
  ],
  slides: [
    [MARK, box(6, 14, 9, 9, 1.5)],
    [PALE, box(17, 14, 9, 9, 1.5)],
    [GREY, any(frame(2, 5, 28, 22, 3.5), stroke("M6.75 9.75H17.25"))],
  ],
  parts: [
    [MARK, any(box(3, 3, 12, 12, 2), box(17, 19, 12, 8, 2))],
    [
      GREY,
      any(
        stroke(
          "M19.25 3.75H26.75C27.58 3.75 28.25 4.42 28.25 5.25V10.75C28.25 11.58 27.58 12.25 26.75 12.25H23.5L20.25 15.5V12.25H19.25C18.42 12.25 17.75 11.58 17.75 10.75V5.25C17.75 4.42 18.42 3.75 19.25 3.75Z",
        ),
        ring(9, 23, 6),
      ),
    ],
  ],
  library: [
    [MARK, any(box(4, 5, 6, 21.5, 1.5), turned(box(21.5, 8.5, 6, 18, 1.5), -13, 25, 26.5))],
    [PALE, box(11.5, 9, 6, 17.5, 1.5)],
    [GREY, stroke("M2.75 27.75H29.25")],
  ],
  theme: [
    [MARK, any(disc(9.5, 17, 2.5), disc(11.5, 10.5, 2.5), disc(18, 8.5, 2.5), disc(23.5, 13, 2.5))],
    [
      GREY,
      stroke(
        "M16 3.75C8.6 3.75 3.75 9.2 3.75 16C3.75 22.9 8.9 28.25 15.3 28.25C17.8 28.25 18.7 26.6 18.1 24.7C17.3 22.2 18.9 20.75 21.2 20.75H24.2C27 20.75 28.25 19 28.25 16C28.25 9 23 3.75 16 3.75Z",
      ),
    ],
  ],
  "clean-up": [
    [TRANSPARENT, stroke("M10.7 15.9L16.1 21.3")],
    [MARK, area("M13.2 11.8L20.2 18.8C18.8 23.6 15.4 27.2 10.4 29C7 27.4 4.6 25 3 21.6C7.8 20.2 11.4 16.8 13.2 11.8Z")],
    [PALE, area("M25 17.5C25.6 21 26.5 21.9 30 22.5C26.5 23.1 25.6 24 25 27.5C24.4 24 23.5 23.1 20 22.5C23.5 21.9 24.4 21 25 17.5Z")],
    [GREY, stroke("M27.5 4.5L18.6 13.4", 2.5)],
  ],
};

const sameWidth = [
  [MARK, box(1, 1, 14, 3.5)],
  [PALE, box(1, 11, 14, 3.5)],
  [GREY, stroke("M3.25 7.75H12.75M3.75 6L2 7.75L3.75 9.5M12.25 6L14 7.75L12.25 9.5")],
];
const alignLeft = [
  [MARK, box(4, 3, 11, 4)],
  [PALE, box(4, 9, 7, 4)],
  [GREY, stroke("M1.75 1.75V14.25")],
];
const alignCenter = [
  [MARK, box(2, 3, 11.5, 4)],
  [PALE, box(4, 9, 7.5, 4)],
  [GREY, stroke("M7.75 1.25V14.75")],
];
const distribute = [
  [MARK, box(5.5, 3, 5, 10)],
  [GREY, stroke("M1.75 1.75V14.25M14.25 1.75V14.25")],
];
const swapArrow = stroke("M9 2.75H12.25V6.5M10.25 4.75L12.25 6.75L14.25 4.75");

/** Small buttons, on 16 points. */
const SMALL_ICONS = {
  "smart-text": [
    [MARK, stroke("M4.25 6.25H6.75M4.25 9.25H6.75M11.75 7.75H14.75M13.25 6.5V9.5")],
    [GREY, frame(1, 2, 9, 12)],
  ],
  pentagon: [[MARK, area("M2 4H9.6L13.8 8L9.6 12H2Z", 1)]],
  "smart-connector": [
    [MARK, box(9, 9.5, 6, 5.5)],
    [GREY, any(frame(1, 1, 7, 5.5, 1.5), stroke("M3.75 6V12.25H9"))],
  ],
  "smart-table": [
    [MARK, box(1, 2, 14, 4.5, 1.25)],
    [GREY, any(frame(1, 2, 14, 12), stroke("M2 9.75H14M7.75 6V13"))],
  ],
  harvey: [
    [MARK, both(disc(8, 8, 4.75), sector(8, 8, 0, 270))],
    [GREY, ring(8, 8, 7)],
  ],
  // A shield, ticked.
  check: [
    [MARK, stroke("M5.25 7.75L7.25 9.75L10.75 6", 1.75)],
    [GREY, stroke("M8 1.5L13.5 3.5V8C13.5 11.25 11.25 13.5 8 14.75C4.75 13.5 2.5 11.25 2.5 8V3.5Z")],
  ],
  // Lines of a list and a raised 1.
  cite: [
    [MARK, stroke("M11.5 3.75L13.25 2.25V7.75", 1.75)],
    [GREY, stroke("M2 4.5H8.5M2 8.5H8.5M2 12.5H12")],
  ],
  // Marked words, and a number to go after them.
  "cite-add": [
    [MARK, stroke("M12 1.5V7.5M9 4.5H15", 1.75)],
    [PALE, box(2, 8, 8, 6)],
    [GREY, stroke("M1.75 14.25H10.25")],
  ],
  checkbox: [
    [MARK, stroke("M4.75 8.25L7 10.5L11.25 5.75", 2)],
    [GREY, frame(1.5, 1.5, 13, 13, 3)],
  ],
  // Here the weight of the lines is what you get.
  "line-style": [
    [MARK, box(1, 6, 14, 3, 0.75)],
    [GREY, any(box(1, 2, 14, 1), stroke("M1.75 12.75H3.75M7 12.75H9M12.25 12.75H14.25"))],
  ],
  "data-links": [
    [MARK, turned(frame(6.5, 5, 9.25, 6, 3), -45, 8, 8)],
    [GREY, turned(frame(0.25, 5, 9.25, 6, 3), -45, 8, 8)],
  ],
  datasheet: [
    [MARK, both(box(1, 2, 14, 12, 1.25), not(box(5, 5.5, 11, 9, 0)))],
    [GREY, any(frame(1, 2, 14, 12), stroke("M5 9.75H14M9.75 5V13"))],
  ],
  "excel-link": [
    [MARK, any(frame(5.5, 10.25, 5.75, 4.5, 2.25), frame(9.25, 10.25, 5.75, 4.5, 2.25))],
    [TRANSPARENT, box(4.5, 9, 13, 8, 3)],
    [MARK, box(1, 1, 13, 4, 1.25)],
    [GREY, any(frame(1, 1, 13, 11.5), stroke("M2 7.75H13"))],
  ],
  "external-data": [
    [MARK, oval(8, 4, 6, 2.5)],
    [GREY, stroke("M2.75 4.5V12C2.75 14.9 13.25 14.9 13.25 12V4.5M2.75 8.2C2.75 11 13.25 11 13.25 8.2")],
  ],
  "linked-slide": [
    [MARK, any(frame(3.5, 6, 5.5, 4, 2), frame(7, 6, 5.5, 4, 2))],
    [GREY, frame(1, 2.5, 14, 11)],
  ],
  "text-field": [
    [MARK, letterA(4.75, 4.75, 6.5, 6.5)],
    [GREY, stroke("M4 2.25H1.75V13.75H4M12 2.25H14.25V13.75H12")],
  ],
  symbol: [
    [MARK, stroke("M2.25 13.25H6V11.3C4.1 10.2 3 8.6 3 6.8C3 4.1 5.2 2.25 8 2.25C10.8 2.25 13 4.1 13 6.8C13 8.6 11.9 10.2 10 11.3V13.25H13.75")],
  ],
  "same-width": sameWidth,
  "same-height": upright(sameWidth),
  "same-size": [
    [MARK, box(6, 6, 9, 9)],
    [TRANSPARENT, box(5, 5, 12, 12, 2)],
    [GREY, frame(1, 1, 9, 9, 1.5)],
  ],
  "align-left": alignLeft,
  "align-right": mirrored(alignLeft),
  "align-top": upright(alignLeft),
  "align-bottom": upsideDown(upright(alignLeft)),
  "align-center": alignCenter,
  "align-middle": upright(alignCenter),
  "distribute-across": distribute,
  "distribute-down": upright(distribute),
  "fit-text": [
    [MARK, letterA(4.25, 4.25, 7.5, 7.5)],
    [GREY, frame(1, 1, 14, 14)],
  ],
  swap: [
    [MARK, box(1, 1, 6, 6)],
    [PALE, box(9, 9, 6, 6)],
    [GREY, any(swapArrow, turned(swapArrow, 180, 8, 8))],
  ],
  "replace-font": [
    [MARK, letterA(6.875, 6.875, 7.75, 7.25, 1.75)],
    [GREY, any(letterA(1.25, 1.75, 5, 5), stroke("M9 2.25H12.75V4.25"))],
  ],
  scale: [
    [MARK, any(box(1, 8, 7, 7), stroke("M8.5 7.5L11.25 4.75M8.75 4.75H11.25V7.25"))],
    [GREY, stroke("M1.75 5V3.25C1.75 2.42 2.42 1.75 3.25 1.75H12.75C13.58 1.75 14.25 2.42 14.25 3.25V12.75C14.25 13.58 13.58 14.25 12.75 14.25H11")],
  ],
  "smart-painter": [
    [MARK, any(box(1, 1.5, 10.5, 4), box(5.5, 10.5, 3.5, 4.5))],
    [GREY, stroke("M12 3.5H14.25V7.75H7.25V10")],
  ],
  decimal: [
    [MARK, stroke("M8 10.25V11C8 12 7.6 12.7 6.9 13.3", 2)],
    [GREY, any(frame(1, 2.5, 5, 9, 2.5), frame(10, 2.5, 5, 9, 2.5))],
  ],
  language: [
    [GREY, stroke("M2.75 8.25H13.25")],
    [MARK, both(oval(8, 8, 3.5, 7), not(oval(8, 8, 2, 5.5)))],
    [GREY, ring(8, 8, 7)],
  ],
  send: [
    [MARK, stroke("M6.75 9.25L14 2M9.5 1.75H14.25V6.5")],
    [TRANSPARENT, stroke("M6.5 10L14.5 2M9 1.5H14.5V5.5", 4.5)],
    [GREY, frame(1, 4.5, 12, 10)],
  ],
  save: [
    [MARK, stroke("M7.75 1.5V10.5M4.75 7.75L7.75 10.75L10.75 7.75")],
    [TRANSPARENT, stroke("M7.75 0V8", 4.5)],
    [GREY, frame(1, 4.5, 14, 10)],
  ],
  video: [
    [MARK, area("M6.5 5.5L10.75 8L6.5 10.5Z", 0.5)],
    [GREY, frame(1, 2.5, 14, 11, 2.5)],
  ],
  help: [
    [MARK, any(stroke("M5.9 6.3C5.9 5 6.8 4.25 8 4.25C9.2 4.25 10.1 5 10.1 6.1C10.1 7.6 8 7.7 8 9.4"), disc(8, 11.6, 0.95))],
    [GREY, ring(8, 8, 7)],
  ],
  tips: [
    [MARK, stroke("M6.5 13.25H9.5M8 6.75V10.5")],
    [GREY, stroke("M5.5 11C5.5 9.6 3.25 8.6 3.25 5.9C3.25 3.3 5.3 1.5 8 1.5C10.7 1.5 12.75 3.3 12.75 5.9C12.75 8.6 10.5 9.6 10.5 11Z")],
  ],
  about: [
    [MARK, any(stroke("M7.75 7.75V11"), disc(7.75, 4.75, 1.05))],
    [GREY, ring(7.75, 8, 6.75)],
  ],
  power: [
    [MARK, stroke("M8 1.75V7.25")],
    [GREY, any(both(ring(8, 8.84, 6.5), sector(8, 8.84, 36, 324)), disc(4.6, 4.2, 0.75), disc(11.4, 4.2, 0.75))],
  ],
  training: [
    [MARK, area("M8 2L15.5 5.75L8 9.5L0.5 5.75Z")],
    [GREY, any(area("M3.75 9V11.5C5.8 13.7 10.2 13.7 12.25 11.5V9L8 11.1Z"), box(14, 6, 1, 5.5))],
  ],
};

// PowerPoint for Mac draws a menu picture at one point per pixel, so here all edges lie on whole points and lines are 1 thick.
const ground = [GREY, box(1, 14, 14, 1)];
const axes = [GREY, stroke("M1.5 1V14.5H15", 1)];
/** Turns columns into bars: the ground goes to the left. */
const asBars = (layers) => seen(layers, (x, y) => [y, 16 - x]);

const stackedColumns = [
  [MARK, any(box(1, 10, 4, 3), box(6, 9, 4, 4), box(11, 8, 4, 5))],
  [PALE, any(box(1, 7, 4, 2), box(6, 4, 4, 4), box(11, 1, 4, 6))],
  ground,
];
const fullColumns = [
  [MARK, any(box(1, 9, 4, 4), box(6, 5, 4, 8), box(11, 7, 4, 6))],
  [PALE, any(box(1, 1, 4, 7), box(6, 1, 4, 3), box(11, 1, 4, 5))],
  ground,
];
const clusteredColumns = [
  [MARK, any(box(1, 6, 3, 7), box(9, 1, 3, 12))],
  [PALE, any(box(4, 9, 3, 4), box(12, 5, 3, 8))],
  ground,
];
const slide = [GREY, frame(0, 1, 16, 14, 2, 1)];
const cog = (cx, cy, r, teeth, hole) =>
  both(any(disc(cx, cy, r), ...Array.from({ length: teeth }, (_, i) => turned(box(cx - 1, cy - r - 1.5, 2, 3, 0.5), (360 / teeth) * i, cx, cy))), not(disc(cx, cy, hole)));
/** A third of a turn: an arrow that starts at an angle. */
const loopArrow = (from) => {
  const [s, c] = [Math.sin(((from + 62) * Math.PI) / 180), Math.cos(((from + 62) * Math.PI) / 180)];
  const at = (out, on) => `${8 + (5.5 + out) * s + on * c} ${8 - (5.5 + out) * c + on * s}`;
  return any(both(ring(8, 8, 6.5, 2), sector(8, 8, from, from + 62)), area(`M${at(-3, 0)}L${at(3, 0)}L${at(0, 4)}Z`));
};
const hexagon = (cx, cy) => area(`M${cx} ${cy - 3}L${cx + 2.6} ${cy - 1.5}V${cy + 1.5}L${cx} ${cy + 3}L${cx - 2.6} ${cy + 1.5}V${cy - 1.5}Z`, 0.75);

// The themes of the Color menu in their first three colors.
const themeColumns = (id) => {
  const theme = JSON.parse(readFileSync(new URL(`../crates/cc-charts/themes/${id}.json`, import.meta.url), "utf8"));
  const rgba = (hex) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16)).concat(0xff);
  return [0, 1, 2].map((i) => [rgba(theme.series[i]), box(1 + 5 * i, 8 - 3 * i, 4, 8 + 3 * i, 0)]);
};

const MENU_ICONS = {
  ...Object.fromEntries(["house", "deep_blue", "forest", "crimson", "garnet", "slate"].map((id) => [`look-${id.replace("_", "-")}`, themeColumns(id)])),
  // Theirs are not known here, so the same columns in grey.
  "look-own": [[GREY, any(box(1, 8, 4, 8, 0), box(6, 5, 4, 11, 0), box(11, 2, 4, 14, 0))]],

  "chart-stacked-col": stackedColumns,
  "chart-stacked-bar": asBars(stackedColumns),
  "chart-stacked100-col": fullColumns,
  "chart-stacked100-bar": asBars(fullColumns),
  "chart-clustered-col": clusteredColumns,
  "chart-clustered-bar": asBars(clusteredColumns),
  "chart-line": [[MARK, any(stroke("M2 10L6 5L10 8L14 2", 2), ...[[2.5, 10.5], [5.5, 5.5], [10.5, 8.5], [13.5, 2.5]].map(([x, y]) => disc(x, y, 1.8)))], ground],
  "chart-line-combo": [
    [MARK, stroke("M2 6L6 2.5L10 4.5L14 2", 2)],
    [PALE, any(box(1, 10, 4, 3), box(6, 7, 4, 6), box(11, 6, 4, 7))],
    ground,
  ],
  "chart-area": [
    [MARK, area("M1 13V9L5 7L10 10L15 6V13Z")],
    [PALE, area("M1 9V4L5 1L10 5L15 1V6L10 10L5 7Z")],
    ground,
  ],
  "chart-waterfall": [
    [MARK, any(box(0, 8, 3, 5), box(12, 2, 3, 11))],
    [PALE, any(box(4, 5, 3, 3), box(8, 2, 3, 3))],
    [GREY, box(0, 14, 15, 1)],
  ],
  "chart-mekko": [
    [MARK, any(box(1, 8, 6, 5), box(8, 4, 4, 9), box(13, 10, 2, 3))],
    [PALE, any(box(1, 1, 6, 6), box(8, 1, 4, 2), box(13, 1, 2, 8))],
    ground,
  ],
  "chart-pie": [
    [PALE, both(disc(8, 8, 7), box(8, 0, 8, 8, 0))],
    [MARK, both(disc(7, 9, 7), not(box(7, 0, 9, 9, 0)))],
  ],
  "chart-doughnut": [
    [TRANSPARENT, any(box(7, 0, 1, 8, 0), box(0, 7, 8, 1, 0))],
    [PALE, both(ring(8, 8, 7, 4), sector(8, 8, 270, 0))],
    [MARK, ring(8, 8, 7, 4)],
  ],
  "chart-scatter": [
    [MARK, any(disc(5.5, 10.5, 1.7), disc(8.5, 7.5, 1.7), disc(13.5, 3.5, 1.7))],
    [PALE, any(disc(5.5, 4.5, 1.7), disc(12.5, 9.5, 1.7))],
    axes,
  ],
  "chart-bubble": [
    [MARK, any(disc(6.5, 8.5, 3.5), disc(12.5, 10.5, 1.7))],
    [PALE, disc(12.5, 3.5, 2.5)],
    axes,
  ],
  "chart-gantt": [
    [MARK, any(box(1, 4, 7, 3), box(9, 12, 6, 3))],
    [PALE, box(5, 8, 6, 3)],
    [GREY, box(1, 1, 14, 1)],
  ],
  // Squares on their intervals beside the line of no effect, and the overall diamond under them.
  "chart-forest": [
    [MARK, any(box(3, 1, 3, 3, 0.5), box(0, 2, 8, 1, 0), box(10, 6, 3, 3, 0.5), box(7, 7, 9, 1, 0), area("M1 12.5L5 10L9 12.5L5 15Z"))],
    [GREY, box(9, 0, 1, 16)],
  ],
  // Two curves that step down from the same start.
  "chart-km": [
    [MARK, stroke("M4 2H8V5H12V8H14", 2)],
    [PALE, stroke("M4 5V8H7V11H12", 2)],
    axes,
  ],
  // A map that was folded twice.
  "chart-map": [
    [MARK, area("M6 1L10 3V15L6 13Z")],
    [PALE, any(area("M1 3L5 1V13L1 15Z"), area("M11 3L15 1V13L11 15Z"))],
  ],
  highlight: [[MARK, box(6, 1, 4, 12)], [GREY, any(box(1, 8, 4, 5), box(11, 6, 4, 7))], ground],

  "axis-value": [[MARK, stroke("M5.5 1V15M2 2H5.5M2 8H5.5M2 14H5.5")], [GREY, any(box(8, 9, 3, 6), box(12, 5, 3, 10))]],
  "axis-legend": [[MARK, box(1, 2, 4, 4)], [PALE, box(1, 10, 4, 4)], [GREY, any(box(7, 3, 8, 2), box(7, 11, 8, 2))]],
  // Two columns of their own charts that reach to one line.
  "axis-same-scale": [[MARK, box(0, 1, 16, 2, 0)], [GREY, any(box(2, 3, 4, 12), box(10, 8, 4, 7))], ground],

  "deco-cagr": [[MARK, stroke("M2 8L13 2.5M9 2H14V7", 2)], [GREY, any(box(1, 11, 4, 2), box(6, 9, 4, 4), box(11, 8, 4, 5))], ground],
  "deco-diff": [[MARK, any(box(7, 3, 2, 7, 0), area("M8 0.5L11.5 4.5H4.5Z"), area("M8 12.5L11.5 8.5H4.5Z"))], [GREY, any(box(0, 11, 4, 2), box(12, 1, 4, 12))], [GREY, box(0, 14, 16, 1)]],
  "deco-series-diff": [
    [MARK, stroke("M8 10V2M5.5 4.5L8 2L10.5 4.5", 2)],
    [PALE, any(box(0, 6, 4, 3), box(12, 1, 4, 8))],
    [GREY, any(box(0, 10, 4, 3), box(12, 10, 4, 3), box(0, 14, 16, 1))],
  ],
  "deco-value-line": [
    [MARK, any(box(0, 5, 4, 2, 0.5), box(6, 5, 4, 2, 0.5), box(12, 5, 4, 2, 0.5))],
    [TRANSPARENT, box(0, 4, 16, 4, 0)],
    [GREY, any(box(1, 9, 4, 4), box(6, 1, 4, 12), box(11, 10, 4, 3))],
    ground,
  ],
  "deco-bracket": [[MARK, stroke("M2 5V2H14V5", 2)], [GREY, any(box(1, 9, 4, 4), box(6, 7, 4, 6), box(11, 10, 4, 3))], ground],
  "deco-series-bracket": [
    [MARK, stroke("M10 2H13V7H10", 2)],
    [PALE, any(box(1, 1, 6, 3), box(1, 5, 6, 3))],
    [GREY, box(1, 9, 6, 4)],
    ground,
  ],
  "deco-axis-break": [
    [MARK, stroke("M2 7L14 4M2 11L14 8")],
    [TRANSPARENT, area("M0 7.5L16 3.5V7.5L0 11.5Z")],
    [GREY, box(4, 1, 8, 12)],
    ground,
  ],

  "diagram-wheel": [
    [MARK, disc(7.5, 7.5, 2.5)],
    [TRANSPARENT, any(box(7, 0, 1, 16, 0), box(0, 7, 16, 1, 0))],
    [MARK, both(ring(7.5, 7.5, 7.5, 3), any(box(0, 0, 7, 7, 0), box(8, 8, 8, 8, 0)))],
    [PALE, ring(7.5, 7.5, 7.5, 3)],
  ],
  "diagram-loop": [
    [MARK, any(loopArrow(30), loopArrow(150))],
    [PALE, loopArrow(270)],
  ],
  "diagram-hub": [
    [MARK, any(disc(7.5, 7.5, 2.5), disc(7.5, 1.5, 1.7), disc(7.5, 13.5, 1.7), disc(1.5, 7.5, 1.7), disc(13.5, 7.5, 1.7))],
    [GREY, stroke("M7.5 2V13M2 7.5H13", 1)],
  ],
  "diagram-cogs": [[MARK, cog(5.5, 10, 3.8, 8, 1.5)], [PALE, cog(12, 3.8, 2.2, 6, 0.8)]],
  "diagram-route": [
    [MARK, any(disc(2.5, 7.5, 2.5), disc(13, 3, 2.5))],
    [PALE, disc(13, 12, 2.5)],
    [GREY, stroke("M5 7.5C9 7.5 7.5 3 10.5 3M5 7.5C9 7.5 7.5 12 10.5 12", 1)],
  ],
  "diagram-streams": [
    [MARK, any(box(1, 7, 10, 2, 0.5), area("M10 3.5L15 8L10 12.5Z", 0.5))],
    [PALE, stroke("M1 2.5H3C6 2.5 5.5 5.5 9 5.5M1 13.5H3C6 13.5 5.5 10.5 9 10.5", 2)],
  ],
  "diagram-cards": [
    [MARK, any(box(1, 2, 4, 4), box(6, 2, 4, 4), box(11, 2, 4, 4))],
    [PALE, any(box(1, 7, 4, 7), box(6, 7, 4, 7), box(11, 7, 4, 7))],
  ],
  "diagram-ribbons": [
    [MARK, any(area("M1 1H11L9 3.5L11 6H1Z"), area("M1 9H11L9 11.5L11 14H1Z"))],
    [PALE, any(area("M1 6H4V8Z"), area("M1 14H4V16Z"))],
    [GREY, any(box(12, 3, 4, 1), box(12, 11, 4, 1))],
  ],
  "diagram-board": [
    [MARK, box(1, 1, 14, 4)],
    [PALE, any(...[1, 6, 11].flatMap((x) => [box(x, 6, 4, 4), box(x, 11, 4, 4)]))],
  ],
  "diagram-layers": [
    [MARK, any(area("M8 1L10 5H6Z"), area("M3 11H13L15 15H1Z"))],
    [PALE, area("M5.5 6H10.5L12.5 10H3.5Z")],
  ],
  "diagram-cluster": [[MARK, any(hexagon(4, 4.7), hexagon(8, 11.3))], [PALE, hexagon(12, 4.7)]],
  "diagram-jigsaw": [
    [MARK, any(box(1, 1, 7, 7), disc(9, 4.5, 1.5), box(8, 8, 7, 7), disc(7, 11.5, 1.5))],
    [TRANSPARENT, any(disc(9, 4.5, 2.5), disc(7, 11.5, 2.5))],
    [PALE, any(box(9, 1, 6, 6), box(1, 9, 6, 6))],
  ],
  "diagram-overlaps": [
    [MARK, both(disc(5.5, 8, 5.5), disc(10.5, 8, 5.5))],
    [PALE, any(disc(5.5, 8, 5.5), disc(10.5, 8, 5.5))],
  ],
  "diagram-meters": [
    [TRANSPARENT, box(0, 12, 16, 4, 0)],
    [MARK, both(ring(8, 12, 8, 3), sector(8, 12, 270, 40))],
    [PALE, both(ring(8, 12, 8, 3), sector(8, 12, 47, 90))],
    [GREY, box(5, 10, 6, 2)],
  ],

  // A slide in solid color with its picture on the right, as our title slides have it.
  "slide-title": [
    [PALE, both(disc(16, 15, 7), box(0, 1, 16, 14, 2))],
    [TRANSPARENT, any(disc(16, 15, 8), box(2, 4, 7, 2, 0.5), box(2, 7, 4, 2, 0.5))],
    [MARK, box(0, 1, 16, 14, 2)],
  ],
  agenda: [[MARK, box(2, 6, 12, 4)], slide, [GREY, any(box(3, 4, 9, 1, 0.5), box(3, 11, 9, 1, 0.5))]],
  "section-chapter": [[TRANSPARENT, any(box(3, 5, 8, 2, 0.5), box(3, 9, 5, 1, 0.5))], [MARK, box(0, 1, 16, 14, 2)]],
  "section-sub": [[MARK, any(box(3, 5, 8, 2, 0.5), box(3, 9, 5, 1, 0.5))], slide],
  "slide-table": [[MARK, box(2, 3, 12, 3)], [PALE, any(box(2, 7, 12, 2, 0.5), box(2, 10, 12, 3, 0.5))], slide],
  "slide-chart": [[MARK, any(box(3, 9, 2, 4, 0.5), box(7, 6, 2, 7, 0.5), box(11, 3, 2, 10, 0.5))], slide],
  "slide-chart-takeaway": [[MARK, any(box(2, 8, 2, 5, 0.5), box(5, 4, 2, 9, 0.5))], [PALE, box(9, 3, 5, 10)], slide],
  "slide-two-columns": [[MARK, box(2, 3, 5, 10)], [PALE, box(9, 3, 5, 10)], slide],
  "slide-three-columns": [[MARK, any(box(2, 3, 3, 10), box(11, 3, 3, 10))], [PALE, box(6, 3, 4, 10)], slide],
  "slide-two-charts": [[MARK, any(box(2, 9, 2, 4, 0.5), box(5, 5, 2, 8, 0.5))], [PALE, any(box(9, 7, 2, 6, 0.5), box(12, 3, 2, 10, 0.5))], slide],
  "slide-four-charts": [
    [MARK, any(box(2, 5, 2, 2, 0), box(5, 3, 2, 4, 0), box(9, 9, 2, 4, 0), box(12, 11, 2, 2, 0))],
    [PALE, any(box(9, 5, 2, 2, 0), box(12, 3, 2, 4, 0), box(2, 9, 2, 4, 0), box(5, 11, 2, 2, 0))],
    slide,
  ],
  "slide-from-to": [[MARK, any(box(11, 3, 3, 10), area("M6 5L9.5 8L6 11Z"))], [PALE, box(2, 3, 3, 10)], slide],
  "slide-summary": [
    [MARK, any(box(2, 3, 2, 2, 0.5), box(2, 7, 2, 2, 0.5), box(2, 11, 2, 2, 0.5))],
    [PALE, any(box(6, 3, 8, 2, 0.5), box(6, 7, 8, 2, 0.5), box(6, 11, 8, 2, 0.5))],
    slide,
  ],

  "part-title": [[MARK, box(2, 3, 12, 3)], [GREY, any(box(2, 8, 12, 1), box(2, 10, 12, 1), box(2, 12, 7, 1))], slide],
  "part-subtitle": [[MARK, box(2, 6, 9, 2, 0.5)], [GREY, any(box(2, 3, 12, 2, 0.5), box(2, 10, 12, 1), box(2, 12, 7, 1))], slide],
  "part-tracker": [[MARK, box(2, 3, 5, 2, 0.5)], [GREY, any(box(2, 6, 12, 2, 0.5), box(2, 10, 12, 1), box(2, 12, 7, 1))], slide],
  "part-sticker": [[MARK, box(9, 3, 5, 4)], [GREY, any(box(2, 3, 5, 2, 0.5), box(2, 9, 12, 1), box(2, 11, 7, 1))], slide],
  "part-heading": [[MARK, box(2, 3, 12, 2, 0.5)], [GREY, any(box(3, 10, 2, 3, 0), box(7, 7, 2, 6, 0), box(11, 9, 2, 4, 0))], slide],
  "part-callout": [[TRANSPARENT, any(box(3, 4, 10, 1), box(3, 7, 6, 1))], [MARK, area("M2 2H14V9H8L4 13V9H2Z", 1)]],
  "part-marker": [[TRANSPARENT, stroke("M6.5 5.5L8 4.5V11.5", 2)], [MARK, disc(8, 8, 7)]],
  "part-frame": [
    [MARK, both(frame(0, 0, 16, 16, 1, 2), not(any(box(5, 0, 2, 16, 0), box(9, 0, 2, 16, 0), box(0, 5, 16, 2, 0), box(0, 9, 16, 2, 0))))],
    [GREY, box(5, 5, 6, 6)],
  ],
  "part-oval": [
    [MARK, both(ring(8, 8, 8, 2), (x, y) => ((Math.atan2(y - 8, x - 8) / Math.PI + 1) * 180 + 11) % 45 < 23)],
    [GREY, box(5, 5, 6, 6)],
  ],
  "part-takeaway-box": [[MARK, box(2, 10, 12, 3)], [GREY, any(box(3, 6, 2, 3, 0), box(7, 3, 2, 6, 0), box(11, 5, 2, 4, 0))], slide],
  "part-takeaway-column": [[MARK, box(9, 3, 5, 10)], [GREY, any(box(2, 8, 2, 5, 0), box(5, 4, 2, 9, 0))], slide],
  "part-source": [[MARK, any(box(2, 10, 9, 1, 0), box(2, 12, 6, 1, 0))], [GREY, any(box(3, 6, 2, 3, 0), box(7, 3, 2, 6, 0), box(11, 5, 2, 4, 0))], slide],

  "color-fill": [
    [MARK, any(both(area("M7 3.5L11.5 8L7 12.5L2.5 8Z"), (x, y) => y >= 8), area("M14 9L15 12H13Z", 0.75))],
    [GREY, any(stroke("M7 2.5L12.5 8L7 13.5L1.5 8Z"), stroke("M5 0.75L8 3.75"))],
  ],
};

function renderIcon(size, sampler) {
  const rgba = Buffer.alloc(size * size * 4);
  const subSamples = size <= 32 ? 8 : 4;
  const invSub = 1 / subSamples;
  const totalSamples = subSamples * subSamples;

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let rAcc = 0;
      let gAcc = 0;
      let bAcc = 0;
      let aAcc = 0;

      for (let sy = 0; sy < subSamples; sy++) {
        const v = (y + (sy + 0.5) * invSub) / size;
        for (let sx = 0; sx < subSamples; sx++) {
          const u = (x + (sx + 0.5) * invSub) / size;
          const color = sampler(u, v);
          const alpha = color[3] / 255;
          rAcc += color[0] * alpha;
          gAcc += color[1] * alpha;
          bAcc += color[2] * alpha;
          aAcc += alpha;
        }
      }

      const outIdx = (y * size + x) * 4;
      const avgA = aAcc / totalSamples;
      if (avgA > 0) {
        rgba[outIdx] = Math.round(rAcc / aAcc);
        rgba[outIdx + 1] = Math.round(gAcc / aAcc);
        rgba[outIdx + 2] = Math.round(bAcc / aAcc);
        rgba[outIdx + 3] = Math.round(avgA * 255);
      } else {
        rgba[outIdx] = 0;
        rgba[outIdx + 1] = 0;
        rgba[outIdx + 2] = 0;
        rgba[outIdx + 3] = 0;
      }
    }
  }

  return encodePngRgba(size, size, rgba);
}

const currentDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(currentDir, "..");
const outDirIdx = process.argv.indexOf("--out-dir");
const outDirArg = outDirIdx >= 0 && process.argv[outDirIdx + 1] ? process.argv[outDirIdx + 1] : null;
const assetsDir = outDirArg ? resolve(repoRoot, outDirArg) : resolve(repoRoot, "artifacts/icons");
const ribbonDir = resolve(assetsDir, "ribbon");

mkdirSync(assetsDir, { recursive: true });
mkdirSync(ribbonDir, { recursive: true });

for (const size of ICON_SIZES) {
  const png = renderIcon(size, sampleBrandIcon);
  const target = resolve(assetsDir, `icon-${size}.png`);
  writeFileSync(target, png);
  console.log(`[icons] Wrote ${target} (${size}x${size}, ${png.length} bytes)`);
  if (size === 32) {
    const faviconPath = resolve(assetsDir, "favicon.png");
    writeFileSync(faviconPath, png);
    console.log(`[icons] Wrote ${faviconPath} (${size}x${size}, ${png.length} bytes)`);
  }
}

/** Pixels of the files, points of the drawings. */
for (const [size, points, icons] of [[64, 32, LARGE_ICONS], [32, 16, SMALL_ICONS], [16, 16, MENU_ICONS]]) {
  for (const [name, layers] of Object.entries(icons)) {
    writeFileSync(resolve(ribbonDir, `${name}-${size}.png`), renderIcon(size, glyph(points, layers)));
  }
  console.log(`[icons] Wrote ${Object.keys(icons).length} Ribbon PNG icons of ${size} px to ${ribbonDir}`);
}
