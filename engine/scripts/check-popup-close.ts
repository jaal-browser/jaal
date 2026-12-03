// `bun engine/scripts/check-popup-close.ts`: closing a window after one of
// its extension popups was open must quit cleanly.
//
// The window keeps a pointer to the empty view that extension popups anchor
// to. The window's views went away before that pointer was cleared, so
// Chrome's dangling-pointer check (on in jaal's non-official builds) stopped
// the browser as the window closed.
//
// A small extension with a popup is pinned before the first start, so its
// button sits at the right end of the address. The check clicks it, closes
// the window, and passes when the browser exits by itself with code 0 and no
// crash report.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: the click and WM_CLOSE are posted.

import { generateKeyPairSync, createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, writeFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { EXE, children, finish, inBackground, profileDir, ps, readLog, record, sleep, stopTree, topLevel, waitFor, watchForeground } from "./accept";

const profile = profileDir("engine-popup-close", "check");
const log = join(profile, "..", "check-ui.log");
// A log left from the last run would answer every wait at once.
rmSync(log, { force: true });
const extension = join(profile, "..", "popup-extension");
mkdirSync(extension, { recursive: true });

// A fixed key gives the extension a known ID, so it can be pinned up front.
const { publicKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
const der = publicKey.export({ type: "spki", format: "der" });
const id = [...createHash("sha256").update(der).digest().subarray(0, 16)]
  .flatMap((byte) => [byte >> 4, byte & 15])
  .map((nibble) => String.fromCharCode(97 + nibble))
  .join("");

writeFileSync(
  join(extension, "manifest.json"),
  JSON.stringify({
    manifest_version: 3,
    name: "jaal popup check",
    version: "1",
    key: der.toString("base64"),
    action: { default_popup: "popup.html" },
  }),
);
writeFileSync(join(extension, "popup.html"), "<!doctype html><body style='width:200px;height:120px'>popup</body>");

mkdirSync(join(profile, "Default"), { recursive: true });
writeFileSync(join(profile, "Default", "Preferences"), JSON.stringify({ extensions: { pinned_extensions: [id] } }));

const reports = join(profile, "Crashpad", "reports");
const dumps = () => (existsSync(reports) ? readdirSync(reports).filter((name) => name.endsWith(".dmp")) : []);

const browser = Bun.spawn(
  [
    EXE,
    `--user-data-dir=${profile}`,
    `--load-extension=${extension}`,
    ...inBackground("DisableLoadExtensionCommandLineSwitch"),
  ],
  { env: { ...process.env, JAAL_UI_URL: "about:blank", JAAL_UI_LOG: log }, stdout: "ignore", stderr: "ignore" },
);

const foreground = watchForeground(browser.pid, "popup close");
try {
  const state = await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/));
  const scale = Number(state[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the extension", 20_000, () => /ui: [1-9]\d* extensions/.test(readLog(log)));
  await sleep(1500);
  const sidebar = children(main.hwnd)
    .filter((c) => c.visible && c.className === "Zed::Window")
    .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0].hwnd;
  // The pinned button: 24 DIPs wide, left of the site panel's button at the
  // address's right end. The address ends 10 DIPs in from the 236 DIP
  // sidebar's edge with 9 of padding; the 22 DIP site button reaches 3 into
  // it, and 8 separate the two buttons. The address is the 32 DIP row under
  // the 42 DIP top row.
  const px = (v: number) => Math.round(v * scale);
  const siteButtonLeft = 236 - 10 - 9 + 3 - 22;
  ps("postclick", sidebar, px(siteButtonLeft - 8 - 12), px(42 + 16));
  const ran = await waitFor("the popup", 10_000, () => readLog(log).includes(`ui: ran extension ${id}`)).catch(() => false);
  await sleep(1500);

  ps("close", main.hwnd);
  const ended = await Promise.race([browser.exited.then(() => true), sleep(20_000).then(() => false)]);
  await sleep(1000);
  record(
    "popup close: closing the window after an extension popup quits cleanly",
    ran === true && ended && browser.exitCode === 0 && dumps().length === 0,
    `popup ${ran === true ? "opened" : "never opened"}; ${ended ? `exit code ${browser.exitCode}` : "still running after 20 s"}; ${dumps().length} crash reports`,
  );
} catch (error) {
  record("popup close", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
foreground();
process.exit(finish());
