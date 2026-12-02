// `bun engine/scripts/check-find.ts`: find in page in the real app.
//
// A page with "apple" three times is open. Ctrl+F goes to the page as a key
// (DevTools sends it with a native key code, so it takes the browser's key
// path), the find bar opens, "apple" is typed into it, Enter moves to the
// next match, the up button to the previous one, and Esc closes it. The
// counts come from the UI log; the page's selection afterwards comes from
// DevTools, since closing keeps the selected match selected, as in Chrome.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: keys and clicks are posted to windows.

import { rmSync } from "node:fs";
import { join } from "node:path";
import { EXE, children, finish, inBackground, profileDir, ps, readLog, record, sleep, stopTree, topLevel, waitFor } from "./accept";

const PORT = 9338;
const profile = profileDir("engine-find", "check");
const log = join(profile, "..", "check-ui.log");
const shot = join(profile, "..", "find-bar.png");
const windowShot = join(profile, "..", "find-window.png");
const PAGE =
  "data:text/html,<title>fruit</title><p style='font:20px sans-serif'>apple banana apple cherry apple</p>";

rmSync(log, { force: true });

type Target = { type: string; url: string; webSocketDebuggerUrl: string };
function page(): Target | undefined {
  const r = Bun.spawnSync(["curl", "-s", `http://127.0.0.1:${PORT}/json`], { stdout: "pipe" });
  try {
    return (JSON.parse(r.stdout.toString()) as Target[]).find((t) => t.type === "page" && t.url.startsWith("data:"));
  } catch {
    return undefined;
  }
}

/// Sends DevTools commands to the page, one after the other.
async function devtools(...commands: { method: string; params?: object }[]): Promise<unknown[]> {
  const target = page();
  if (!target) throw new Error("no page");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  const answers: unknown[] = [];
  for (const [index, command] of commands.entries()) {
    const answer = new Promise((resolve) => {
      socket.onmessage = (message) => {
        const data = JSON.parse(String(message.data));
        if (data.id === index + 1) resolve(data.result);
      };
    });
    socket.send(JSON.stringify({ id: index + 1, ...command }));
    answers.push(await answer);
  }
  socket.close();
  return answers;
}

// A user's Ctrl+F reaches a page in the active window. The check's window
// may lose activation to whatever the laptop's user is doing, and an
// inactive page drops DevTools' keys, so the page is told to act focused.
const ctrlF = () =>
  devtools(
    { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } },
    ...["mousePressed", "mouseReleased"].map((type) => ({
      method: "Input.dispatchMouseEvent",
      params: { type, x: 300, y: 200, button: "left", clickCount: 1 },
    })),
    ...["rawKeyDown", "keyUp"].map((type) => ({
      method: "Input.dispatchKeyEvent",
      params: { type, windowsVirtualKeyCode: 0x46, nativeVirtualKeyCode: 0x46, modifiers: 2 },
    })),
  );

const lastFound = () => [...readLog(log).matchAll(/ui: found (\d+) of (\d+)/g)].pop()?.slice(1).join(" of ");

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, `--remote-debugging-port=${PORT}`, ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: PAGE, JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});

try {
  const state = await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/));
  const scale = Number(state[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the page", 20_000, () => page());
  await sleep(1500);

  // DevTools sometimes drops a key sent this soon after the page loaded:
  // then the log has no Key event at all. One more try tells that apart
  // from a find bar that doesn't open.
  let tries = 0;
  let opened: boolean = false;
  while (!opened && tries < 2) {
    tries++;
    await ctrlF();
    opened = await waitFor("the find bar", 3_000, () => readLog(log).includes("ui: find bar opened")).catch(() => false);
  }
  // The bar's window: a Zed window about 348 by 86 DIPs.
  const bar = await waitFor("the find bar's window", 5_000, () =>
    children(main.hwnd).find(
      (c) => c.visible && c.className === "Zed::Window" && Math.abs(c.rect.right - c.rect.left - 348 * scale) < 4,
    ),
  ).catch(() => undefined);
  record("find: Ctrl+F in a page opens the find bar", opened === true && bar !== undefined, opened ? `opened (Ctrl+F sent ${tries} times)` : "no find bar in the log");
  if (!bar) {
    const sizes = children(main.hwnd)
      .filter((c) => c.className === "Zed::Window")
      .map((c) => `${c.rect.right - c.rect.left}x${c.rect.bottom - c.rect.top}${c.visible ? "" : " hidden"}`);
    throw new Error(`no find bar window among ${sizes.join(", ")}`);
  }

  ps("postchars", bar.hwnd, "apple");
  const typed = await waitFor("three matches", 5_000, () => lastFound() === "1 of 3").catch(() => lastFound());
  record("find: typing a word counts its matches and selects the first", typed === true, `last count: ${typed === true ? "1 of 3" : typed}`);
  ps("print", bar.hwnd, shot);
  ps("print", main.hwnd, windowShot);

  ps("postkey", bar.hwnd, "enter");
  const next = await waitFor("the second match", 5_000, () => lastFound() === "2 of 3").catch(() => lastFound());
  record("find: Enter selects the next match", next === true, `last count: ${next === true ? "2 of 3" : next}`);

  // The up button: 26 DIPs, left of the down and close buttons, 6 in from
  // the bar's right edge, inside the 24 DIP shadow margin.
  const px = (v: number) => Math.round(v * scale);
  ps("postclick", bar.hwnd, px(24 + 300 - 6 - 26 * 2 - 13), px(24 + 19));
  const previous = await waitFor("the first match again", 5_000, () => lastFound() === "1 of 3").catch(() => lastFound());
  record("find: the up button selects the previous match", previous === true, `last count: ${previous === true ? "1 of 3" : previous}`);

  const frontBeforeClose = ps("foreground").trim();
  ps("postkey", bar.hwnd, "esc");
  const closed = await waitFor("the bar to close", 5_000, () => readLog(log).includes("ui: find bar closed")).catch(() => false);
  await sleep(500);
  const frontAfterClose = ps("foreground").trim();
  // jaal runs in the background here (inBackground), so the check never
  // takes the laptop's foreground: not when find opens, nor as it closes.
  record(
    "find: the check's window never comes to the front",
    frontBeforeClose !== main.hwnd && frontAfterClose !== main.hwnd,
    `foreground before Esc ${frontBeforeClose}, after ${frontAfterClose}; jaal's window ${main.hwnd}`,
  );
  const [selection] = (await devtools({
    method: "Runtime.evaluate",
    params: { expression: "String(getSelection())", returnByValue: true },
  })) as { result: { value: string } }[];
  record(
    "find: Esc closes the bar and keeps the match selected",
    closed === true && selection.result.value === "apple",
    `${closed ? "closed" : "still open"}; selection: "${selection.result.value}"; screenshot: ${shot}`,
  );
} catch (error) {
  record("find", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
process.exit(finish());
