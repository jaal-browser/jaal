// `bun engine/scripts/check-extension-install.ts`: installs Dark Reader from
// the Chrome Web Store in a fresh profile and checks the window still takes
// input afterwards. Before the skip-extension-post-install-dialog patch,
// Chrome followed an install with a "has been added" dialog that, without a
// toolbar to anchor to, became window-modal with no buttons: the window
// stayed disabled until the user found Esc.
//
// Needs a built engine and the UI library in out/Release (see
// acceptance-m2.ts), and the network. It never moves the pointer or takes
// the foreground: the store's button is clicked over the DevTools protocol,
// and Chrome's install dialog gets its click posted to its own window.

import { existsSync } from "node:fs";
import { join } from "node:path";
import { EXE, finish, inBackground, profileDir, ps, record, sleep, stopTree, topLevel, waitFor, watchForeground } from "./accept";

const EXTENSION = "eimadpbcbfnmbkopoojfekhnkhdbieeh"; // Dark Reader
const STORE_PAGE = `https://chromewebstore.google.com/detail/dark-reader/${EXTENSION}`;
const DEVTOOLS_PORT = 9333;
// Chrome's install dialog is 579x266 DIPs at 100%; "Add extension" is
// centered at (375, 206) in it.
const ADD_BUTTON = { x: 375, y: 206 };

const profile = profileDir("engine-extensions", "install");
const installed = () => existsSync(join(profile, "Default", "Extensions", EXTENSION));
const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, `--remote-debugging-port=${DEVTOOLS_PORT}`, ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: STORE_PAGE },
  stdout: "ignore",
  stderr: "ignore",
});

/// Runs JavaScript in the store page as if the user did it, so the store
/// may start an install.
async function storePage() {
  const url = await waitFor("the store page's DevTools target", 30_000, () => {
    const r = Bun.spawnSync(["curl", "-s", `http://127.0.0.1:${DEVTOOLS_PORT}/json`], { stdout: "pipe" });
    try {
      const targets = JSON.parse(r.stdout.toString()) as { type: string; url: string; webSocketDebuggerUrl: string }[];
      return targets.find((t) => t.type === "page" && t.url.includes(EXTENSION))?.webSocketDebuggerUrl;
    } catch {
      return undefined;
    }
  });
  const socket = new WebSocket(url);
  await new Promise((resolve) => (socket.onopen = resolve));
  let next = 0;
  return (expression: string) =>
    new Promise<unknown>((resolve) => {
      const id = ++next;
      socket.addEventListener("message", function reply(message) {
        const data = JSON.parse(String(message.data));
        if (data.id !== id) return;
        socket.removeEventListener("message", reply);
        resolve(data.result?.result?.value);
      });
      socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, userGesture: true, returnByValue: true } }));
    });
}

const foreground = watchForeground(browser.pid, "extension install");
try {
  const evaluate = await storePage();
  const main = await waitFor("the browser window", 30_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));

  // The store keeps its button disabled until it knows the extension isn't
  // installed, which can take a while on a fresh profile.
  const clickAdd = `(() => {
    const button = [...document.querySelectorAll('button')].find((b) => /add to chrome/i.test(b.textContent));
    if (!button || button.disabled) return false;
    button.click();
    return true;
  })()`;
  const deadline = Date.now() + 60_000;
  while (!(await evaluate(clickAdd))) {
    if (Date.now() > deadline) throw new Error("the store's Add to Chrome button never became clickable");
    await sleep(500);
  }

  const dialog = await waitFor("Chrome's install dialog", 15_000, () =>
    topLevel(browser.pid).find((w) => w.owner === main.hwnd),
  );
  // Chrome ignores the install button for a moment after the dialog shows,
  // against click-jacking.
  await sleep(1500);
  ps("postclick", dialog.hwnd, ADD_BUTTON.x, ADD_BUTTON.y);
  await waitFor("the extension to install", 30_000, installed);
  record("extension install: the extension installs from the Web Store", true, `Dark Reader is in the profile`);

  // Chrome's post-install UI shows within a second or two of the install.
  await sleep(5000);
  const left = topLevel(browser.pid).filter((w) => w.owner === main.hwnd);
  const enabled = ps("enabled", main.hwnd) === "1";
  record(
    "extension install: nothing blocks the window afterwards",
    enabled && left.length === 0,
    enabled && left.length === 0
      ? "5 s after the install the window takes input and has no dialog over it"
      : `the window ${enabled ? "takes input" : "is disabled"}, with ${left.length} window(s) over it`,
  );
} catch (error) {
  record("extension install", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
foreground();
process.exit(finish());
