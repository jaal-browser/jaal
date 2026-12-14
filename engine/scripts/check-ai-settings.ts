// Settings › AI with the recorded providers: Codex signed in, Claude signed
// out. Signs Claude in, makes it the default, picks its model, turns Clean
// up's AI off, gives the space its own model in the space editor and turns
// AI off, reading each result back from the settings files. Saves light and
// dark captures of the section, its lower lists, the open model menu, the
// space editor's model list and AI off.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, barWindowWidth, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground,
  profileDir, ps, readLog, record, sharedOverlayRequested, sharedRegion, sleep, stopTree,
  topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const profile = profileDir("engine-ai-settings", "check");
const artifacts = join(profile, "..");
const log = join(artifacts, "check-ui.log");
const screenshots = join(artifacts, "ai-settings-screens");
const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(artifacts, "jaal-ai.exe");
const appSettings = join(profile, "jaal-ai", "settings.json");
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
    JAAL_UI_URL: startPage, JAAL_UI_THEME: "light", JAAL_UI_LOG: log, JAAL_UI_CHECK_AI_SETTINGS: "1",
  },
  stdout: "ignore", stderr: "ignore",
});

const current = () => readLog(log);
const marker = (prefix: string, after = 0, timeout = 8_000) =>
  waitFor(prefix, timeout, () => current().slice(after).split(/\r?\n/).findLast((line) => line.startsWith(prefix)));
const traced = (target: string, after = 0, timeout = 8_000) => marker(`ui: settings target ${target} `, after, timeout);
const ai = () => JSON.parse(readFileSync(appSettings, "utf8"));
/** The profile's own settings, where each space's model is kept. */
const profileSettings = () => {
  for (const folder of readdirSync(profile)) {
    const file = join(profile, folder, "jaal-settings.json");
    if (existsSync(file)) return JSON.parse(readFileSync(file, "utf8"));
  }
  return {};
};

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
  /** Turns the wheel over the settings view, without moving the pointer. */
  const scroll = async (direction: "up" | "down", notches: number) => {
    const settings = await waitFor("the settings view", 8_000, view);
    const [left, top, right, bottom] = ps("client", settings.hwnd).trim().split(/\s+/).map(Number);
    ps("postwheel", settings.hwnd, Math.floor((right - left) * 0.6), Math.floor((bottom - top) / 2), notches, direction);
    await sleep(300);
  };
  /** Scrolls down a notch at a time until the target is drawn inside the view. */
  const reveal = async (target: string) => {
    const settings = await waitFor("the settings view", 8_000, view);
    const [left, top, right, bottom] = ps("client", settings.hwnd).trim().split(/\s+/).map(Number);
    const prefix = `ui: settings target ${target} `;
    const latest = (after: number) => current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(prefix));
    // A busy machine repaints late, so each turn waits for the repaint its
    // wheel caused rather than a fixed time.
    let line = latest(0);
    for (let turn = 0; turn < 20; turn++) {
      const [, y0, , y1] = (line ?? "").split(" ").slice(-4).map(Number);
      if (line && y0 >= 0 && y1 <= bottom - top) return;
      const after = current().length;
      ps("postwheel", settings.hwnd, Math.floor((right - left) * 0.6), Math.floor((bottom - top) / 2), 1, "down");
      line = await waitFor(`${target} to repaint`, 4_000, () => latest(after));
    }
    throw new Error(`${target} never scrolled into view`);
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
  const askWithBrowserSwitch = async (enabled: boolean) => {
    const target = `ai-feature-AiBrowser-${!enabled}`;
    await reveal(target);
    const changed = current().length;
    await click(target);
    await traced(`ai-feature-AiBrowser-${enabled}`, changed);
    const settings = await waitFor("the settings view", 8_000, view);
    ps("postkey", settings.hwnd, "esc");
    await marker("ui: settings closed", changed);
    const beforeAsk = current().length;
    await shortcut(page, 0x4a);
    await marker("ui: command bar opened (Ask)", beforeAsk);
    const scale = Number((await waitFor("browser scale", 8_000, () => current().match(/scale: ([\d.]+)/)))[1]);
    const bar = await waitFor("the command bar", 8_000, () => shared
      ? sharedRegion(main.hwnd, log, "command-bar")
      : children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window"
        && Math.abs(window.rect.right - window.rect.left - barWindowWidth(log, scale)) < 4));
    const prompt = "What is on this page?";
    ps("postchars", bar.hwnd, prompt);
    await marker(`ui: composer Ask, bytes=${Buffer.byteLength(prompt)}, attached=`, beforeAsk);
    ps("postkey", bar.hwnd, "enter");
    const request = await marker("ui: Ask browser tools ", beforeAsk);
    record(`ai settings: the next Ask honors Browser use ${enabled ? "on" : "off"}`,
      request.trimEnd() === `ui: Ask browser tools ${enabled}`, request);
    const reopening = current().length;
    await shortcut(page, 0xbc);
    await marker("ui: settings opened", reopening);
    await openSection("Ai", "dark");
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
    const lists = current().length;
    await scroll("down", 15);
    await traced("ai-empty-AiSites", lists);
    await capture(`${theme}-ai-lists`);
    await scroll("up", 15);
    // A short window, like the Depot runner's, draws the model row below the fold.
    await reveal("select-DefaultModel");
    const before = current().length;
    await click("select-DefaultModel");
    await traced("picker-model-codex-gpt-6-luna", before);
    await capture(`${theme}-model-menu`);
    const closing = current().length;
    await click("select-DefaultModel");
    await sleep(200);
    if (current().slice(closing).includes("ui: settings target picker-model-")) {
      throw new Error("the model picker did not close");
    }
  };

  const opened = current().length;
  await shortcut(page, 0xbc);
  await marker("ui: settings opened", opened);
  await openSection("Ai", "light");
  await marker("ui: AI providers checked", opened, 20_000);
  // The rows repaint as soon as the check lands, often before the wait
  // above returns, so read on from the check's own line.
  const checked = current().lastIndexOf("ui: AI providers checked");
  await traced("ai-provider-codex-signedIn-default", checked);
  await traced("ai-provider-claude-signedOut-other", checked);
  record("ai settings: Codex shows signed in and default, Claude signed out", true, "from the recorded providers");
  const empty = current().length;
  await scroll("down", 15);
  await traced("ai-link-Tools", empty);
  await traced("ai-link-Skills", empty);
  await traced("ai-empty-AiSites", empty);
  const agents = current().length;
  await click("ai-link-Agents", empty);
  await traced("ai-empty-AiAgents", agents);
  await click("ai-link-Agents", agents);
  await scroll("up", 15);
  record("ai settings: Tools and Skills link to their pages; Connected agents and Never for agents show finished empty lists", true, "");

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
    `settings.json provider is ${ai().provider}`);

  await reveal("select-DefaultModel");
  before = current().length;
  await click("select-DefaultModel");
  await click("picker-model-claude-haiku", before);
  await marker("ui: settings changed DefaultModel", before);
  record("ai settings: the model picker saves the provider's model", ai().models?.claude === "haiku",
    `settings.json models: ${JSON.stringify(ai().models)}`);
  record("ai settings: a thread's model pick becomes the default unless turned off", ai().useLastPick === true,
    `settings.json useLastPick is ${ai().useLastPick}`);
  // The picker stays open after a pick, over the rows under it and, in a
  // short window, over its own button. A click outside it closes it.
  const closing = current().length;
  await click("section-Ai", before);
  await marker("ui: settings section Ai", closing);
  // The picker's lines follow the button's in each frame, and an idle page
  // draws no more frames, so the latest one is read.
  await waitFor("the picker to close", 8_000, () => {
    const frames = current().slice(closing).split("ui: settings target select-DefaultModel ");
    return frames.length > 1 && !frames[frames.length - 1]!.includes("ui: settings target picker-model-");
  });
  await reveal("ai-last-pick-true");
  before = current().length;
  await click("ai-last-pick-true");
  await marker("ui: settings changed AiLastPick", before);
  await traced("ai-last-pick-false", before);
  record("ai settings: Use the last model and reasoning I picked is saved", ai().useLastPick === false,
    `settings.json useLastPick is ${ai().useLastPick}`);

  await reveal("ai-feature-AiCleanup-true");
  before = current().length;
  await click("ai-feature-AiCleanup-true");
  await marker("ui: settings changed AiCleanup", before);
  await traced("ai-feature-AiCleanup-false", before);
  record("ai settings: Clean up's AI switch is saved", ai().cleanup === false, `settings.json cleanup is ${ai().cleanup}`);
  await scroll("up", 15);

  // The space editor opens from Settings › Tabs & Spaces and picks this
  // space's own model beside it, where the icon picker opens.
  before = current().length;
  await click("section-Tabs");
  await click("run-Spaces", before);
  await marker("ui: settings closed", before);
  const editorTarget = (target: string, after: number) => waitFor(target, 8_000, () => {
    const line = current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(`ui: space editor target ${target} `));
    if (!line) return;
    const [x0, y0, x1, y1] = line.split(" ").slice(-4).map(Number);
    if (x0 < x1 && y0 < y1) return { x: Math.floor((x0 + x1) / 2), y: Math.floor((y0 + y1) / 2) };
  });
  const sidebar = await waitFor("the sidebar", 8_000, () => shared ? sharedRegion(main.hwnd, log, "sidebar")
    : children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window"));
  let point = await editorTarget("space-model-default", before);
  ps("postclick", sidebar.hwnd, point.x, point.y);
  await editorTarget("space-model-option-claude-haiku", before);
  await capture("dark-space-model");
  point = await editorTarget("space-model-option-codex-gpt-6-luna", before);
  ps("postclick", sidebar.hwnd, point.x, point.y);
  await marker("ui: space model codex/gpt-6-luna", before);
  await editorTarget("space-model-codex-gpt-6-luna", before);
  const spaceModels = profileSettings().space_models ?? {};
  record("ai settings: the space editor saves the space's own model",
    Object.values(spaceModels).some((model) => JSON.stringify(model) === JSON.stringify({ provider: "codex", model: "gpt-6-luna" })),
    `space_models: ${JSON.stringify(spaceModels)}`);
  before = current().length;
  ps("postkey", sidebar.hwnd, "esc");
  await sleep(300);
  await shortcut(page, 0xbc);
  await marker("ui: settings opened", before);
  await openSection("Ai", "dark");

  await askWithBrowserSwitch(false);
  await askWithBrowserSwitch(true);

  before = current().length;
  await click("ai-master-true");
  await marker("ui: settings changed AiEnabled", before);
  await traced("ai-off", before);
  await traced("ai-provider-claude-signedIn-default", before);
  await capture("dark-ai-off");
  await setTheme("light");
  await traced("ai-off");
  await capture("light-ai-off");
  record("ai settings: AI off is saved app-wide and still lists the accounts", ai().enabled === false,
    `settings.json enabled is ${ai().enabled}`);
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
  if (!existsSync(appSettings)) console.log("jaal-ai/settings.json was not written");
}
process.exit(finish());
