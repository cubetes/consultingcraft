#!/usr/bin/env node
/**
 * Writes the icons for the parts of a diagram: crates/cc-charts/src/figure/icon_set.rs
 *
 * They come from Fluent UI System Icons, Copyright (c) 2020 Microsoft Corporation, MIT License, which this project
 * already installs for the add-in (`@fluentui/react-icons`). PowerPoint draws a free shape from one path only, so the
 * outlines of an icon become one: a line leads to each hole and back, and has no width.
 *
 * Usage: node scripts/diagram-icons.mjs <folder of @fluentui/react-icons> [--check <folder for pictures>]
 */

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/** Theirs, what we call it, and other words that find it in the search. Parts get them in this order, so the first ones are common and quick to draw. */
const ICONS = {
  Target: ["Target", "goal aim objective focus"],
  People: ["People", "users customers group"],
  DataTrending: ["Trend", "growth chart increase results"],
  Lightbulb: ["Idea", "light bulb innovation insight"],
  Settings: ["Gear", "settings process operations"],
  Shield: ["Shield", "safety security protection risk"],
  Clock: ["Clock", "time hours"],
  Star: ["Star", "favorite quality best"],
  Organization: ["Organization", "hierarchy structure chart"],
  Chat: ["Chat", "message conversation feedback talk"],
  Heart: ["Heart", "love care health"],
  Flag: ["Flag", "milestone country goal"],
  Person: ["Person", "user customer employee profile"],
  Headset: ["Service", "headset support help call center"],
  Megaphone: ["Megaphone", "marketing announcement campaign"],
  Cart: ["Cart", "shopping buy purchase sales"],
  Search: ["Search", "find magnifier research analysis"],
  DataBarVertical: ["Bars", "chart data statistics results"],
  Document: ["Document", "file page report paper"],
  Key: ["Key", "access password solution"],
  PeopleTeam: ["Team", "people group staff"],
  Handshake: ["Handshake", "partner deal agreement contract"],
  Rocket: ["Rocket", "launch start speed"],
  Trophy: ["Trophy", "win winner success cup"],
  Ribbon: ["Award", "ribbon medal prize certificate"],
  ThumbLike: ["Thumb up", "like good approve"],
  CheckmarkCircle: ["Done", "check complete approved"],
  Checkmark: ["Check", "tick yes done ok"],
  ClipboardTask: ["Checklist", "clipboard tasks plan audit"],
  Calendar: ["Calendar", "date schedule plan month"],
  Timer: ["Timer", "stopwatch time speed deadline"],
  Call: ["Call", "phone telephone contact"],
  Mail: ["Mail", "email letter envelope contact"],
  Receipt: ["Receipt", "invoice bill costs"],
  Edit: ["Pencil", "edit write design"],
  Eye: ["Eye", "view vision look transparency"],
  DataPie: ["Pie", "chart share data"],
  Money: ["Money", "cash dollar euro finance budget"],
  Wallet: ["Wallet", "money spend budget"],
  Savings: ["Savings", "piggy bank money cost"],
  Payment: ["Card", "credit payment pay"],
  BuildingBank: ["Bank", "finance institution government"],
  Tag: ["Tag", "price label offer"],
  Gift: ["Gift", "present reward benefit"],
  Box: ["Box", "package product delivery"],
  VehicleTruckProfile: ["Truck", "delivery transport logistics supply"],
  Airplane: ["Plane", "travel flight airplane"],
  VehicleShip: ["Ship", "boat transport export freight"],
  Location: ["Place", "location pin address site"],
  Map: ["Map", "route region journey"],
  Globe: ["Globe", "world international global web"],
  Home: ["Home", "house"],
  Building: ["Building", "office company headquarters"],
  BuildingFactory: ["Factory", "production manufacturing plant industry"],
  BuildingRetail: ["Shop", "store retail market"],
  Briefcase: ["Briefcase", "business work job portfolio"],
  Wrench: ["Wrench", "tool repair maintenance"],
  PuzzlePiece: ["Puzzle piece", "solution fit integration"],
  Layer: ["Layers", "stack levels platform"],
  Link: ["Link", "connection chain network"],
  LockClosed: ["Lock", "security private closed"],
  Scales: ["Scales", "balance law justice legal compare"],
  Warning: ["Warning", "risk danger alert problem"],
  Laptop: ["Laptop", "computer technology digital"],
  Phone: ["Phone", "mobile smartphone app"],
  Cloud: ["Cloud", "software online storage"],
  Database: ["Database", "data storage server"],
  Bot: ["Robot", "automation artificial intelligence bot"],
  Flash: ["Bolt", "energy power flash fast electricity"],
  ArrowSync: ["Cycle", "sync repeat refresh loop change"],
  LeafOne: ["Leaf", "environment sustainability nature green"],
  Drop: ["Drop", "water liquid oil blood"],
  WeatherSunny: ["Sun", "weather day energy light"],
  Beaker: ["Flask", "science laboratory research chemistry"],
  Pill: ["Pill", "medicine drug pharma tablet"],
  Stethoscope: ["Stethoscope", "doctor health medical"],
  HeartPulse: ["Heartbeat", "pulse health medical"],
  HatGraduation: ["Learning", "education training graduation school"],
};

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const [library, , pictures] = process.argv.slice(2);
if (!library) throw new Error("Which folder has @fluentui/react-icons?");

const theirs = new Map();
const folder = resolve(library, "lib/sizedIcons");
for (const file of readdirSync(folder).filter((f) => f.endsWith(".js"))) {
  for (const [, name, paths] of readFileSync(resolve(folder, file), "utf8").matchAll(/createFluentIcon\('(\w+?)24Filled', "24", \[([^\]]*)\]/g)) {
    theirs.set(name, JSON.parse(`[${paths}]`).join(""));
  }
}

/** An arc of SVG as curves of a quarter at most. */
function arc([x0, y0], rx, ry, turn, isLarge, isClockwise, [x, y]) {
  if (x0 === x && y0 === y) return [];
  const phi = (turn * Math.PI) / 180;
  const [cos, sin] = [Math.cos(phi), Math.sin(phi)];
  const [dx, dy] = [(x0 - x) / 2, (y0 - y) / 2];
  const [u, v] = [cos * dx + sin * dy, cos * dy - sin * dx];
  const grow = Math.max(1, Math.sqrt((u * u) / (rx * rx) + (v * v) / (ry * ry)));
  [rx, ry] = [rx * grow, ry * grow];
  const rest = Math.max(0, (rx * rx * ry * ry - rx * rx * v * v - ry * ry * u * u) / (rx * rx * v * v + ry * ry * u * u));
  const f = (isLarge === isClockwise ? -1 : 1) * Math.sqrt(rest);
  const [cu, cv] = [(f * rx * v) / ry, (-f * ry * u) / rx];
  const center = [cos * cu - sin * cv + (x0 + x) / 2, sin * cu + cos * cv + (y0 + y) / 2];
  const from = Math.atan2((v - cv) / ry, (u - cu) / rx);
  let sweep = Math.atan2((-v - cv) / ry, (-u - cu) / rx) - from;
  if (isClockwise && sweep < 0) sweep += 2 * Math.PI;
  if (!isClockwise && sweep > 0) sweep -= 2 * Math.PI;
  const count = Math.ceil(Math.abs(sweep) / (Math.PI / 2) - 1e-3);
  const k = (4 / 3) * Math.tan(sweep / count / 4);
  const at = (a, b) => [center[0] + cos * rx * a - sin * ry * b, center[1] + sin * rx * a + cos * ry * b];
  return Array.from({ length: count }, (_, i) => {
    const [a, b] = [from + (sweep * i) / count, from + (sweep * (i + 1)) / count];
    const end = i === count - 1 ? [x, y] : at(Math.cos(b), Math.sin(b));
    return [at(Math.cos(a) - k * Math.sin(a), Math.sin(a) + k * Math.cos(a)), at(Math.cos(b) + k * Math.sin(b), Math.sin(b) - k * Math.cos(b)), end];
  });
}

/** The closed outlines of a path: `{ start, steps: [handle, handle, end][] }`. */
function outlines(path) {
  const out = [];
  let [at, start, last] = [[0, 0], [0, 0], null];
  for (const [, letter, rest] of path.matchAll(/([a-zA-Z])([^a-zA-Z]*)/g)) {
    const size = { m: 2, l: 2, h: 1, v: 1, c: 6, s: 4, q: 4, t: 2, a: 7, z: 0 }[letter.toLowerCase()];
    // The two flags of an arc can stand without a space.
    const number = "[-+]?(?:\\d*\\.\\d+|\\d+\\.?)(?:e[-+]?\\d+)?";
    const arcs = new RegExp(`(${number})[\\s,]*(${number})[\\s,]*(${number})[\\s,]*([01])[\\s,]*([01])[\\s,]*(${number})[\\s,]*(${number})`, "g");
    const groups = size === 7 ? [...rest.matchAll(arcs)].map((m) => m.slice(1).map(Number)) : [];
    if (size !== 7) {
      const all = (rest.match(new RegExp(number, "g")) ?? []).map(Number);
      do groups.push(all.splice(0, size)); while (all.length);
    }
    groups.forEach((g, i) => {
      const isRelative = letter !== letter.toUpperCase();
      const point = (x, y) => (isRelative ? [at[0] + x, at[1] + y] : [x, y]);
      const mirrored = (kinds) => (last && kinds.includes(last.kind) ? [2 * at[0] - last.handle[0], 2 * at[1] - last.handle[1]] : at);
      const straight = (end) => out.at(-1).steps.push([end, end, end]) && end;
      const third = (a, b) => [a[0] + (2 / 3) * (b[0] - a[0]), a[1] + (2 / 3) * (b[1] - a[1])];
      const kind = letter.toLowerCase();
      let next = null;
      if (kind === "m" && i === 0) {
        start = at = point(g[0], g[1]);
        out.push({ start, steps: [] });
      } else if (kind === "z") {
        at = start;
      } else {
        // What follows a closed outline without a move begins at its start.
        if (last?.kind === "z") out.push({ start, steps: [] });
        if (kind === "m" || kind === "l") at = straight(point(g[0], g[1]));
        else if (kind === "h") at = straight([isRelative ? at[0] + g[0] : g[0], at[1]]);
        else if (kind === "v") at = straight([at[0], isRelative ? at[1] + g[0] : g[0]]);
        else if (kind === "a") {
          const end = point(g[5], g[6]);
          out.at(-1).steps.push(...arc(at, g[0], g[1], g[2], g[3] === 1, g[4] === 1, end));
          at = end;
        } else if (kind === "c" || kind === "s") {
          const first = kind === "c" ? point(g[0], g[1]) : mirrored(["c", "s"]);
          const [second, end] = kind === "c" ? [point(g[2], g[3]), point(g[4], g[5])] : [point(g[0], g[1]), point(g[2], g[3])];
          out.at(-1).steps.push([first, second, end]);
          [at, next] = [end, second];
        } else {
          const handle = kind === "q" ? point(g[0], g[1]) : mirrored(["q", "t"]);
          const end = kind === "q" ? point(g[2], g[3]) : point(g[0], g[1]);
          out.at(-1).steps.push([third(at, handle), third(end, handle), end]);
          [at, next] = [end, handle];
        }
      }
      last = { kind, handle: next };
    });
  }
  const isSame = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]) < 0.02;
  for (const o of out) {
    o.steps = o.steps.filter((s, i) => s.some((p) => !isSame(p, i ? o.steps[i - 1][2] : o.start)));
    if (!isSame(o.steps.at(-1)[2], o.start)) o.steps.push([o.start, o.start, o.start]);
    else o.steps.at(-1)[2] = o.start;
  }
  return out;
}

function flat({ start, steps }) {
  const points = [];
  let p = start;
  for (const [a, b, c] of steps) {
    for (let i = 0; i < 12; i++) {
      const [t, u] = [i / 12, 1 - i / 12];
      points.push([0, 1].map((k) => u ** 3 * p[k] + 3 * u * u * t * a[k] + 3 * u * t * t * b[k] + t ** 3 * c[k]));
    }
    p = c;
  }
  return points;
}

const area = (points) => points.reduce((sum, [x, y], i) => sum + x * points[(i + 1) % points.length][1] - points[(i + 1) % points.length][0] * y, 0) / 2;

function isInside([x, y], points) {
  return points.reduce((is, [ax, ay], i) => {
    const [bx, by] = points[(i + 1) % points.length];
    return ay > y !== by > y && x < ((bx - ax) * (y - ay)) / (by - ay) + ax ? !is : is;
  }, false);
}

const turned = ({ start, steps }) => ({
  start,
  steps: steps.map(([a, b], i) => [b, a, i ? steps[i - 1][2] : start]).reverse(),
});

/** All outlines as one closed path. Holes run the other way round, so they stay holes however a program fills. */
function joined(all) {
  const flats = all.map(flat);
  const ready = all.map((o, i) => {
    const depth = flats.filter((other, j) => j !== i && isInside(flats[i][0], other)).length;
    return area(flats[i]) > 0 === (depth % 2 === 0) ? o : turned(o);
  });
  let [one, ...others] = ready;
  while (others.length) {
    let best = { far: Infinity };
    const stops = [one.start, ...one.steps.map((s) => s[2])];
    others.forEach((o, which) =>
      o.steps.forEach((s, to) =>
        stops.forEach((p, from) => {
          const far = Math.hypot(p[0] - s[2][0], p[1] - s[2][1]);
          if (far < best.far) best = { far, which, to, from };
        })
      )
    );
    const [o] = others.splice(best.which, 1);
    const [there, here] = [o.steps[best.to][2], stops[best.from]];
    const round = [...o.steps.slice(best.to + 1), ...o.steps.slice(0, best.to + 1)];
    one.steps.splice(best.from, 0, [there, there, there], ...round, [here, here, here]);
  }
  return one;
}

/** From -1 to 1 around the middle. The ones drawn smaller in their square stay smaller. */
function fitted(o) {
  const points = flat(o);
  const [xs, ys] = [0, 1].map((k) => points.map((p) => p[k]));
  const middle = [xs, ys].map((v) => (Math.min(...v) + Math.max(...v)) / 2);
  const half = Math.max(10, ...[xs, ys].map((v) => (Math.max(...v) - Math.min(...v)) / 2));
  const number = (v, k) => Math.max(-1, Math.min(1, Math.round(((v - middle[k]) / half) * 1000) / 1000)) + 0;
  return [[o.start, o.start, o.start], ...o.steps].map((s) => s.flatMap(([x, y]) => [number(x, 0), number(y, 1)]));
}

const icons = Object.entries(ICONS).map(([theirName, [name, words]]) => {
  const path = theirs.get(theirName);
  if (!path) throw new Error(`${theirName} is not in the library`);
  return { id: name.toLowerCase().replaceAll(" ", "_"), name, words, path, steps: fitted(joined(outlines(path))) };
});

const rust = (v) => (Number.isInteger(v) ? `${v}.0` : `${v}`);
const lines = icons.map(({ id, name, words, steps }) => {
  const rows = steps.map((s) => `            [${s.map(rust).join(", ")}],`);
  return `    Icon {\n        id: "${id}",\n        name: "${name}",\n        words: "${words}",\n        steps: &[\n${rows.join("\n")}\n        ],\n    },`;
});
writeFileSync(
  resolve(root, "crates/cc-charts/src/figure/icon_set.rs"),
  `//! Written by \`scripts/diagram-icons.mjs\`. Do not change it by hand.
//!
//! Fluent UI System Icons, Copyright (c) 2020 Microsoft Corporation, MIT License: see \`THIRD-PARTY-NOTICES.md\`.

pub(super) struct Icon {
    /// In the list of a figure. It never changes.
    pub id: &'static str,
    pub name: &'static str,
    /// Other words that find it in the search.
    pub words: &'static str,
    /// One closed path from -1 to 1 around the middle: two handles and the end of each step, and first the start.
    pub steps: &'static [[f32; 6]],
}

pub(super) static ICONS: &[Icon] = &[
${lines.join("\n")}
];
`
);
console.log(`${icons.length} icons, ${Math.max(...icons.map((i) => i.steps.length))} steps at most, ${icons.map((i) => `${i.id} ${i.steps.length}`).join(", ")}`);

// Theirs on the left of ours, to look at.
if (pictures) {
  const ours = (steps) => steps.map(([a, b, c, d, x, y], i) => (i ? `C${a} ${b} ${c} ${d} ${x} ${y}` : `M${x} ${y}`)).join("") + "Z";
  const cells = icons.map(({ name, path, steps }, i) => {
    const [x, y] = [(i % 8) * 150, Math.floor(i / 8) * 80];
    return `<g transform="translate(${x + 10} ${y + 6})"><path transform="scale(2)" d="${path}" fill="#34547C"/><path transform="translate(88 24) scale(20)" d="${ours(steps)}" fill="#0B7F70"/><text x="40" y="62" font-size="11" font-family="Helvetica" text-anchor="middle">${name}</text></g>`;
  });
  const height = Math.ceil(icons.length / 8) * 80;
  writeFileSync(resolve(pictures, "icons.svg"), `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 ${height}" width="1200" height="${height}"><rect width="100%" height="100%" fill="#fff"/>${cells.join("")}</svg>`);
}
