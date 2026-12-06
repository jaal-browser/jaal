// `bun engine/scripts/check-sidebar-resize.ts`: dragging the sidebar's
// right edge makes it wider, the page gives way, the width survives a
// restart, and a double click on the edge puts back the design's 236 DIPs.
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
  record,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
} from "./accept";

const profile = profileDir("engine-sidebar-resize", "check");
const file = join(profile, "Default", "jaal-sidebar.json");
let log = "";
let starts = 0;
const watchers: (() => void)[] = [];

function start() {
  log = join(profile, "..", `check-ui-${++starts}.log`);
  rmSync(log, { force: true });
  const proc = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: { ...process.env, JAAL_UI_URL: "https://example.com/", JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  watchers.push(watchForeground(proc.pid, "sidebar resize"));
  return proc;
}

async function sidebarOf(browser: ReturnType<typeof start>) {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  const view = () =>
    sharedOverlayRequested() ? sharedRegion(main.hwnd, log, "sidebar")! : children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0];
  const width = () => {
    const sidebar = view();
    return sidebar ? Math.round((sidebar.rect.right - sidebar.rect.left) / scale) : 0;
  };
  const px = (v: number) => Math.round(v * scale);
  return { main, view, width, px };
}

const saved = () => {
  try {
    return JSON.parse(readFileSync(file, "utf8")).sidebar_width;
  } catch {
    return undefined;
  }
};

let browser = start();
try {
  let side = await sidebarOf(browser);
  await waitFor("the page", 30_000, () => /TabState.*example\.com/.test(readLog(log)));
  await waitFor("the sidebar", 5_000, () => side.view());

  // The edge is the sidebar's last 6 DIPs; drag it 100 DIPs right, at a
  // height clear of the top row and the foot.
  ps("postdrag", side.view().hwnd, side.px(233), side.px(400), side.px(333), side.px(400));
  const dragged = await waitFor("the new width", 5_000, () => /ui: sidebar width 336/.test(readLog(log))).catch(() => false);
  await waitFor("the new width to be applied and saved", 5_000, () => side.width() === 336 && saved() === 336).catch(() => false);
  record(
    "sidebar resize: dragging the edge 100 DIPs widens the sidebar by 100",
    dragged === true && side.width() === 336 && saved() === 336,
    `sidebar window ${side.width()} DIPs; saved ${saved()}`,
  );

  ps("close", side.main.hwnd);
  await Promise.race([browser.exited, sleep(20_000)]);
  stopTree(browser.pid);
  browser = start();
  side = await sidebarOf(browser);
  await waitFor("the page", 30_000, () => /TabState.*example\.com/.test(readLog(log)));
  await waitFor("the sidebar", 5_000, () => side.view());
  record("sidebar resize: the width survives a restart", side.width() === 336, `sidebar window ${side.width()} DIPs`);

  ps("postdoubleclick", side.view().hwnd, side.px(333), side.px(400));
  const reset = await waitFor("the design's width", 5_000, () => /ui: sidebar width 236/.test(readLog(log))).catch(() => false);
  await waitFor("the reset width to be applied and saved", 5_000, () => side.width() === 236 && saved() === 236).catch(() => false);
  record(
    "sidebar resize: a double click on the edge puts back 236 DIPs",
    reset === true && side.width() === 236 && saved() === 236,
    `sidebar window ${side.width()} DIPs; saved ${saved()}`,
  );
} catch (error) {
  record("sidebar resize", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
for (const watcher of watchers) watcher();
process.exit(finish());
