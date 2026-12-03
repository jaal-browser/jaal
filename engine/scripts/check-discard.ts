// `bun engine/scripts/check-discard.ts`: a tab discarded while it is still
// loading must not take the browser down.
//
// On a laptop short of memory Chrome discards background tabs, also ones
// still loading right after a session restore. Chrome then told extensions
// the tab was "loading" and "discarded" at once, and a DCHECK in
// ExtensionTabUtil::CreateTabObject (on in jaal's non-official builds)
// stopped the browser. The discarded-tab-is-unloaded patch fixes the order.
//
// A small extension listens for tab updates, opens a page that keeps
// loading (a local server that never answers in time) and discards it. The
// check passes when the browser is still running and the extension saw the
// tab as discarded and unloaded.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { EXE, finish, inBackground, profileDir, record, sleep, stopTree, waitFor, watchForeground } from "./accept";

const PORT = 9336;
const SLOW_PORT = 9337;
const profile = profileDir("engine-discard", "check");
const extension = join(profile, "..", "discard-extension");
mkdirSync(extension, { recursive: true });

writeFileSync(
  join(extension, "manifest.json"),
  JSON.stringify({
    manifest_version: 3,
    name: "jaal discard check",
    version: "1",
    permissions: ["tabs"],
    background: { service_worker: "background.js" },
  }),
);
writeFileSync(
  join(extension, "background.js"),
  `
let seen = null;
// The listener is what makes Chrome describe the tab to extensions.
chrome.tabs.onUpdated.addListener((id, change, tab) => {
  if (change.discarded) seen = tab.status;
});
chrome.runtime.onInstalled.addListener(async () => {
  const tab = await chrome.tabs.create({ url: "http://127.0.0.1:${SLOW_PORT}/slow", active: false });
  // Long enough for the load to start, well before it could finish.
  await new Promise((resolve) => setTimeout(resolve, 1500));
  let result;
  try {
    await chrome.tabs.discard(tab.id);
    await new Promise((resolve) => setTimeout(resolve, 1000));
    result = "discarded-" + seen;
  } catch (error) {
    result = "error-" + error.message;
  }
  chrome.tabs.create({ url: "data:text/html,<title>" + result + "</title>", active: false });
});
`,
);

// Answers after 30 s: long past the end of the check.
const slow = Bun.serve({
  port: SLOW_PORT,
  fetch: () => new Promise((resolve) => setTimeout(() => resolve(new Response("late")), 30_000)),
});

const browser = Bun.spawn(
  [
    EXE,
    `--user-data-dir=${profile}`,
    `--remote-debugging-port=${PORT}`,
    `--load-extension=${extension}`,
    ...inBackground("DisableLoadExtensionCommandLineSwitch"),
  ],
  { env: { ...process.env, JAAL_UI_URL: "about:blank" }, stdout: "ignore", stderr: "ignore" },
);

function titles(): string[] {
  const r = Bun.spawnSync(["curl", "-s", `http://127.0.0.1:${PORT}/json`], { stdout: "pipe" });
  try {
    return (JSON.parse(r.stdout.toString()) as { title: string }[]).map((t) => t.title);
  } catch {
    return [];
  }
}

const foreground = watchForeground(browser.pid, "discard");
try {
  const result = await waitFor("the extension's result", 30_000, () =>
    titles().find((title) => title.startsWith("discarded-") || title.startsWith("error-")),
  ).catch(() => "none");
  await sleep(2000);
  const alive = browser.exitCode === null;
  record(
    "discard: a tab discarded while loading leaves the browser running",
    alive && result === "discarded-unloaded",
    `browser ${alive ? "running" : `exited with ${browser.exitCode}`}; extension saw ${result}`,
  );
} finally {
  stopTree(browser.pid);
  slow.stop(true);
}
foreground();
process.exit(finish());
