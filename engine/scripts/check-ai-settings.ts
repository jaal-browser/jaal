// Settings → AI with the recorded providers: Codex signed in, Claude signed
// out. Signs Claude in, makes it the default, picks its model and turns AI
// off, reading each result back from jaal-ai.json. Saves light and dark
// captures of the section, the open model menu and AI off.
import { existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground,
  profileDir, ps, readLog, record, sharedOverlayRequested, sharedRegion, sleep, stopTree,
  topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const profile = profileDir("engine-ai-settings", "check");
const artifacts = join(profile, "..");
const log = join(artifacts, "check-ui.log");
const screenshots = join(artifacts, "ai-settings-screens");
const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(artifacts, "jaal-ai.exe");
const appSettings = join(profile, "jaal-ai.json");
const shared = sharedOverlayRequested();
mkdirSync(screenshots, { recursive: true });
rmSync(log, { force: true });

const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () => new Response("<!doctype html><title>AI settings check</title>", {
    headers: { "content-type": "text/html" },
  }),
});
const startPage = `http://127.0.0.1:${fixture.port}/ai-settings-check`;
let stopForeground: (() => void) | undefined;

type Target = { url: string; type: string; webSocketDebuggerUrl: string };
const tabs = (): Target[] => {
  try {
    return (JSON.parse(devToolsHttp(profile, "/json")) as Target[]).filter((target) => target.type === "page");
  } catch {
    return [];
  }
};

/** Ctrl+<key> through the page, as a user presses it. */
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

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: {
    ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
    JAAL_UI_URL: startPage, JAAL_UI_THEME: "light", JAAL_UI_LOG: log,
  },
  stdout: "ignore", stderr: "ignore",
});

const current = () => readLog(log);
const marker = (prefix: string, after = 0, timeout = 8_000) =>
  waitFor(prefix, timeout, () => current().slice(after).split(/\r?\n/).findLast((line) => line.startsWith(prefix)));
const traced = (target: string, after = 0, timeout = 8_000) => marker(`ui: settings target ${target} `, after, timeout);
const ai = () => JSON.parse(readFileSync(appSettings, "utf8"));

try {
  if (!process.env.JAAL_AI_EXECUTABLE) {
    const build = Bun.spawn([process.execPath, "run", "build:ai", sidecar], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  stopForeground = watchForeground(browser.pid, "AI settings");
  const page = await waitFor("the fixture tab", 30_000, () => tabs().find((target) => target.url === startPage));
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((window) => window.owner === "0"));
  await waitFor("the sidebar", 10_000, () => shared ? sharedRegion(main.hwnd, log, "sidebar")
    : children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window"));
  const baseline = children(main.hwnd).map((window) => window.hwnd);
  const view = () => shared ? sharedRegion(main.hwnd, log, "settings")
    : children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window" && !baseline.includes(window.hwnd));

  const click = async (target: string, after = 0) => {
    const settings = await waitFor("the settings view", 8_000, view);
    const [left, top, right, bottom] = ps("client", settings.hwnd).trim().split(/\s+/).map(Number);
    const { x, y } = await waitFor(target, 8_000, () => {
      const line = current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(`ui: settings target ${target} `));
      if (!line) return;
      const [x0, y0, x1, y1] = line.split(" ").slice(-4).map(Number);
      const x = Math.floor((x0 + x1) / 2);
      const y = Math.floor((y0 + y1) / 2);
      if (x0 < x1 && y0 < y1 && x >= 0 && x < right - left && y >= 0 && y < bottom - top) return { x, y };
    });
    ps("postclick", settings.hwnd, x, y);
  };
  const capture = async (name: string) => {
    await sleep(250);
    const file = join(screenshots, `${name}.png`);
    ps("print", main.hwnd, file);
    return file;
  };
  const openSection = async (section: string, theme: string) => {
    const before = current().length;
    await click(`section-${section}`);
    await traced(`layout-${section}-${theme}`, before);
  };
  const setTheme = async (theme: "light" | "dark") => {
    await openSection("Appearance", theme === "dark" ? "light" : "dark");
    const before = current().length;
    await click(`option-Theme-${theme}`);
    await traced(`layout-Appearance-${theme}`, before);
    await openSection("Ai", theme);
  };
  const shoot = async (theme: string) => {
    await capture(`${theme}-ai`);
    const before = current().length;
    await click("select-DefaultModel");
    await traced("option-DefaultModel-codex-gpt-6-luna", before);
    await capture(`${theme}-model-menu`);
    const closing = current().length;
    await click("select-DefaultModel");
    await sleep(200);
    if (current().slice(closing).includes("ui: settings target option-DefaultModel-")) {
      throw new Error("the model menu did not close");
    }
  };

  const opened = current().length;
  await shortcut(page, 0xbc);
  await marker("ui: settings opened", opened);
  await openSection("Ai", "light");
  await marker("ui: AI providers checked", opened, 20_000);
  const checked = current().length;
  await traced("ai-provider-codex-signedIn-default", checked);
  await traced("ai-provider-claude-signedOut-other", checked);
  record("ai settings: Codex shows signed in and default, Claude signed out", true, "from the recorded providers");

  await shoot("light");
  await setTheme("dark");
  await shoot("dark");

  let before = current().length;
  await click("ai-signin-claude");
  await marker("ui: AI provider sign-in finished", before, 20_000);
  await marker("ui: AI providers checked", before, 20_000);
  await traced("ai-provider-claude-signedIn-other", before);
  before = current().length;
  await click("ai-default-claude");
  await marker("ui: settings changed Claude", before);
  await traced("ai-provider-claude-signedIn-default", before);
  await traced("ai-provider-codex-signedIn-other", before);
  record("ai settings: Make default switches the default provider", ai().provider === "claude",
    `jaal-ai.json provider is ${ai().provider}`);

  before = current().length;
  await click("select-DefaultModel");
  await click("option-DefaultModel-claude-haiku", before);
  await marker("ui: settings changed DefaultModel", before);
  record("ai settings: the model menu saves the provider's model", ai().models?.claude === "haiku",
    `jaal-ai.json models: ${JSON.stringify(ai().models)}`);

  before = current().length;
  await click("ai-master-true");
  await marker("ui: settings changed AiEnabled", before);
  await traced("ai-off", before);
  await capture("dark-ai-off");
  await setTheme("light");
  await traced("ai-off");
  await capture("light-ai-off");
  record("ai settings: AI off is saved app-wide", ai().enabled === false, `jaal-ai.json enabled is ${ai().enabled}`);
  console.log(`AI settings screenshots: ${screenshots}`);

  const settings = await waitFor("the settings view", 8_000, view);
  before = current().length;
  ps("postkey", settings.hwnd, "esc");
  await marker("ui: settings closed", before);
  ps("close", main.hwnd);
  await waitFor("the window to close", 15_000, () => !topLevel(browser.pid).some((window) => window.hwnd === main.hwnd));
  await closeDevToolsBrowser(profile);
} catch (error) {
  record("ai settings", false, String(error instanceof Error ? error.message : error));
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  stopForeground?.();
  fixture.stop(true);
  if (!existsSync(appSettings)) console.log("jaal-ai.json was not written");
}
process.exit(finish());
