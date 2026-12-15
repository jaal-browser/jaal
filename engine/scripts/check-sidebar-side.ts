// `bun engine/scripts/check-sidebar-side.ts`: the sidebar's width and side.
//
// Dragging the sidebar's right edge makes it wider, and the sidebar button's
// right-click menu puts it at the window's right edge, with the page to its
// left. Both are the window's, saved with the sidebar, so they stay after a
// restart. Then the menu puts it back on the left, and a double click on the
// edge puts back the design's 236 DIPs.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: the drag and clicks are posted to the
// sidebar's window.

import { readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  children,
  sharedOverlayRequested,
  sharedRegion,
  finish,
  inBackground,
  profileDir,
  ps,
  readLog,
  rectOf,
  record,
  sameRect,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
} from "./accept";

const profile = profileDir("engine-sidebar-side", "check");
const layoutFile = join(profile, "Default", "jaal-sidebar.json");
// One log per start, so the first run's log stays to read.
let log = "";
let starts = 0;

function start() {
  log = join(profile, "..", `check-ui-${++starts}.log`);
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: { ...process.env, JAAL_UI_URL: "https://example.com/", JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  return { browser, foreground: watchForeground(browser.pid, "sidebar side") };
}

async function windows(pid: number) {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(pid).find((w) => w.owner === "0"));
  await waitFor("the page", 30_000, () => /TabState.*example\.com/.test(readLog(log)));
  await sleep(1500);
  const find = () => {
    if (sharedOverlayRequested()) return sharedRegion(main.hwnd, log, "sidebar");
    const child = children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0];
    if (!child) return undefined;
    return sharedRegion(main.hwnd, log, "sidebar", child) ?? { ...child, x: 0 };
  };
  await waitFor("the sidebar", 5_000, find);
  const sidebar = () => find()!;
  const px = (v: number) => Math.round(v * scale);
  // A relayout can briefly leave no sidebar window; 0 lets waits retry.
  const width = () => {
    const found = find();
    return found ? Math.round((found.rect.right - found.rect.left) / scale) : 0;
  };
  return { main, sidebar, px, width, middle: (main.rect.left + main.rect.right) / 2 };
}

const saved = () => {
  try {
    return JSON.parse(readFileSync(layoutFile, "utf8")) as { sidebar_width?: number; sidebar_right?: boolean };
  } catch {
    return {};
  }
};

let run = start();
try {
  const { main, sidebar, px, width, middle } = await windows(run.browser.pid);

  // The edge is the sidebar's last 6 DIPs; drag it 100 DIPs right, at a
  // height clear of the top row and the foot.
  ps("postdrag", sidebar().hwnd, px(233), px(400), px(333), px(400));
  const dragged = await waitFor("the new width", 5_000, () => /ui: sidebar width 336/.test(readLog(log))).catch(() => false);
  await waitFor("the new width to be applied and saved", 5_000, () => width() === 336 && saved().sidebar_width === 336).catch(() => false);
  record(
    "sidebar side: dragging the edge 100 DIPs widens the sidebar by 100",
    dragged === true && width() === 336 && saved().sidebar_width === 336,
    `sidebar window ${width()} DIPs; saved ${saved().sidebar_width}`,
  );

  // The sidebar button, first in the top row; its menu's one entry.
  ps("postright", sidebar().hwnd, px(10 + 13), px(21));
  await sleep(700);
  ps("postclick", sidebar().hwnd, px(100), px(21 + 5 + 14));
  const moved = await waitFor("the move", 5_000, () => readLog(log).includes("ui: sidebar on the right")).catch(() => false);
  await sleep(800);
  const side = sidebar();
  record(
    "sidebar side: the sidebar button's menu puts the sidebar at the window's right edge",
    moved === true && side.rect.left > middle && Math.abs(side.rect.right - main.rect.right) < px(20),
    `sidebar ${side.rect.left}..${side.rect.right}, window ${main.rect.left}..${main.rect.right}`,
  );
  ps("print", main.hwnd, join(profile, "..", "right.png"));
  record("sidebar side: the choice is saved with the sidebar", saved().sidebar_right === true, `sidebar_right: ${saved().sidebar_right}`);

  // A killed browser can still hold the profile when the next one starts,
  // and that one then hands its window to the dying process and quits.
  ps("close", main.hwnd);
  await Promise.race([run.browser.exited, sleep(20_000)]);
} catch (error) {
  record("sidebar side", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(run.browser.pid);
}
run.foreground();

run = start();
try {
  const { main, sidebar, px, width, middle } = await windows(run.browser.pid);
  const after = sidebar();
  record(
    "sidebar side: after a restart the sidebar is still on the right, as wide",
    after.rect.left > middle && width() === 336,
    `sidebar ${after.rect.left}..${after.rect.right}, ${width()} DIPs`,
  );

  if (!sharedOverlayRequested()) {
    // A moving HWND can present the previous frame at the new origin. A
    // screenshot after the redraw misses the jump on every open and close.
    const host = () => rectOf(ps("rect", after.hwnd));
    const before = host();
    const [left, top] = ps("client", main.hwnd).split(/\s+/).map(Number);
    const inside = (x: number, y: number) =>
      ps("childat", main.hwnd, x - left, y - top).split(/\s+/)[0] === after.hwnd;
    const hit = () => inside(after.rect.left - px(50), after.rect.top + px(320));
    const clear = !hit();
    ps("postright", after.hwnd, after.x + px(100), px(192));
    await sleep(500);
    // Stay at the same screen x even on a build that moves the host.
    const hover = (y: number) => ps("postmove", after.hwnd, after.rect.left + px(190) - host().left, px(y));
    for (let i = 0; i < 3; i++) {
      hover(192 + 5 + 3 * 28 + 9 + 14);
      const open = await waitFor("Later over the page", 4_000, hit).catch(() => false);
      const during = host();
      if (i === 0) {
        await sleep(250);
        ps("print", main.hwnd, join(profile, "..", "right-later.png"));
      }
      const pageAbove = !inside(after.rect.left - px(50), after.rect.top + px(80));
      hover(192 + 5 + 2 * 28 + 14);
      const closed = await waitFor("page input after Later", 4_000, () => !hit()).catch(() => false);
      record(`sidebar side: Later hover ${i + 1} takes and releases input without moving the right sidebar`,
        clear && open && closed && pageAbove && sameRect(before, during, 0) && sameRect(before, host(), 0),
        `host left ${before.left} -> ${during.left} -> ${host().left}, hit ${!clear} -> ${open} -> ${!closed}`);
      if (!open || !closed) break;
    }
    ps("postclick", after.hwnd, after.x + px(60), px(400));
    await sleep(250);

    const editorHit = () => inside(after.rect.left - px(10), after.rect.bottom - px(170));
    ps("postdoubleclick", after.hwnd, after.x + px(100), px(101));
    const editor = await waitFor("Edit Space over the page", 4_000, editorHit).catch(() => false);
    await sleep(300);
    const editing = host();
    ps("print", main.hwnd, join(profile, "..", "right-editor.png"));
    ps("postkey", after.hwnd, "esc");
    const dismissed = await waitFor("page input after Edit Space", 4_000, () => !editorHit()).catch(() => false);
    record("sidebar side: Edit Space crosses the page edge without shifting the right sidebar window",
      editor && dismissed && sameRect(before, editing, 0) && sameRect(before, host(), 0),
      `host left ${before.left} -> ${editing.left} -> ${host().left}, editor hit ${editor}, closed ${dismissed}`);
  }
  const sidebarX = sidebar().x;
  ps("postright", after.hwnd, sidebarX + px(10 + 13), px(21));
  await sleep(700);
  ps("postclick", sidebar().hwnd, sidebarX + px(100), px(21 + 5 + 14));
  const back = await waitFor("the move back", 5_000, () => readLog(log).includes("ui: sidebar on the left")).catch(() => false);
  await sleep(800);
  record(
    "sidebar side: and the menu puts it back on the left",
    back === true && sidebar().rect.right < middle && saved().sidebar_right !== true,
    `sidebar ${sidebar().rect.left}..${sidebar().rect.right}`,
  );

  ps("postdoubleclick", sidebar().hwnd, px(333), px(400));
  const reset = await waitFor("the design's width", 5_000, () => /ui: sidebar width 236/.test(readLog(log))).catch(() => false);
  await waitFor("the reset width to be applied and saved", 5_000, () => width() === 236 && saved().sidebar_width === 236).catch(() => false);
  record(
    "sidebar side: a double click on the edge puts back 236 DIPs",
    reset === true && width() === 236 && saved().sidebar_width === 236,
    `sidebar window ${width()} DIPs; saved ${saved().sidebar_width}`,
  );
} catch (error) {
  record("sidebar side after a restart", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(run.browser.pid);
}
run.foreground();
process.exit(finish());
