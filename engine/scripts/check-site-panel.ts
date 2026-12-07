// `bun engine/scripts/check-site-panel.ts`: the site panel under the
// address, after Zen's.
//
// Its button sits at the address's right end. Opening it must leave the
// address as it was: as a window of its own over the sidebar, the old
// popover blanked the address field under it. A small extension with a
// popup shows as a tile: a click opens its popup, and a right click pins
// it to the address.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: clicks are posted to the sidebar.

import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, menuPopup,
  children,
  finish,
  inBackground,
  owned,
  profileDir,
  ps,
  psCommand,
  readLog,
  record,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
} from "./accept";

const profile = profileDir("engine-site-panel", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });
const extension = join(profile, "..", "panel-extension");
mkdirSync(extension, { recursive: true });
writeFileSync(
  join(extension, "manifest.json"),
  JSON.stringify({ manifest_version: 3, name: "jaal panel check", version: "1", action: { default_popup: "popup.html" } }),
);
writeFileSync(join(extension, "popup.html"), "<!doctype html><body style='width:200px;height:120px'>popup</body>");
const before = join(profile, "..", "address-before.png");
const after = join(profile, "..", "address-after.png");

/// The spread of brightness over a rectangle of a picture, 0 to 255: text
/// on a field spreads wide, a blanked field hardly at all. (Hovering the
/// field changes its fill, so the pictures aren't compared pixel by pixel.)
function contrast(file: string, x: number, y: number, w: number, h: number): number {
  return Number(
    psCommand(`Add-Type -AssemblyName System.Drawing
$a = New-Object System.Drawing.Bitmap '${file}'; $low = 255; $high = 0
for ($i = ${x}; $i -lt ${x + w}; $i += 1) { for ($j = ${y}; $j -lt ${y + h}; $j += 1) {
  $p = $a.GetPixel($i, $j); $v = [int](($p.R + $p.G + $p.B) / 3)
  if ($v -lt $low) { $low = $v }; if ($v -gt $high) { $high = $v } } }
$a.Dispose(); $high - $low`),
  );
}

const browser = Bun.spawn(
  [EXE, `--user-data-dir=${profile}`, `--load-extension=${extension}`, ...inBackground("DisableLoadExtensionCommandLineSwitch")],
  { env: { ...process.env, JAAL_UI_URL: "https://example.com/", JAAL_UI_LOG: log }, stdout: "ignore", stderr: "ignore" },
);
const foreground = watchForeground(browser.pid, "site panel");

try {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the extension", 20_000, () => /ui: [1-9]\d* extensions/.test(readLog(log)));
  await waitFor("the page", 30_000, () => /TabState.*example\.com/.test(readLog(log)));
  await sleep(2000);
  const sidebar = () =>
    children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0].hwnd;
  const px = (v: number) => Math.round(v * scale);

  ps("print", main.hwnd, before);
  // The site button: 22 DIPs, at the address field's right end (the field
  // ends 10 DIPs in from the sidebar's 236; its padding is 9, less 3).
  ps("postclick", sidebar(), px(236 - 10 - 9 + 3 - 11), px(42 + 16));
  const opened = await waitFor("the panel", 5_000, () => readLog(log).includes("ui: site panel opened")).catch(() => false);
  await sleep(700);
  ps("print", main.hwnd, after);
  // The address's text, left of the button, in window pixels (the client
  // area starts at the window's top left: the window has no frame).
  const shown = [before, after].map((file) => contrast(file, px(20), px(48), px(150), px(20)));
  record(
    "site panel: its button opens it and the address still shows",
    opened === true && shown.every((spread) => spread > 60),
    `${opened ? "opened" : "not opened"}; the address's brightness spread before and after: ${shown.join(", ")}`,
  );

  // The first tile: under the 40 DIP actions, the "Page" line with its zoom
  // control (6 + 26), the 52 DIP page tools, and the "Extensions" line.
  const tile = { x: 8 + 12 + 29, y: 80 + 12 + 40 + 8 + 32 + 8 + 52 + 8 + 23 + 8 + 20 };
  const windows = owned(main.hwnd).map((w) => w.hwnd);
  ps("postclick", sidebar(), px(tile.x), px(tile.y));
  const ran = await waitFor("the popup", 8_000, () => readLog(log).includes("ui: ran extension")).catch(() => false);
  const popup = await waitFor("the popup's window", 5_000, () => owned(main.hwnd).find((w) => !windows.includes(w.hwnd))).catch(
    () => undefined,
  );
  record(
    "site panel: a click on an extension's tile opens its popup",
    ran === true && popup !== undefined && readLog(log).includes("ui: site panel closed"),
    `${ran ? "ran" : "didn't run"}; popup window ${popup?.hwnd ?? "none"}`,
  );
  await sleep(800);

  // The panel again, then the tile's right-click menu: "Pin to the address"
  // is its first item.
  ps("postclick", sidebar(), px(236 - 10 - 9 + 3 - 11), px(42 + 16));
  await sleep(700);
  ps("postright", sidebar(), px(tile.x), px(tile.y));
  const menu = await waitFor("extension tile menu", 5_000, () => menuPopup(main.hwnd));
  await sleep(200);
  ps("postclick", menu.hwnd, px(20), px(5 + 14));
  const pinned = await waitFor("the pin", 5_000, () => /ui: extension \w+ pinned true/.test(readLog(log))).catch(() => false);
  record(
    "site panel: the right-click menu on a tile pins the extension to the address",
    pinned === true,
    pinned ? "pinned" : "no pin in the log",
  );
} catch (error) {
  record("site panel", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
foreground();
process.exit(finish());
