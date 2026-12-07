// `bun engine/scripts/check-sidebar-side.ts`: the sidebar on the right.
//
// The sidebar button's right-click menu puts the sidebar at the window's
// right edge, with the page to its left, and back. The choice is the
// window's, saved with the sidebar, so it stays after a restart.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: clicks are posted to the sidebar.

import { readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, menuPopup,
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

const profile = profileDir("engine-sidebar-side", "check");
rmSync(profile, { recursive: true, force: true });
const log = join(profile, "..", "check-ui.log");
const layoutFile = join(profile, "Default", "jaal-sidebar.json");

function start() {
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
  const sidebar = () => sharedOverlayRequested()
    ? sharedRegion(main.hwnd, log, "sidebar")! : children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0];
  return { scale, main, sidebar };
}

const savedRight = () => {
  try {
    return JSON.parse(readFileSync(layoutFile, "utf8")).sidebar_right === true;
  } catch {
    return false;
  }
};

let run = start();
try {
  const { scale, main, sidebar } = await windows(run.browser.pid);
  const px = (v: number) => Math.round(v * scale);
  const middle = (main.rect.left + main.rect.right) / 2;

  // The sidebar button, first in the top row; its menu's one entry.
  ps("postright", sidebar().hwnd, px(10 + 13), px(21));
  const menu = await waitFor("sidebar button menu", 5_000, () => menuPopup(main.hwnd));
  await sleep(200);
  ps("postclick", menu.hwnd, px(100), px(5 + 14));
  const moved = await waitFor("the move", 5_000, () => readLog(log).includes("ui: sidebar on the right")).catch(() => false);
  await sleep(800);
  const side = sidebar();
  record(
    "sidebar side: the sidebar button's menu puts the sidebar at the window's right edge",
    moved === true && side.rect.left > middle && Math.abs(side.rect.right - main.rect.right) < px(20),
    `sidebar ${side.rect.left}..${side.rect.right}, window ${main.rect.left}..${main.rect.right}`,
  );
  ps("print", main.hwnd, join(profile, "..", "right.png"));
  record("sidebar side: the choice is saved with the sidebar", savedRight(), `sidebar_right: ${savedRight()}`);
} catch (error) {
  record("sidebar side", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(run.browser.pid);
}
run.foreground();

// After a restart it is still on the right, and the menu puts it back.
run = start();
try {
  const { scale, main, sidebar } = await windows(run.browser.pid);
  const px = (v: number) => Math.round(v * scale);
  const middle = (main.rect.left + main.rect.right) / 2;
  const after = sidebar();
  record(
    "sidebar side: after a restart the sidebar is still on the right",
    after.rect.left > middle,
    `sidebar ${after.rect.left}..${after.rect.right}`,
  );
  const sidebarX = sharedOverlayRequested() ? sharedRegion(main.hwnd, log, "sidebar")!.x : 0;
  ps("postright", after.hwnd, sidebarX + px(10 + 13), px(21));
  const menu = await waitFor("sidebar button menu", 5_000, () => menuPopup(main.hwnd));
  await sleep(200);
  ps("postclick", menu.hwnd, px(100), px(5 + 14));
  const back = await waitFor("the move back", 5_000, () => readLog(log).includes("ui: sidebar on the left")).catch(() => false);
  await sleep(800);
  record(
    "sidebar side: and the menu puts it back on the left",
    back === true && sidebar().rect.right < middle && !savedRight(),
    `sidebar ${sidebar().rect.left}..${sidebar().rect.right}`,
  );
} catch (error) {
  record("sidebar side after a restart", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(run.browser.pid);
}
run.foreground();
process.exit(finish());
