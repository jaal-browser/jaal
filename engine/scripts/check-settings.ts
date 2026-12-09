// Drives Settings over the page using the same input paths as the Library
// and composer checks. Keeps a fresh profile and light/dark captures.
import { mkdirSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish,
  inBackground, profileDir, ps, readLog, record, sharedOverlayRequested,
  sharedOverlay, sharedRegion, sleep, topLevel, stopTree, waitFor, watchForeground,
} from "./accept";

const profile = profileDir("engine-settings", "check");
const log = join(profile, "..", "check-ui.log");
const screenshots = join(profile, "..", "settings-screens");
rmSync(log, { force: true });
mkdirSync(screenshots, { recursive: true });

const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () => new Response("<!doctype html><title>Settings check</title>", {
    headers: { "content-type": "text/html" },
  }),
});
const origin = `http://127.0.0.1:${fixture.port}`;
const startPage = `${origin}/settings-check`;
const shared = sharedOverlayRequested();
const sections = ["General", "Appearance", "Tabs", "Cleanup", "Search", "Privacy", "Passwords", "Extensions", "Ai", "Updates", "About"];
const watchers: (() => void)[] = [];

function start() {
  rmSync(log, { force: true });
  const browser = Bun.spawn([
    EXE, `--user-data-dir=${profile}`, devToolsFlag(profile),
    ...inBackground(),
  ], {
    env: { ...process.env, JAAL_UI_URL: startPage, JAAL_UI_THEME: "light", JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  watchers.push(watchForeground(browser.pid, "settings"));
  return browser;
}

type Target = { url: string; type: string; webSocketDebuggerUrl: string };
function tabs(): Target[] {
  try {
    return (JSON.parse(devToolsHttp(profile, "/json")) as Target[]).filter((target) => target.type === "page");
  } catch {
    return [];
  }
}

async function shortcut(page: Target, code: number) {
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  try {
    await new Promise<void>((resolve, reject) => {
      socket.onopen = () => resolve();
      socket.onerror = () => reject(new Error("Could not connect to the fixture tab"));
    });
    const commands = [
      { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } },
      ...["rawKeyDown", "keyUp"].map((type) => ({
        method: "Input.dispatchKeyEvent",
        params: { type, windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers: 2 },
      })),
    ];
    for (const [index, command] of commands.entries()) {
      const id = index + 1;
      await new Promise<void>((resolve, reject) => {
        socket.onmessage = ({ data }) => {
          const reply = JSON.parse(String(data));
          if (reply.id !== id) return;
          if (reply.error) reject(new Error(reply.error.message));
          else resolve();
        };
        socket.send(JSON.stringify({ id, ...command }));
      });
    }
  } finally {
    socket.close();
  }
}

async function setup(browser: ReturnType<typeof start>) {
  const page = await waitFor("the fixture tab", 30_000, () => tabs().find((target) => target.url === startPage));
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((window) => window.owner === "0"));
  await waitFor("the sidebar", 10_000, () => shared ? sharedOverlay(main.hwnd) :
    children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window"));
  const baseline = children(main.hwnd).map((window) => window.hwnd);
  const attached = () => children(main.hwnd).find((window) => window.visible &&
    window.className === "Zed::Window" && !baseline.includes(window.hwnd));
  const view = (name: string) => shared ? sharedRegion(main.hwnd, log, name) : attached();
  const opened = (name: string) => waitFor(`the ${name} view`, 8_000, () => view(name));
  const current = () => readLog(log);
  const marker = (prefix: string, after: number) =>
    waitFor(prefix, 7_000, () => current().slice(after).split(/\r?\n/).findLast((line) => line.startsWith(prefix)));
  const layout = (section: string, theme: string, after = 0) =>
    marker(`ui: settings target layout-${section}-${theme} `, after);
  const click = async (target: string, after = 0) => {
    const settings = await opened("settings");
    const [left, top, right, bottom] = ps("client", settings.hwnd).trim().split(/\s+/).map(Number);
    const prefix = `ui: settings target ${target} `;
    // GPUI can log preliminary positions before the HWND is attached and also
    // while the search text is still changing. Click the latest visible frame.
    const { x, y } = await waitFor(prefix, 7_000, () => {
      const line = current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(prefix));
      if (!line) return;
      const [x0, y0, x1, y1] = line.split(" ").slice(-4).map(Number);
      const x = Math.floor((x0 + x1) / 2);
      const y = Math.floor((y0 + y1) / 2);
      if (x0 < x1 && y0 < y1 && x >= 0 && x < right - left && y >= 0 && y < bottom - top) {
        return { x, y };
      }
    });
    ps("postclick", settings.hwnd, x, y);
  };
  const settings = async () => {
    const before = current().length;
    await shortcut(page, 0xbc);
    await marker("ui: settings opened", before);
    return opened("settings");
  };
  async function capture(section: string, theme: string) {
    const file = join(screenshots, `${theme}-${section.toLowerCase()}.png`);
    await sleep(150);
    ps("print", main.hwnd, file);
    return file;
  }
  async function captureSections(theme: string) {
    for (const section of sections) {
      const before = current().length;
      await click(`section-${section}`);
      await layout(section, theme, before);
      await capture(section, theme);
    }
  }
  // Short choices are segmented controls with every option showing; longer
  // ones open a list from their select button first.
  async function select(setting: string, item: string, segmented = false) {
    const before = current().length;
    if (!segmented) await click(`select-${setting}`);
    await click(`option-${setting}-${item}`, segmented ? 0 : before);
    await marker(`ui: settings changed ${setting}`, before);
  }
  async function composer(text: string) {
    const before = current().length;
    await shortcut(page, 0x54);
    await marker("ui: command bar opened", before);
    const bar = await opened("command-bar");
    ps("postchars", bar.hwnd, text);
    ps("postkey", bar.hwnd, "enter");
    await marker("ui: command bar closed", before);
  }
  async function searchAutoplay() {
    const before = current().length;
    const settingsView = await opened("settings");
    ps("postchars", settingsView.hwnd, "autoplay");
    await marker("ui: settings target results-Autoplay ", before);
    return before;
  }
  return { main, opened, current, marker, layout, click, settings, capture, captureSections, select, composer, searchAutoplay };
}

function brightness(file: string, x: number, y: number) {
  return ps("pngpixel", file, x, y).trim().split(/\s+/).reduce((sum, channel) => sum + Number(channel), 0) / 3;
}

let browser = start();
try {
  const first = await setup(browser);
  const settings = await first.settings();
  const search = await first.searchAutoplay();
  const original = await first.marker("ui: settings target autoplay-", search);
  const wasOn = original.startsWith("ui: settings target autoplay-true ");
  await first.capture("autoplay-filter", "light");
  const beforeToggle = first.current().length;
  await first.click(`autoplay-${wasOn}`, search);
  await first.marker(`ui: settings target autoplay-${!wasOn} `, beforeToggle);
  record("settings: Ctrl+, opens Settings and search finds Block autoplay", tabs().length === 1, "one fixture tab");
  await first.captureSections("light");
  const beforeAppearance = first.current().length;
  await first.click("section-Appearance");
  await first.layout("Appearance", "light", beforeAppearance);
  const light = await first.capture("Appearance", "light");
  const beforeTheme = first.current().length;
  await first.select("Theme", "dark", true);
  await first.layout("Appearance", "dark", beforeTheme);
  const dark = await first.capture("Appearance", "dark");
  const x = settings.rect.left - first.main.rect.left + 12;
  const y = settings.rect.top - first.main.rect.top + 60;
  record("settings: changing the theme repaints the page", brightness(light, x, y) > 170 &&
    brightness(dark, x, y) < 90, "light and dark pixels from the browser captures");
  await first.captureSections("dark");

  await first.click("section-Cleanup");
  await first.layout("Cleanup", "dark");
  const beforePreview = first.current().length;
  await first.click("cleanup-show-first-false");
  await first.marker("ui: settings target cleanup-show-first-true ", beforePreview);
  await first.select("CleanupAuto", "tabs", true);
  await first.click("section-Search");
  await first.select("DefaultSearch", "google");
  await first.select("DefaultSearch", "duckduckgo");
  ps("postkey", settings.hwnd, "esc");
  await first.marker("ui: settings closed", beforeTheme);
  const goesToDuckDuckGo = () => tabs().some(({ url }) => {
    const target = new URL(url || "about:blank");
    return target.hostname === "duckduckgo.com" && target.searchParams.get("q") === "orchid garden";
  });
  await first.composer("orchid garden");
  await waitFor("the search at the selected engine", 12_000, goesToDuckDuckGo);
  record("settings: the composer uses the selected search engine", true, "the new tab reached the DuckDuckGo search URL");

  ps("close", first.main.hwnd);
  await waitFor("the window to close", 15_000, () => !topLevel(browser.pid).some((window) => window.hwnd === first.main.hwnd));
  await closeDevToolsBrowser(profile);
  const exited = await Promise.race([browser.exited.then(() => true), sleep(15_000).then(() => false)]);
  if (!exited) throw new Error("the first browser did not quit cleanly");

  browser = start();
  const second = await setup(browser);
  await second.composer("jaal://settings");
  await second.layout("General", "dark");
  const persistedSearch = await second.searchAutoplay();
  await second.marker(`ui: settings target autoplay-${!wasOn} `, persistedSearch);
  await second.click("section-Cleanup");
  await second.marker("ui: settings target cleanup-show-first-true ", persistedSearch);
  const cleanup = JSON.parse(readFileSync(join(profile, "Default", "tab-cleanup.json"), "utf8")) as { schedule: string };
  record("settings: Clean up preview and schedule persist", cleanup.schedule === "threshold",
    `preview is on after restart, saved schedule is ${cleanup.schedule}`);
  const restarted = await second.opened("settings");
  ps("postkey", restarted.hwnd, "esc");
  await second.marker("ui: settings closed", persistedSearch);
  await second.composer("orchid garden");
  await waitFor("the search engine after restart", 12_000, goesToDuckDuckGo);
  record("settings: theme, autoplay and search engine persist", true, "read back through Settings and the composer after restart");
  console.log(`Settings screenshots: ${screenshots}`);
} catch (error) {
  record("settings", false, String(error instanceof Error ? error.message : error));
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  fixture.stop(true);
  for (const watch of watchers) watch();
}
process.exit(finish());
