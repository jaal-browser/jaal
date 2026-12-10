// Read the actual Shell property store from a running window in a
// disposable Velopack layout. The root launcher and updater are markers
// only. Start Chrome directly with an isolated test profile.
import assert from "node:assert/strict";
import { linkSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { finish, inBackground, OUT, profileDir, record, stopTree, topLevel, waitFor, watchForeground } from "./accept";

const profile = profileDir("engine-taskbar", "profile");
const root = join(dirname(profile), "test install");
const current = join(root, "current");
const log = join(dirname(profile), "ui.log");
const title = "jaal taskbar test";
const launcher = join(root, `${title}.exe`);
const fixture = `<package><metadata><id>jaal-browser</id><version>1.0.0</version><mainExe>jaal-launcher.exe</mainExe><title>${title}</title></metadata></package>`;

function linkRuntime(from: string, to: string) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const source = join(from, entry.name);
    const dest = join(to, entry.name);
    if (entry.isDirectory()) linkRuntime(source, dest);
    else if (entry.isFile()) linkSync(source, dest);
  }
}
linkRuntime(OUT, current);
writeFileSync(join(root, "Update.exe"), "");
writeFileSync(launcher, "");
writeFileSync(join(current, "sq.version"), fixture);

rmSync(log, { force: true });
const browser = Bun.spawn([join(current, "chrome.exe"), `--user-data-dir=${profile}`, ...inBackground()], {
  env: { ...process.env, JAAL_UPDATE_URL: "", JAAL_UI_URL: "about:blank", JAAL_UI_SOUND: "off", JAAL_UI_LOG: log },
  stdout: "ignore", stderr: "ignore",
});
const foreground = watchForeground(browser.pid, "taskbar identity");
try {
  const readProperties = async (hwnd: string) => {
    const child = Bun.spawn([
      "powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File",
      join(import.meta.dir, "taskbar-properties.ps1"), hwnd,
    ], { stdout: "pipe", stderr: "pipe" });
    const [out, err, code] = await Promise.all([child.stdout.text(), child.stderr.text(), child.exited]);
    assert.equal(code, 0, err);
    return JSON.parse(out);
  };
  const win = await waitFor("the installed browser window", 30_000, () =>
    topLevel(browser.pid).find((window) => window.owner === "0" && window.className.startsWith("Chrome_WidgetWin")));
  const props = await readProperties(win.hwnd);
  assert.deepEqual(props.slice(0, 3), ["velopack.jaal-browser", `"${launcher}"`, title]);
  assert.equal(props[3], `${launcher},0`);
  record("Windows taskbar relaunch properties name the root launcher for command and icon", true, launcher);
} catch (error) {
  record("Windows taskbar relaunch properties name the root launcher for command and icon", false, String(error));
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  foreground();
}
process.exit(finish());
