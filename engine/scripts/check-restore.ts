// `bun engine/scripts/check-restore.ts`: checks that tabs survive a restart,
// that Ctrl+Shift+T reopens closed tabs, also ones closed before the
// restart, and that Ctrl+H opens history.
//
// Needs a built engine and the UI library in out/Release (see
// acceptance-m2.ts). It never moves the pointer or takes
// the foreground: tabs open and close over the DevTools protocol, keys go in
// through it as if typed in the page, and the window gets a posted WM_CLOSE.

import { rmSync } from "node:fs";
import { join } from "node:path";
import { EXE, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground, profileDir, ps, readLog, record, sleep, stopTree, topLevel, waitFor, watchForeground } from "./accept";
import { DevTools } from "./daily-devtools";

const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: (request) => new Response(`<!doctype html><title>${new URL(request.url).pathname.slice(1)}</title>`, {
    headers: { "Content-Type": "text/html" },
  }),
});
const KEPT = ["first", "second"].map((path) => new URL(path, fixture.url).href);
const CLOSED_BEFORE_RESTART = new URL("closed", fixture.url).href;
const profile = profileDir("engine-restore", "check");
const log = join(profile, "..", "check-ui.log");

type Target = { id: string; type: string; url: string; title: string; webSocketDebuggerUrl: string };

function targets(): Target[] {
  const r = devToolsHttp(profile, `/json`);
  try {
    return (JSON.parse(r) as Target[]).filter((t) => t.type === "page");
  } catch {
    return [];
  }
}
const urls = () => targets().map((t) => t.url);
const open = (url: string) =>
  devToolsHttp(profile, `/json/new?${url}`, "PUT");
const close = (url: string) => {
  const target = targets().find((t) => t.url === url);
  if (target) devToolsHttp(profile, `/json/close/${target.id}`);
};

async function committed(url: string) {
  const title = new URL(url).pathname.slice(1);
  const target = await waitFor(`the tab for ${title}`, 20_000, () => targets().find((tab) => tab.url === url));
  if (target.title !== title) {
    // A cold Windows launch can restart the network service during the
    // first navigation. Wait for a committed page before saving its session.
    const page = await DevTools.connect(target.webSocketDebuggerUrl);
    try {
      await page.send("Page.navigate", { url });
    } finally {
      page.close();
    }
  }
  await waitFor(`the committed page ${title}`, 20_000, () => targets().some((tab) => tab.url === url && tab.title === title));
}

/// A key typed in a page, as Chrome's key path sees it: jaal's shortcut
/// filter gets it before the page, the app after the page left it alone.
async function press(windowsKeyCode: number, modifiers: { ctrl?: boolean; shift?: boolean }) {
  const target = targets()[0];
  if (!target) throw new Error("no page to type in");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  // DevTools' bits: Ctrl 2, Shift 8.
  const bits = (modifiers.ctrl ? 2 : 0) | (modifiers.shift ? 8 : 0);
  let id = 0;
  for (const type of ["rawKeyDown", "keyUp"]) {
    // A native key code makes DevTools pass the key through the browser's
    // key path, where jaal's shortcuts are, instead of only to the page.
    const params = { type, windowsVirtualKeyCode: windowsKeyCode, nativeVirtualKeyCode: windowsKeyCode, modifiers: bits };
    socket.send(JSON.stringify({ id: ++id, method: "Input.dispatchKeyEvent", params }));
  }
  await sleep(300);
  socket.close();
}
const ctrlShiftT = () => press(0x54, { ctrl: true, shift: true });

/// One foreground watch per browser this check starts.
const watchers: (() => void)[] = [];

function start(env: Record<string, string>) {
  const proc = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: { ...process.env, JAAL_UI_LOG: log, ...env },
    stdout: "ignore",
    stderr: "ignore",
  });
  watchers.push(watchForeground(proc.pid, "restore"));
  return proc;
}

/// Closes the window the way its close button does, so Chrome saves the
/// session as at a normal quit, and waits for the process to end. Chrome
/// started with a DevTools port and no startup window (jaal always passes
/// --no-startup-window) stays up for its DevTools client after the last
/// window, so the check then asks it to end over DevTools.
async function quit(browser: ReturnType<typeof start>) {
  const main = topLevel(browser.pid).find((w) => w.owner === "0");
  if (!main) return false;
  ps("close", main.hwnd);
  const windowGone = await waitFor("the window to close", 20_000, () => !topLevel(browser.pid).some((w) => w.hwnd === main.hwnd)).then(
    () => true,
    () => false,
  );
  await closeDevToolsBrowser(profile);
  const ended = await Promise.race([browser.exited.then(() => true), sleep(20_000).then(() => false)]);
  if (!ended) stopTree(browser.pid);
  return windowGone && ended;
}

let browser = start({ JAAL_UI_URL: KEPT.join("|") });
try {
  // First run: two tabs to keep, and one closed before quitting.
  for (const url of KEPT) await committed(url);
  open(CLOSED_BEFORE_RESTART);
  await committed(CLOSED_BEFORE_RESTART);
  await sleep(2000);
  close(CLOSED_BEFORE_RESTART);
  await waitFor("the tab to go", 10_000, () => !urls().includes(CLOSED_BEFORE_RESTART));
  // Chrome writes session changes on a timer of a few seconds.
  await sleep(4000);
  const quitCleanly = await quit(browser);
  record("restore: the first run closes when its window does", quitCleanly, quitCleanly ? "the window closed and the process ended" : "the window or the process stayed; stopped it");

  // Second run, with no tabs asked for: the last session comes back.
  rmSync(log, { force: true });
  browser = start({});
  await waitFor("the session to restore", 30_000, () => readLog(log).includes("ui: session restored"));
  const line = readLog(log).split(/\r?\n/).find((l) => l.startsWith("ui: session restored"));
  await waitFor("the restored tabs' targets", 5_000, () => KEPT.every((url) => urls().includes(url))).catch(() => false);
  const restored = urls();
  record(
    "restore: the last session's tabs come back after a restart",
    KEPT.every((url) => restored.includes(url)) && restored.length === KEPT.length,
    `${line}; tabs: ${restored.join(", ")}`,
  );

  await ctrlShiftT();
  const reopened = await waitFor("a tab closed before the restart", 15_000, () => urls().includes(CLOSED_BEFORE_RESTART)).then(
    () => true,
    () => false,
  );
  record("restore: Ctrl+Shift+T reopens a tab closed before the restart", reopened, `tabs: ${urls().join(", ")}`);

  close(KEPT[1]);
  await waitFor("the tab to go", 10_000, () => !urls().includes(KEPT[1]));
  await ctrlShiftT();
  const back = await waitFor("the closed tab", 15_000, () => urls().includes(KEPT[1])).then(
    () => true,
    () => false,
  );
  record("restore: Ctrl+Shift+T reopens the tab just closed", back, `tabs: ${urls().join(", ")}`);

  // Nothing else was closed. The window Chrome saw close at the last quit
  // must not come back as a second copy of the restored tabs.
  const before = urls().length;
  await ctrlShiftT();
  await sleep(3000);
  const nothing = readLog(log).includes("ui: no closed tab to reopen") && urls().length === before;
  record("restore: Ctrl+Shift+T with nothing closed reopens nothing", nothing, `tabs: ${urls().join(", ")}`);

  // Ctrl+H opens the Library at History (docs/design/2026-12-07-polish.md,
  // L4); chrome://history stays reachable as the "Chrome history" command.
  await press(0x48, { ctrl: true });
  const history = await waitFor("the Library's History", 15_000, () => readLog(log).includes("ui: library opened (History)")).then(
    () => true,
    () => false,
  );
  record("restore: Ctrl+H opens the Library at History", history, `tabs: ${urls().join(", ")}`);
} catch (error) {
  record("restore", false, String(error instanceof Error ? error.message : error));
} finally {
  if (!(await quit(browser))) stopTree(browser.pid);
  fixture.stop(true);
}
for (const watcher of watchers) watcher();
process.exit(finish());
