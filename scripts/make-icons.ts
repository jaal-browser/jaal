// Writes jaal's app icon in docs/brand/icon: SVG masters, Icon Composer layers,
// PNGs, a macOS .icns and a Windows .ico. Run it again after changing this file:
// `bun scripts/make-icons.ts`.
//
// The mark is a four-petal kolam: one unbroken line (the rose curve r = R·cos 2θ)
// looping round four dots. Clay is the light icon, Ink the dark one.

import { Resvg } from "@resvg/resvg-js";
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const out = join(import.meta.dir, "..", "docs", "brand", "icon");

const LOOKS = {
  light: { name: "Clay", bg: "#f6eee3", line: "#c4502a", dot: "#2a1d16" },
  dark: { name: "Ink", bg: "#111114", line: "#ffffff", dot: "#ff8a5c" },
} as const;
type Look = keyof typeof LOOKS;

// Everything below is drawn in a 100-unit box and scaled.
const R = 34;
const DOT_AT = 17; // dot distance from the centre, inside each petal

// A thin line vanishes at small sizes, so the line gets heavier and the mark grows
// as the tile shrinks. Below 24 px the dots only make mud, so the open petals carry it.
function weights(tilePx: number) {
  if (tilePx >= 100) return { line: 5.8, dot: 4.5, grow: 1 };
  if (tilePx >= 48) return { line: 7, dot: 4.3, grow: 1.04 };
  if (tilePx >= 24) return { line: 8, dot: 4, grow: 1.1 };
  return { line: 8.5, dot: 0, grow: 1.2 };
}

function rosePath(cx: number, cy: number, scale: number): string {
  const pts: string[] = [];
  for (let i = 0; i < 360; i += 1) {
    const t = (i * Math.PI) / 180;
    const r = R * Math.cos(2 * t) * scale;
    pts.push(`${(cx + r * Math.cos(t)).toFixed(2)},${(cy - r * Math.sin(t)).toFixed(2)}`);
  }
  return `M${pts.join("L")}Z`;
}

function dots(cx: number, cy: number, scale: number, r: number, fill: string): string {
  if (r === 0) return "";
  return [
    [0, -1],
    [1, 0],
    [0, 1],
    [-1, 0],
  ]
    .map(
      ([dx, dy]) =>
        `<circle cx="${(cx + dx * DOT_AT * scale).toFixed(2)}" cy="${(cy + dy * DOT_AT * scale).toFixed(2)}" r="${(r * scale).toFixed(2)}" fill="${fill}"/>`,
    )
    .join("");
}

// Apple's icon shape is a continuous-corner squircle, close to a superellipse with n ≈ 5.
function squircle(x: number, y: number, size: number): string {
  const n = 5,
    a = size / 2,
    cx = x + a,
    cy = y + a,
    pts: string[] = [];
  for (let i = 0; i < 360; i += 1) {
    const t = (i * Math.PI) / 180,
      c = Math.cos(t),
      s = Math.sin(t);
    const px = cx + a * Math.sign(c) * Math.abs(c) ** (2 / n);
    const py = cy + a * Math.sign(s) * Math.abs(s) ** (2 / n);
    pts.push(`${px.toFixed(2)},${py.toFixed(2)}`);
  }
  return `M${pts.join("L")}Z`;
}

// macOS layout: Apple's 1024 grid puts an 824 tile in the middle with a soft drop shadow.
function macIcon(look: Look, outPx: number): string {
  const c = LOOKS[look];
  const tile = 824,
    inset = 100,
    k = tile / 100;
  const w = weights((outPx * tile) / 1024);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs><filter id="shadow" x="-10%" y="-10%" width="120%" height="125%"><feDropShadow dx="0" dy="10" stdDeviation="12" flood-color="#000" flood-opacity="0.28"/></filter></defs>
  <path d="${squircle(inset, inset, tile)}" fill="${c.bg}" filter="url(#shadow)"/>
  <path d="${rosePath(512, 512, k * w.grow)}" fill="none" stroke="${c.line}" stroke-width="${w.line * k}" stroke-linejoin="round"/>
  ${dots(512, 512, k * w.grow, w.dot, c.dot)}
</svg>`;
}

// Full-bleed layout for Windows, favicons and inside the app: the tile fills the canvas.
function flatIcon(look: Look, outPx: number): string {
  const c = LOOKS[look];
  const w = weights(outPx);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">
  <path d="${squircle(0, 0, 100)}" fill="${c.bg}"/>
  <path d="${rosePath(50, 50, w.grow)}" fill="none" stroke="${c.line}" stroke-width="${w.line}" stroke-linejoin="round"/>
  ${dots(50, 50, w.grow, w.dot, c.dot)}
</svg>`;
}

// Icon Composer layers: transparent 1024 canvas, artwork sized for its icon grid.
// Line and dots are separate layers so Icon Composer can give them depth.
function layer(look: Look, part: "line" | "dots"): string {
  const c = LOOKS[look],
    k = 824 / 100,
    w = weights(824);
  const body =
    part === "line"
      ? `<path d="${rosePath(512, 512, k)}" fill="none" stroke="${c.line}" stroke-width="${w.line * k}" stroke-linejoin="round"/>`
      : dots(512, 512, k, w.dot, c.dot);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">${body}</svg>`;
}

function png(svg: string, px: number): Buffer {
  return Buffer.from(new Resvg(svg, { fitTo: { mode: "width", value: px } }).render().asPng());
}

// ICO with PNG-compressed entries (Windows Vista and later read these).
function ico(images: { px: number; data: Buffer }[]): Buffer {
  const header = Buffer.alloc(6 + 16 * images.length);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = header.length;
  images.forEach(({ px, data }, i) => {
    const e = 6 + 16 * i;
    header.writeUInt8(px >= 256 ? 0 : px, e);
    header.writeUInt8(px >= 256 ? 0 : px, e + 1);
    header.writeUInt16LE(1, e + 4);
    header.writeUInt16LE(32, e + 6);
    header.writeUInt32LE(data.length, e + 8);
    header.writeUInt32LE(offset, e + 12);
    offset += data.length;
  });
  return Buffer.concat([header, ...images.map((i) => i.data)]);
}

// Clear only what this script writes, so the README in the folder survives.
for (const d of ["svg", "png", "icon-composer"]) {
  rmSync(join(out, d), { recursive: true, force: true });
  mkdirSync(join(out, d), { recursive: true });
}

for (const look of Object.keys(LOOKS) as Look[]) {
  writeFileSync(join(out, "svg", `icon-${look}.svg`), macIcon(look, 1024));
  writeFileSync(join(out, "svg", `flat-${look}.svg`), flatIcon(look, 1024));
  for (const part of ["line", "dots"] as const) {
    writeFileSync(join(out, "icon-composer", `${look}-${part}.svg`), layer(look, part));
  }
  for (const px of [16, 32, 64, 128, 256, 512, 1024]) {
    writeFileSync(join(out, "png", `icon-${look}-${px}.png`), png(macIcon(look, px), px));
  }
}

// Classic .icns holds one look only. macOS 26 switches light and dark only with an
// Icon Composer .icon file, which needs Xcode; until then the app ships Clay.
const iconset = join(out, "jaal.iconset");
mkdirSync(iconset);
for (const base of [16, 32, 128, 256, 512]) {
  writeFileSync(join(iconset, `icon_${base}x${base}.png`), png(macIcon("light", base), base));
  writeFileSync(join(iconset, `icon_${base}x${base}@2x.png`), png(macIcon("light", base * 2), base * 2));
}
execFileSync("iconutil", ["-c", "icns", iconset, "-o", join(out, "jaal.icns")]);
rmSync(iconset, { recursive: true });

// Windows app icons don't follow the system theme, so the .ico is Clay.
writeFileSync(
  join(out, "jaal.ico"),
  ico([16, 24, 32, 48, 64, 256].map((px) => ({ px, data: png(flatIcon("light", px), px) }))),
);

console.log(`wrote ${out}`);
