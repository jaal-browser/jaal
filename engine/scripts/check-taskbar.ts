// Read the actual Shell property store from running windows in a
// disposable Velopack layout. The root launcher and updater are markers
// only. Start Chrome directly with isolated test profiles: one opens a
// popup, which Chromium labels with its own per-profile taskbar ID, and a
// fresh one shows first-run setup, a GPUI window. Every window must carry
// jaal's identity to group under the one pinned button.
import assert from "node:assert/strict";
import { linkSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import {
  devToolsFlag, devToolsHttp, finish, inBackground, OUT, profileDir, record, SKIP_SETUP, stopTree, topLevel,
  waitFor, watchForeground,
} from "./accept";
import { DevTools } from "./daily-devtools";

const profile = profileDir("engine-taskbar", "profile");
const setupProfile = profileDir("engine-taskbar", "setup profile");
const root = join(dirname(profile), "test install");
const current = join(root, "current");
const log = join(dirname(profile), "ui.log");
const title = "jaal taskbar test";
const launcher = join(root, `${title}.exe`);
const fixture = `<package><metadata><id>jaal-browser</id><version>1.0.0</version><mainExe>jaal-launcher.exe</mainExe><title>${title}</title></metadata></package>`;
const identity = ["velopack.jaal-browser", `"${launcher}"`, title, `${launcher},0`];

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

async function readProperties(hwnd: string): Promise<string[]> {
  const child = Bun.spawn([
    "powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File",
    join(import.meta.dir, "taskbar-properties.ps1"), hwnd,
  ], { stdout: "pipe", stderr: "pipe" });
  const [out, err, code] = await Promise.all([child.stdout.text(), child.stderr.text(), child.exited]);
  assert.equal(code, 0, err);
  return JSON.parse(out);
}

// Windows can show a window a moment before the UI labels it.
async function labeled(hwnd: string): Promise<string[]> {
  const deadline = Date.now() + 5_000;
  let props = await readProperties(hwnd);
  while (JSON.stringify(props) !== JSON.stringify(identity) && Date.now() < deadline) {
    await Bun.sleep(250);
    props = await readProperties(hwnd);
  }
  return props;
}

function launch(userData: string, flags: string[], name: string) {
  const browser = Bun.spawn([join(current, "chrome.exe"), `--user-data-dir=${userData}`, ...flags], {
    env: { ...process.env, JAAL_UPDATE_URL: "", JAAL_UI_URL: "about:blank", JAAL_UI_SOUND: "off", JAAL_UI_LOG: log },
    stdout: "ignore", stderr: "ignore",
  });
  return { browser, foreground: watchForeground(browser.pid, name) };
}

async function stop({ browser, foreground }: ReturnType<typeof launch>) {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  foreground();
}

rmSync(log, { force: true });
const first = launch(profile, [...inBackground(), devToolsFlag(profile)], "taskbar identity");
let cdp: DevTools | undefined;
try {
  const win = await waitFor("the installed browser window", 30_000, () =>
    topLevel(first.browser.pid).find((window) => window.owner === "0" && window.className.startsWith("Chrome_WidgetWin")));
  const props = await labeled(win.hwnd);
  record("Windows taskbar relaunch properties name the root launcher for command and icon",
    JSON.stringify(props) === JSON.stringify(identity), JSON.stringify(props));

  const { ws, tab } = await waitFor("the blank tab over DevTools", 20_000, () => {
    try {
      const tab = (JSON.parse(devToolsHttp(profile, "/json/list")) as { url: string; id: string; type: string }[])
        .find((target) => target.type === "page" && target.url === "about:blank");
      const ws = JSON.parse(devToolsHttp(profile, "/json/version")).webSocketDebuggerUrl as string;
      return tab && ws ? { ws, tab: tab.id } : undefined;
    } catch {
      return undefined;
    }
  });
  cdp = await DevTools.connect(ws);
  const opener = await cdp.page(tab);
  await opener.evaluate("Boolean(window.open('about:blank', '_blank', 'popup,width=420,height=320'))", true);
  const popup = await waitFor("the popup window", 15_000, () =>
    topLevel(first.browser.pid).find((window) => window.taskbar && window.hwnd !== win.hwnd));
  const popupProps = await labeled(popup.hwnd);
  record("A popup Chromium opens groups under the same jaal taskbar button",
    JSON.stringify(popupProps) === JSON.stringify(identity), `${popup.className}: ${JSON.stringify(popupProps)}`);
} catch (error) {
  record("Windows taskbar identity of the browser and its popup", false, String(error));
} finally {
  cdp?.close();
  await stop(first);
}

// A taskbar pin made before alpha.3 opened a fresh profile, which shows setup.
const setup = launch(setupProfile, inBackground().filter((flag) => flag !== SKIP_SETUP), "taskbar setup identity");
try {
  const window = await waitFor("the setup window", 30_000, () => topLevel(setup.browser.pid).find((w) => w.taskbar));
  const props = await labeled(window.hwnd);
  record("First-run setup groups under the same jaal taskbar button",
    JSON.stringify(props) === JSON.stringify(identity), `${window.className}: ${JSON.stringify(props)}`);
} catch (error) {
  record("First-run setup groups under the same jaal taskbar button", false, String(error));
} finally {
  await stop(setup);
}
process.exit(finish());
