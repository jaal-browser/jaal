// Reproduce an old pin pointing to chrome.exe in a disposable Velopack install.
import assert from "node:assert/strict";
import { copyFileSync, linkSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import {
  devToolsFlag, devToolsHttp, finish, inBackground, OUT, profileDir, psCommand, record,
  stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { DevTools } from "./daily-devtools";
import { REPO } from "./lib";

const appData = profileDir("engine-taskbar", "local app data");
const profile = join(appData, "jaal", "User Data");
const lastUsed = "Profile 2";
const root = join(dirname(appData), "test install");
const current = join(root, "current");
const chrome = join(current, "chrome.exe");
const log = join(dirname(appData), "ui.log");
const title = "jaal taskbar test";
const launcher = join(root, `${title}.exe`);
const launcherBinary = join(process.env.JAAL_CARGO_RELEASE_DIR ?? join(REPO, "target", "release"), "jaal-launcher.exe");
const fixture = `<package><metadata><id>jaal-browser</id><version>1.0.0</version><mainExe>jaal-launcher.exe</mainExe><title>${title}</title></metadata></package>`;

function linkRuntime(from: string, to: string) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    // The source can be a real CI install. Keep fixture writes off its files.
    if (from === OUT && ["sq.version", "jaal-launcher.exe"].includes(entry.name)) continue;
    const source = join(from, entry.name);
    const dest = join(to, entry.name);
    if (entry.isDirectory()) linkRuntime(source, dest);
    else if (entry.isFile()) linkSync(source, dest);
  }
}
linkRuntime(OUT, current);
writeFileSync(join(root, "Update.exe"), "");
copyFileSync(launcherBinary, launcher);
copyFileSync(launcherBinary, join(current, "jaal-launcher.exe"));
writeFileSync(join(current, "sq.version"), fixture);
mkdirSync(join(profile, lastUsed), { recursive: true });
writeFileSync(join(profile, "Local State"), JSON.stringify({ profile: { last_used: lastUsed } }));

rmSync(log, { force: true });
const launch = Bun.spawn([chrome, ...inBackground(), devToolsFlag(profile)], {
  env: {
    ...process.env, LOCALAPPDATA: appData, JAAL_UPDATE_URL: "", JAAL_UI_URL: "chrome://version|about:blank",
    JAAL_UI_SOUND: "off", JAAL_UI_LOG: log,
  },
  stdout: "ignore", stderr: "ignore",
});
const foreground = watchForeground(launch.pid, "legacy taskbar launch");
const browserPids = () => psCommand(
  `Get-Process chrome -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq '${chrome.replaceAll("'", "''")}' } | Select-Object -ExpandProperty Id`,
).split(/\s+/).filter(Boolean).map(Number);
const chromeWindows = (pid: number) =>
  topLevel(pid).filter((window) => window.className.startsWith("Chrome_WidgetWin"));
let browserForeground: (() => void) | undefined;
let cdp: DevTools | undefined;

async function assertIdentity(hwnd: string, kind: string) {
  const child = Bun.spawn([
    "powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File",
    join(import.meta.dir, "taskbar-properties.ps1"), hwnd,
  ], { stdout: "pipe", stderr: "pipe" });
  const [out, err, code] = await Promise.all([child.stdout.text(), child.stderr.text(), child.exited]);
  assert.equal(code, 0, err);
  assert.deepEqual(JSON.parse(out), ["velopack.jaal-browser", `"${launcher}"`, title, `${launcher},0`]);
  record(`${kind} uses the same jaal taskbar identity`, true, launcher);
}

try {
  await waitFor("chrome.exe from the old pin to hand off to the launcher", 10_000, () => launch.exitCode !== null);
  assert.equal(launch.exitCode, 0);
  const { pid, hwnd } = await waitFor("the relaunched browser window", 30_000, () => {
    for (const pid of browserPids()) {
      const window = chromeWindows(pid).find((candidate) => candidate.taskbar);
      if (window) return { pid, hwnd: window.hwnd };
    }
  });
  browserForeground = watchForeground(pid, "relaunched taskbar window");
  await assertIdentity(hwnd, "Normal window");

  const { ws, version, blank } = await waitFor("startup tabs in the installed profile", 20_000, () => {
    try {
      const tabs = JSON.parse(devToolsHttp(profile, "/json/list")) as { url: string; id: string }[];
      const version = tabs.find((tab) => tab.url === "chrome://version/");
      const blank = tabs.find((tab) => tab.url === "about:blank");
      const ws = JSON.parse(devToolsHttp(profile, "/json/version")).webSocketDebuggerUrl as string;
      if (version && blank && ws) return { ws, version: version.id, blank: blank.id };
    } catch {
      return undefined;
    }
  });
  cdp = await DevTools.connect(ws);
  const versionPage = await cdp.page(version);
  const profilePath = await versionPage.evaluate<string>(`new Promise(resolve => {
    const timer = setInterval(() => {
      const path = document.getElementById('profile_path')?.textContent.trim();
      if (path) {
        clearInterval(timer);
        resolve(path);
      }
    }, 50);
  })`);
  assert.equal(profilePath, join(profile, lastUsed));
  record("Old taskbar pin opens the last-used installed profile", true, profilePath);

  const opener = await cdp.page(blank);
  assert.equal(await opener.evaluate("Boolean(window.open('about:blank', '_blank', 'popup,width=420,height=320'))", true), true);
  const popup = await waitFor("the Chromium popup", 15_000, () => chromeWindows(pid).find((window) => window.hwnd !== hwnd));
  await assertIdentity(popup.hwnd, "Popup window");
} catch (error) {
  record("Windows taskbar launch", false, String(error));
} finally {
  cdp?.close();
  if (launch.exitCode === null) stopTree(launch.pid);
  await launch.exited;
  for (const pid of browserPids()) stopTree(pid);
  browserForeground?.();
  foreground();
}
process.exit(finish());
