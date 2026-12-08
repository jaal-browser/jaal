// `bun engine/scripts/check-suggestions.ts`: visit "Garden notes", open the
// command bar with Ctrl+K and type "garden". The history result should stay
// at the top when live search suggestions arrive.

import { rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  devToolsFlag,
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
import { CTRL, FOCUS, keyPress, pages, send } from "./devtools";

const profile = profileDir("engine-suggestions", "check");
const log = join(profile, "..", "check-ui.log");
const shot = join(profile, "..", "suggestions.png");
rmSync(log, { force: true });

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch() {
    return new Response("<!doctype html><title>Garden notes</title><p style='font:20px sans-serif'>tomatoes</p>", {
      headers: { "content-type": "text/html" },
    });
  },
});
const PAGE = `http://127.0.0.1:${server.port}/garden-notes`;

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: "about:blank", JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});

const foreground = watchForeground(browser.pid, "suggestions");
try {
  const state = await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/));
  const scale = Number(state[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  // On a cold Windows launch the network service can restart during the
  // startup navigation. Visit the fixture once the browser is ready.
  const blank = await waitFor("the startup tab", 20_000, () => pages(profile).find((tab) => tab.url === "about:blank"));
  const [navigation] = await send<{ errorText?: string }>(blank, [{ method: "Page.navigate", params: { url: PAGE } }]);
  if (navigation?.errorText) throw new Error(`opening Garden notes: ${navigation.errorText}`);
  const page = await waitFor("Garden notes to load", 20_000, () =>
    pages(profile).find((tab) => tab.url === PAGE && tab.title === "Garden notes"),
  );
  // History writes the visit a moment after the page loads.
  await sleep(3000);

  await send(page, [FOCUS, ...keyPress(0x4b, CTRL)]);
  const shared = sharedOverlayRequested();
  // The bar's window: 620 DIPs wide plus 128 on each side for its shadow.
  const bar = await waitFor("the command bar", 5_000, () =>
    shared ? sharedRegion(main.hwnd, log, "command-bar") : children(main.hwnd).find(
      (c) => c.visible && c.className === "Zed::Window" && Math.abs(c.rect.right - c.rect.left - (620 + 256) * scale) < 4,
    ),
  );
  const mark = readLog(log).length;
  const history = `History "Garden notes" (Go(${JSON.stringify(PAGE)})),`;
  // Chromium reports its own candidates first. The next top-hit log
  // describes the merged command bar after it applies those candidates.
  const result = () => [...readLog(log).slice(mark).matchAll(
    /ui: suggestions for "garden": ([^\r\n]*)\r?\nui: bar top hit ([^\r\n]*)\r?\n/g,
  )].pop();
  ps("postchars", bar.hwnd, "garden");
  const found = await waitFor("the history top hit after search suggestions for garden", 15_000, () => {
    const current = result();
    return current?.[2]?.startsWith(history) && /search \S+/.test(current[1] ?? "") ? current : undefined;
  }).catch(() => result());
  ps("print", main.hwnd, shot);
  record(
    "suggestions: the visited page stays the command bar's top hit after search suggestions",
    found?.[2]?.startsWith(history) ?? false,
    found?.[2] ?? "no settled command bar result in the log",
  );
  record(
    "suggestions: and a search for the text",
    /search \S+/.test(found?.[1] ?? ""),
    `screenshot: ${shot}`,
  );

  ps("postkey", bar.hwnd, "esc");
  const closed = await waitFor("the bar to close", 5_000, () =>
    shared ? !sharedRegion(main.hwnd, log, "command-bar")
      : !children(main.hwnd).some((c) => c.hwnd === bar.hwnd && c.visible),
  ).catch(() => false);
  record("suggestions: Esc closes the bar", closed === true, closed ? "closed" : "still open");
} catch (error) {
  record("suggestions", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
  server.stop(true);
}
foreground();
process.exit(finish());
