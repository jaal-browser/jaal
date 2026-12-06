// `bun engine/scripts/check-suggestions.ts`: the command bar suggests what
// Chrome's address bar would.
//
// A local page titled "Garden notes" is open, so it is in history. Ctrl+K
// goes to the page as a key (DevTools sends it with a native key code, so it
// takes the browser's key path, as in check-find.ts), the command bar opens,
// and "garden" is typed into it. Chrome's providers (ABI 1.11's
// suggest_start) must answer with that page from history and a search for
// the text, which the UI log lists once they are done.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: keys are posted to windows.

import { rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  devToolsFlag,
  devToolsHttp,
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

type Target = { type: string; url: string; webSocketDebuggerUrl: string };
function page(): Target | undefined {
  const r = devToolsHttp(profile, `/json`);
  try {
    return (JSON.parse(r) as Target[]).find((t) => t.type === "page" && t.url.startsWith(PAGE));
  } catch {
    return undefined;
  }
}

/// Ctrl+K in the page, as a user's would reach it.
async function ctrlK() {
  const target = page();
  if (!target) throw new Error("no page");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  const commands = [
    { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } },
    ...["rawKeyDown", "keyUp"].map((type) => ({
      method: "Input.dispatchKeyEvent",
      params: { type, windowsVirtualKeyCode: 0x4b, nativeVirtualKeyCode: 0x4b, modifiers: 2 },
    })),
  ];
  for (const [index, command] of commands.entries()) {
    const answer = new Promise((resolve) => {
      socket.onmessage = (message) => {
        if (JSON.parse(String(message.data)).id === index + 1) resolve(undefined);
      };
    });
    socket.send(JSON.stringify({ id: index + 1, ...command }));
    await answer;
  }
  socket.close();
}

const suggestionsFor = (text: string) =>
  [...readLog(log).matchAll(/ui: suggestions for "([^"]*)": (.*)/g)].filter((m) => m[1] === text).pop()?.[2];

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: PAGE, JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});

const foreground = watchForeground(browser.pid, "suggestions");
try {
  const state = await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/));
  const scale = Number(state[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the page", 20_000, () => page());
  // History writes the visit a moment after the page loads.
  await sleep(3000);

  await ctrlK();
  const shared = sharedOverlayRequested();
  // The bar's window: 620 DIPs wide plus 128 on each side for its shadow.
  const bar = await waitFor("the command bar", 5_000, () =>
    shared ? sharedRegion(main.hwnd, log, "command-bar") : children(main.hwnd).find(
      (c) => c.visible && c.className === "Zed::Window" && Math.abs(c.rect.right - c.rect.left - (620 + 256) * scale) < 4,
    ),
  );
  ps("postchars", bar.hwnd, "garden");
  const found = await waitFor("Chrome's suggestions for garden", 15_000, () => suggestionsFor("garden")).catch(
    () => undefined,
  );
  ps("print", main.hwnd, shot);
  record(
    "suggestions: typing in the command bar lists the page from history",
    found !== undefined && found.includes(`history ${PAGE}`),
    found ? `suggested: ${found}` : "no finished suggestions in the log",
  );
  record(
    "suggestions: and a search for the text",
    found !== undefined && /search \S+/.test(found),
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
