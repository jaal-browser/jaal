// `bun engine/scripts/check-compact.ts`: hiding the sidebar (the design's
// "No sidebar" view) in the real app.
//
// The sidebar button hides the sidebar: the page takes the window inside
// the frame, and the sidebar's window shrinks to the frame's strip at the
// left edge. The pointer on that strip slides the sidebar back over the
// page; the pointer leaving hides it again. The choice survives a restart.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: moves, clicks and leaves are posted to
// the sidebar's window.

import { readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  devToolsFlag,
  devToolsHttp,
  children,
  closeDevToolsBrowser,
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

const profile = profileDir("engine-compact", "check");

/// Sends DevTools commands to the example.com page, one after the other.
async function devtools(...commands: { method: string; params?: object }[]) {
  const r = devToolsHttp(profile, `/json`);
  const target = (JSON.parse(r) as { type: string; url: string; webSocketDebuggerUrl: string }[]).find(
    (t) => t.type === "page" && t.url.includes("example.com"),
  );
  if (!target) throw new Error("no example.com page");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  for (const [index, command] of commands.entries()) {
    const answer = new Promise((resolve) => {
      socket.onmessage = (message) => {
        if (JSON.parse(String(message.data)).id === index + 1) resolve(null);
      };
    });
    socket.send(JSON.stringify({ id: index + 1, ...command }));
    await answer;
  }
  socket.close();
}

// One log per start, so the first run's log stays to read.
let log = "";
let starts = 0;
const file = join(profile, "Default", "jaal-sidebar.json");
const shot = join(profile, "..", "sidebar-out.png");

/// One foreground watch per browser this check starts.
const watchers: (() => void)[] = [];

function start() {
  log = join(profile, "..", `check-ui-${++starts}.log`);
  rmSync(log, { force: true });
  const proc = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: { ...process.env, JAAL_UI_URL: "https://example.com/", JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  watchers.push(watchForeground(proc.pid, "compact"));
  return proc;
}

/// The app's sidebar window (the only Zed window while nothing is open over
/// the page), its width in DIPs, and the scale.
async function sidebarOf(browser: ReturnType<typeof start>) {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  const view = () => sharedOverlayRequested()
    ? sharedRegion(main.hwnd, log, lastLayout() === "SidebarHidden" ? "sidebar-edge" : "sidebar")
    : children(main.hwnd).find((c) => c.visible && c.className === "Zed::Window");
  const width = () => {
    const v = view();
    return v ? Math.round((v.rect.right - v.rect.left) / scale) : 0;
  };
  return { main, scale, view, width };
}

const lastLayout = () => [...readLog(log).matchAll(/ui: layout (\w+)/g)].pop()?.[1];
const compactSaved = () => JSON.parse(readFileSync(file, "utf8")).compact === true;

let browser = start();
try {
  let side = await sidebarOf(browser);
  await waitFor("the page", 30_000, () => /TabState.*example\.com/.test(readLog(log)));
  await sleep(1500);

  // The sidebar button: the first of the top row's 26 DIP buttons, inside
  // the sidebar's 10 DIP padding, in the 42 DIP row.
  const px = (v: number) => Math.round(v * side.scale);
  ps("postclick", side.view()!.hwnd, px(10 + 13), px(21));
  const hidden = await waitFor("the sidebar to hide", 5_000, () => lastLayout() === "SidebarHidden").catch(() => false);
  await sleep(500);
  record(
    "compact: the sidebar button hides the sidebar to the frame's strip",
    hidden === true && side.width() === 8 && compactSaved(),
    `layout ${lastLayout()}; sidebar window ${side.width()} DIPs wide; saved compact: ${compactSaved()}`,
  );

  // The pointer on the strip, then off the window. Windows sends
  // WM_MOUSELEAVE itself when the real pointer isn't over the window, but
  // not always at once, so the check posts its own.
  ps("postmove", side.view()!.hwnd, px(4), px(300));
  const out = await waitFor("the sidebar to slide out", 5_000, () => lastLayout() === "SidebarOut").catch(() => false);
  const shared = sharedOverlayRequested();
  if (shared) await waitFor("the slide-out animation to finish", 5_000, () => /ui: sidebar slid out in /.test(readLog(log)));
  const outWidth = side.width();
  ps("postleave", side.view()!.hwnd);
  const hiddenAgain = await waitFor("the sidebar to hide", 5_000, () => lastLayout() === "SidebarHidden").catch(() => false);
  await sleep(300);
  // The slide is drawn frame by frame (motion.rs: about 320 ms in, 220 ms
  // away), and the UI logs how many frames each took.
  const frames = [...readLog(log).matchAll(/ui: sidebar slid (out|away) in (\d+) frames/g)].map((m) => `${m[1]} ${m[2]}`);
  record(
    "compact: the sidebar slides, over several frames each way",
    frames.length >= 2 && frames.every((f) => Number(f.split(" ")[1]) >= 5),
    `frames: ${frames.join(", ") || "none logged"}`,
  );
  record(
    "compact: the pointer at the left edge slides the sidebar out, and leaving hides it",
    out === true && outWidth === 236 + (shared ? 0 : 24) && hiddenAgain === true && side.width() === 8,
    `out: ${out === true} at ${outWidth} DIPs; hidden again: ${hiddenAgain === true} at ${side.width()} DIPs`,
  );

  // Ctrl+L in the page: the address lifts into the command bar in the
  // middle of the page (the address bar's option B), so the hidden sidebar
  // stays hidden.
  await devtools(
    { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } },
    ...["rawKeyDown", "keyUp"].map((type) => ({
      method: "Input.dispatchKeyEvent",
      params: { type, windowsVirtualKeyCode: 0x4c, nativeVirtualKeyCode: 0x4c, modifiers: 2 },
    })),
  );
  // The bar's window: 620 DIPs wide plus 128 on each side for its shadow.
  const bar = await waitFor("the command bar with the address", 5_000, () =>
    readLog(log).includes("ui: command bar opened (ThisTab)") &&
    (shared ? sharedRegion(side.main.hwnd, log, "command-bar") : children(side.main.hwnd).find(
      (c) => c.visible && c.className === "Zed::Window" && Math.abs(c.rect.right - c.rect.left - (620 + 256) * side.scale) < 4,
    )),
  ).catch(() => undefined);
  await sleep(800);
  ps("print", side.main.hwnd, shot);
  // With the bar open there are two GPUI windows: the sidebar is the other.
  const sidebar = shared ? sharedRegion(side.main.hwnd, log, "sidebar-edge") : children(side.main.hwnd).find(
    (c) => c.visible && c.className === "Zed::Window" && c.hwnd !== (bar ? bar.hwnd : ""),
  );
  const sidebarWidth = sidebar ? Math.round((sidebar.rect.right - sidebar.rect.left) / side.scale) : 0;
  record(
    "compact: Ctrl+L lifts the address into the centered bar and the sidebar stays hidden",
    bar !== undefined && sidebarWidth === 8 && lastLayout() === "SidebarHidden",
    `bar ${bar ? "open" : "not found"}; layout ${lastLayout()}; sidebar window ${sidebarWidth} DIPs wide; ${shot}`,
  );
  if (bar) ps("postkey", bar.hwnd, "esc");
  const closed = await waitFor("the bar to close", 5_000, () => readLog(log).includes("ui: command bar closed")).catch(
    () => false,
  );
  await sleep(300);
  record(
    "compact: Esc closes the bar and the sidebar is still hidden",
    closed === true && side.width() === 8 && lastLayout() === "SidebarHidden",
    `closed: ${closed === true}; layout ${lastLayout()}; sidebar window ${side.width()} DIPs wide`,
  );

  ps("close", side.main.hwnd);
  // DevTools can keep Chrome alive after jaal commits its quit.
  await waitFor("the first window to quit", 20_000, () => browser.exitCode !== null || /WindowClosed[\s\S]*WillQuit/.test(readLog(log))).catch(() => false);
  await closeDevToolsBrowser(profile);
  await Promise.race([browser.exited, sleep(20_000)]);
  stopTree(browser.pid);

  browser = start();
  side = await sidebarOf(browser);
  const kept = await waitFor("the hidden layout", 20_000, () => lastLayout() === "SidebarHidden").catch(() => false);
  await sleep(500);
  record(
    "compact: the sidebar stays hidden after a restart",
    kept === true && side.width() === 8,
    `layout ${lastLayout()}; sidebar window ${side.width()} DIPs wide`,
  );
} catch (error) {
  record("compact", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
for (const watcher of watchers) watcher();
process.exit(finish());
