// Packs and installs two real browser versions into a disposable root. This
// check opens a foreground window because --jaal-background disables updates.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { freemem } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { OUT, children, height, ps, psCommand, readLog, stopTree, topLevel, waitFor, width } from "./accept";
import { REPO, run } from "./lib";
import { packWindowsUpdate } from "./pack-update";

if (process.platform !== "win32") throw new Error("acceptance-update.ts requires Windows");
if (!process.env.JAAL_ENGINE_OUT) throw new Error("Set JAAL_ENGINE_OUT to this worktree's engine mirror");
const parent = join(REPO, "target", "profiles");
mkdirSync(parent, { recursive: true });
const evidence = mkdtempSync(join(parent, "engine-update-"));
const work = join(evidence, "work");
const feed = join(work, "feed");
const install = join(work, "install");
const profile = join(work, "install.profile");
process.env.VELOPACK_TEMP = join(work, "velopack-temp");
delete process.env.VELOPACK_INSTALLDIR;
delete process.env.VELOPACK_DEBUG;
const appId = `jaal-update-test-${randomBytes(5).toString("hex")}`;
const updater = join(install, "Update.exe");
const chrome = join(install, "current", "chrome.exe");
const launcher = join(install, `${appId}.exe`);
const versionFile = join(install, "current", "sq.version");
const marker = join(profile, "Default", "jaal-setup-done");
const log = join(evidence, "ui.log");
const a = "0.1.0-alpha.1";
const b = "0.1.0-alpha.2";
const winPath = (value: string) => `'${value.replaceAll("'", "''")}'`;
const pids = () => psCommand(
  `Get-Process chrome -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq ${winPath(chrome)} } | Select-Object -ExpandProperty Id`,
).split(/\s+/).filter(Boolean).map(Number);
const capabilities = ["HKCU", "Software", "Clients", "StartMenuInternet", appId, "Capabilities"].join("\\");
const registeredApps = "HKCU\\Software\\RegisteredApplications";
// A test install puts its bin folder on this stand-in Path, never the real one.
const environment = `HKCU\\Software\\${appId}\\Environment`;
const bin = join(work, "install.bin");
const testKeys = [
  `HKCU\\Software\\Clients\\StartMenuInternet\\${appId}`,
  `HKCU\\Software\\Classes\\${appId}HTML`,
  `HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${appId}`,
];
const shortcutPaths = ["Desktop", "Programs"].map((kind) => join(
  psCommand(`[Environment]::GetFolderPath("${kind}")`), `${appId}.lnk`,
));
const query = (key: string, name: string) =>
  run(["reg", "query", key, "/v", name], REPO, { allowFail: true });

function installedVersion() {
  try {
    return readFileSync(versionFile, "utf8").match(/<version>([^<]+)<\/version>/)?.[1];
  } catch (error) {
    // Velopack swaps the current folder while the restart check waits.
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
  }
}

function assertRegistration() {
  assert.ok(existsSync(launcher), "missing launcher in the install root");
  assert.match(query(registeredApps, appId).out, /StartMenuInternet/);
  for (const [key, value] of [
    ["URLAssociations", "http"], ["URLAssociations", "https"], ["FileAssociations", ".html"], ["FileAssociations", ".pdf"],
  ]) {
    assert.match(query(`${capabilities}\\${key}`, value).out, new RegExp(`${appId}HTML`));
  }
  const handler = run(["reg", "query", `HKCU\\Software\\Classes\\${appId}HTML\\shell\\open\\command`, "/ve"], REPO).out;
  assert.ok(handler.includes(`"${launcher}" -- "%1"`), handler);
  for (const shortcut of shortcutPaths) assert.ok(existsSync(shortcut), `missing ${shortcut}`);
  assert.ok(existsSync(join(bin, "jaal.exe")), "missing the jaal command in bin");
  assert.ok(query(environment, "Path").out.includes(bin), "bin is not on the test install's Path");
}

async function waitForMemory() {
  const enough = () => freemem() >= 3 * 1024 ** 3;
  if (enough()) return;
  console.log("Waiting for 3 GB of available RAM before launching the test browser");
  await waitFor("3 GB of available RAM", 300_000, enough);
}

const release = resolve(process.env.JAAL_CARGO_RELEASE_DIR ?? join(REPO, "target", "release"));
const pack = (version: string) => packWindowsUpdate({
  engine: OUT, ui: join(OUT, "jaal_ui.dll"), launcher: join(release, "jaal-launcher.exe"),
  cli: join(release, "jaal.exe"), dest: feed, test: { appId, version },
});

console.log(`Update acceptance evidence: ${evidence}`);
let attemptedInstall = false;
try {
  pack(a);
  const setup = readdirSync(feed).find((file) => file.endsWith("Setup.exe"));
  assert.ok(setup, "vpk did not generate Setup.exe");
  attemptedInstall = true;
  run([join(feed, setup), "--silent", "--installto", install, "--log", join(evidence, "setup.log")], REPO);
  assert.equal(installedVersion(), a);
  assertRegistration();
  console.log("PASS Setup installs version A and registers only the test browser and shortcuts");

  pack(b);
  const index = JSON.parse(readFileSync(join(feed, "releases.alpha.json"), "utf8"));
  const full = index.Assets.find((asset: { Version: string; Type: string }) => asset.Version === b && asset.Type === "Full");
  assert.ok(full, "version B has no full package");
  assert.ok(index.Assets.some((asset: { Version: string; Type: string }) => asset.Version === b && asset.Type === "Delta"));
  // The updater can apply B only if it reconstructs it from A and the delta.
  renameSync(join(feed, full.FileName), join(work, full.FileName));
  console.log("PASS Pack produces a delta from version A to version B");

  mkdirSync(join(profile, "Default"), { recursive: true });
  writeFileSync(marker, "acceptance profile\n");
  const page = join(work, "tab-kept-through-update.html");
  writeFileSync(page, "<title>Tab kept through update</title>");
  const url = pathToFileURL(page).href;

  await waitForMemory();
  const started = Bun.spawn([
    launcher, "--mute-audio", "--enable-logging",
    `--log-file=${join(evidence, "chromium.log")}`, "--", page,
  ], {
    env: {
      ...process.env,
      JAAL_UPDATE_URL: feed,
      JAAL_UI_LOG: log,
      JAAL_UI_URL: "",
      JAAL_UI_SOUND: "off",
    },
    stdout: "ignore",
    stderr: "ignore",
  });
  assert.equal(await started.exited, 0, "launcher failed");

  const browser = await waitFor("version A's window", 45_000, () => {
    for (const pid of pids()) {
      const win = topLevel(pid).find((window) => window.className.startsWith("Chrome_WidgetWin") && window.owner === "0");
      if (win) return { pid, win };
    }
  });
  await waitFor("the original tab", 20_000, () => readLog(log).includes(url));
  await waitFor("the staged version B", 180_000, () => readLog(log).includes(`update: ready ${b}`));
  assert.equal(installedVersion(), a, "staging changed the running version");
  console.log("PASS Version A finds and stages B from the delta-only feed");

  await waitForMemory();
  if (ps("state", browser.win.hwnd) === "minimized") ps("show", browser.win.hwnd, "restore");
  const sidebar = await waitFor("the rendered sidebar", 10_000, () =>
    children(browser.win.hwnd).find((child) =>
      child.visible && child.className === "Zed::Window" && height(child.rect) > 100 && width(child.rect) > 100));
  ps("print", sidebar.hwnd, join(evidence, "restart-to-update.png"));

  const before = readLog(log).length;
  const scale = width(sidebar.rect) / 256;
  // The update row is above the 42 DIP space switcher and is 30 DIP tall.
  ps("postclick", sidebar.hwnd, Math.round(65 * scale), height(sidebar.rect) - Math.round(57 * scale));
  await waitFor("version B and the restored tab", 120_000, () =>
    installedVersion() === b && readLog(log).slice(before).includes("ui: session restored") &&
    readLog(log).slice(before).includes(url));
  assert.ok(!pids().includes(browser.pid), "version A's browser process stayed running");
  assert.equal(readFileSync(marker, "utf8"), "acceptance profile\n");
  assertRegistration();
  console.log("PASS Restart applies B and restores the original tab from the same profile");

  for (const pid of pids()) {
    const win = topLevel(pid).find((window) => window.className.startsWith("Chrome_WidgetWin") && window.owner === "0");
    if (win) ps("close", win.hwnd);
  }
  await waitFor("the restarted browser to close", 30_000, () => pids().length === 0);
  run([updater, "--silent", "uninstall"], REPO);
  await waitFor("the test package to uninstall", 30_000, () => !existsSync(chrome) && !existsSync(updater));
  assert.ok(!query(registeredApps, appId).ok, "registered application remains after uninstall");
  for (const key of testKeys) {
    assert.ok(!run(["reg", "query", key], REPO, { allowFail: true }).ok, `${key} remains after uninstall`);
  }
  assert.ok(shortcutPaths.every((path) => !existsSync(path)), "shortcut remains after uninstall");
  assert.ok(!query(environment, "Path").out.includes(bin), "bin stays on the Path after uninstall");
  assert.ok(!existsSync(bin), "the jaal command stays after uninstall");
  assert.equal(readFileSync(marker, "utf8"), "acceptance profile\n");
  attemptedInstall = false;
  console.log("PASS Uninstall removes the test app, registration, and shortcuts and keeps the profile");
} finally {
  for (const pid of pids()) stopTree(pid);
  if (attemptedInstall) {
    if (existsSync(updater)) run([updater, "--silent", "uninstall"], REPO, { allowFail: true });
    // Clean up just the generated test identity if a hook failed.
    run(["reg", "delete", registeredApps, "/v", appId, "/f"], REPO, { allowFail: true });
    for (const key of testKeys) run(["reg", "delete", key, "/f"], REPO, { allowFail: true });
    for (const shortcut of shortcutPaths) rmSync(shortcut, { force: true });
  }
  run(["reg", "delete", `HKCU\\Software\\${appId}`, "/f"], REPO, { allowFail: true });
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 250 });
  if (process.env.LOCALAPPDATA) {
    const updaterLog = join(process.env.LOCALAPPDATA, "velopack", `velopack_${appId}.log`);
    if (existsSync(updaterLog)) {
      writeFileSync(join(evidence, "velopack.log"), readFileSync(updaterLog));
      rmSync(updaterLog);
    }
  }
}
