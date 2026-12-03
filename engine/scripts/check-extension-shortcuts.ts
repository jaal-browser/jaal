// `bun engine/scripts/check-extension-shortcuts.ts`: extensions' keyboard
// shortcuts work in jaal, as password managers need (1Password's
// Ctrl+Shift+X opens its popup; Bitwarden's Ctrl+Shift+L fills a login).
//
// Chrome runs them from its toolbar and BrowserView, which jaal doesn't
// have, so before this no extension shortcut did anything. A small
// extension asks for two: a named command (Ctrl+Shift+Y), whose handler
// opens a tab titled after it, and "_execute_action" (Ctrl+Shift+U), which
// opens the extension's popup. Both keys go to a page through DevTools on
// Chrome's real key path.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground.

import { mkdirSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  finish,
  inBackground,
  owned,
  profileDir,
  readLog,
  record,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
} from "./accept";

const PORT = 9342;
const profile = profileDir("engine-extension-shortcuts", "check");
const log = join(profile, "..", "check-ui.log");
// A log left from the last run would answer every wait at once.
rmSync(log, { force: true });
const extension = join(profile, "..", "shortcut-extension");
mkdirSync(extension, { recursive: true });

writeFileSync(
  join(extension, "manifest.json"),
  JSON.stringify({
    manifest_version: 3,
    name: "jaal shortcut check",
    version: "1",
    background: { service_worker: "background.js" },
    action: { default_popup: "popup.html" },
    commands: {
      "say-hello": { suggested_key: { default: "Ctrl+Shift+Y" }, description: "Say hello" },
      _execute_action: { suggested_key: { default: "Ctrl+Shift+U" } },
    },
  }),
);
writeFileSync(
  join(extension, "background.js"),
  `chrome.commands.onCommand.addListener((command) => {
  chrome.tabs.create({ url: "data:text/html,<title>command-" + command + "</title>", active: false });
});`,
);
writeFileSync(join(extension, "popup.html"), "<!doctype html><body style='width:200px;height:120px'>popup</body>");

type Target = { type: string; url: string; title: string; webSocketDebuggerUrl: string };
function targets(): Target[] {
  const r = Bun.spawnSync(["curl", "-s", `http://127.0.0.1:${PORT}/json`], { stdout: "pipe" });
  try {
    return JSON.parse(r.stdout.toString()) as Target[];
  } catch {
    return [];
  }
}

/// A key chord typed in the page, on Chrome's real key path.
async function press(code: number) {
  const page = targets().find((t) => t.type === "page" && t.url.startsWith("data:") && t.title === "start");
  if (!page) throw new Error("no page to type in");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  const commands = [
    { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } },
    // DevTools' bits: Ctrl 2, Shift 8.
    ...["rawKeyDown", "keyUp"].map((type) => ({
      method: "Input.dispatchKeyEvent",
      params: { type, windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers: 2 | 8 },
    })),
  ];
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

const browser = Bun.spawn(
  [
    EXE,
    `--user-data-dir=${profile}`,
    `--remote-debugging-port=${PORT}`,
    `--load-extension=${extension}`,
    ...inBackground("DisableLoadExtensionCommandLineSwitch"),
  ],
  {
    env: { ...process.env, JAAL_UI_URL: "data:text/html,<title>start</title><p>keys</p>", JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  },
);
const foreground = watchForeground(browser.pid, "extension shortcuts");

try {
  const main = await waitFor("the browser window", 30_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the extension", 20_000, () => /ui: [1-9]\d* extensions/.test(readLog(log)));
  await waitFor("the page", 20_000, () => targets().some((t) => t.title === "start"));
  await sleep(2000);

  await press(0x59); // Ctrl+Shift+Y
  const named = await waitFor("the command's tab", 8_000, () =>
    targets().some((t) => t.title === "command-say-hello"),
  ).catch(() => false);
  record(
    "extension shortcuts: a named command's shortcut reaches the extension",
    named === true,
    named === true ? "the extension opened its tab" : `titles: ${targets().map((t) => t.title).join(", ")}`,
  );

  const before = owned(main.hwnd).map((w) => w.hwnd);
  await press(0x55); // Ctrl+Shift+U
  const popup = await waitFor("the popup", 8_000, () => owned(main.hwnd).find((w) => !before.includes(w.hwnd))).catch(
    () => undefined,
  );
  record(
    "extension shortcuts: the action's shortcut opens the extension's popup",
    popup !== undefined,
    popup ? `popup window ${popup.hwnd} (${popup.className})` : "no popup window",
  );
} catch (error) {
  record("extension shortcuts", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
foreground();
process.exit(finish());
