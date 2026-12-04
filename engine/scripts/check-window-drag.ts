// `bun engine/scripts/check-window-drag.ts`: places to grab the window.
//
// jaal has no title bar. The window moves from the sidebar's top row, the
// room under Today and the gaps in the foot, as Arc's sidebar does, and
// from the strip of frame above the page, which with the sidebar hidden is
// the only place left to grab. The strip's top edge still resizes.
//
// It checks what the window answers Windows' hit test (WM_NCHITTEST) over
// the strip, and that a press in the sidebar's empty room starts a move
// (the UI logs it). The move itself runs a loop that follows the real
// mouse, which a check that never moves the pointer can't drive.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground.

import { rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  children,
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

const HTCLIENT = 1;
const HTCAPTION = 2;
const HTTOP = 12;

const profile = profileDir("engine-window-drag", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: "https://example.com/", JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});
const foreground = watchForeground(browser.pid, "window drag");

try {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const height = Number((await waitFor("its height", 5_000, () => readLog(log).match(/client_height: (\d+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the page", 30_000, () => /TabState.*example\.com/.test(readLog(log)));
  await sleep(1500);
  const sidebar = () =>
    children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0].hwnd;
  const px = (v: number) => Math.round(v * scale);
  const hit = (x: number, y: number) => Number(ps("hittest", main.hwnd, px(x), y));

  // Sidebar shown: the 8 DIP strip above the page, right of the sidebar.
  const strip = { inside: hit(600, px(6)), edge: hit(600, 1), page: hit(600, px(40)) };
  record(
    "window drag: the frame above the page holds the window, its top edge resizes, the page stays the page",
    strip.inside === HTCAPTION && strip.edge === HTTOP && strip.page === HTCLIENT,
    `above the page ${strip.inside}, at the top edge ${strip.edge}, on the page ${strip.page}`,
  );

  // A press in the room under the one Today tab.
  ps("postclick", sidebar(), px(100), px(height - 160));
  const fromSidebar = await waitFor("the move", 5_000, () => readLog(log).includes("ui: window drag")).catch(() => false);
  record(
    "window drag: a press in the sidebar's empty room starts moving the window",
    fromSidebar === true,
    fromSidebar ? "the UI started a move" : "no move in the log",
  );

  // The sidebar hidden: the strip runs the whole width.
  ps("postclick", sidebar(), px(10 + 13), px(21));
  await waitFor("the hidden sidebar", 5_000, () => /ui: layout SidebarHidden/.test(readLog(log)));
  await sleep(500);
  const hidden = hit(100, px(6));
  record(
    "window drag: with the sidebar hidden, the frame above the page still holds the window",
    hidden === HTCAPTION,
    `above the page ${hidden}`,
  );
} catch (error) {
  record("window drag", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
foreground();
process.exit(finish());
