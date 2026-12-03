// `bun engine/scripts/check-space-swipe.ts`: switching spaces from a
// touchpad or a mouse, and the mouse's back button over the page.
//
// Over the sidebar, a sideways swipe (two fingers on a touchpad, a tilted
// mouse wheel: both send WM_MOUSEHWHEEL) moves to the space beside, and
// the mouse's back and forward buttons move between spaces. Over the page,
// the back button goes back, as in Chrome.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: everything is posted to windows.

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

const PORT = 9345;
const profile = profileDir("engine-space-swipe", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, `--remote-debugging-port=${PORT}`, ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: "https://example.com/", JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});
const foreground = watchForeground(browser.pid, "space swipe");

/// The active space, from the UI's log.
const activeSpace = () => [...readLog(log).matchAll(/ui: space (\d+)/g)].pop()?.[1];
const activeUrl = () =>
  readLog(log)
    .split(/\r?\n/)
    .filter((line) => line.startsWith("TabState") && line.includes("active: true"))
    .pop()
    ?.match(/url: "([^"]*)"/)?.[1];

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

  // A second space: the + at the foot's right end, then Enter in the new
  // space's name keeps it.
  ps("postclick", sidebar(), px(10 + 6 + 204 - 12), px(height - 21));
  await sleep(900);
  ps("postkey", sidebar(), "enter");
  await waitFor("the second space", 5_000, () => activeSpace() === "2");
  await sleep(600);

  // A wheel turned left (two fingers moving right): the space before comes
  // in from the left.
  ps("posthwheel", sidebar(), px(120), px(400), "left");
  const back = await waitFor("the first space", 5_000, () => activeSpace() === "1").catch(() => false);
  await sleep(500);
  // A turn right (two fingers moving left): the next space, again.
  ps("posthwheel", sidebar(), px(120), px(400), "right");
  await sleep(400);
  const forward = await waitFor("the second space again", 5_000, () => activeSpace() === "2").catch(() => false);
  record(
    "space swipe: a sideways swipe over the sidebar moves to the space beside, each way",
    back === true && forward === true,
    `spaces after the swipes: ${[...readLog(log).matchAll(/ui: space (\d+)/g)].map((m) => m[1]).join(" > ")}`,
  );

  await sleep(600);
  ps("postxbutton", sidebar(), px(120), px(400), 1);
  const buttonBack = await waitFor("the first space", 5_000, () => activeSpace() === "1").catch(() => false);
  await sleep(500);
  ps("postxbutton", sidebar(), px(120), px(400), 2);
  const buttonForward = await waitFor("the second space", 5_000, () => activeSpace() === "2").catch(() => false);
  record(
    "space swipe: the mouse's back and forward buttons over the sidebar move between spaces",
    buttonBack === true && buttonForward === true,
    `active space ${activeSpace()}`,
  );

  // The page: the first space's tab, on to a second page, then the mouse's
  // back button over the page.
  ps("postxbutton", sidebar(), px(120), px(400), 1);
  await waitFor("the first space", 5_000, () => activeSpace() === "1");
  await sleep(800);
  const r = Bun.spawnSync(["curl", "-s", `http://127.0.0.1:${PORT}/json`], { stdout: "pipe" });
  const page = (JSON.parse(r.stdout.toString()) as { type: string; url: string; webSocketDebuggerUrl: string }[]).find(
    (t) => t.type === "page" && t.url.includes("example.com"),
  );
  if (!page) throw new Error("no example.com page");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  socket.send(JSON.stringify({ id: 1, method: "Page.navigate", params: { url: "https://example.org/" } }));
  await waitFor("the second page", 15_000, () => activeUrl()?.includes("example.org"));
  socket.close();
  await sleep(1500);
  // The page's area: right of the 236 DIP sidebar.
  ps("postxbutton", main.hwnd, px(600), px(400), 1);
  const pageBack = await waitFor("the first page again", 8_000, () => activeUrl()?.includes("example.com")).catch(() => false);
  record(
    "space swipe: the mouse's back button over the page goes back",
    pageBack === true,
    `active page ${activeUrl()}`,
  );
} catch (error) {
  record("space swipe", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
foreground();
process.exit(finish());
