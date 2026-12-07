// Drive Ask through the GPUI command bar, then reopen the thread after Chrome exits.
import { Database } from "bun:sqlite";
import { existsSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground, profileDir, ps, readLog, record,
  sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const prompt = "In two short paragraphs, explain why browser tabs pile up and suggest one habit for a calmer sidebar. Give the answer directly, without tools or headings.";
const recorded = (await Bun.file(join(REPO, "ai", "fixtures", "codex-sidebar.jsonl")).text())
  .trim().split("\n").map((line) => JSON.parse(line))
  .filter((frame) => frame.method === "item/agentMessage/delta")
  .map((frame) => frame.params.delta).join("");
const profile = profileDir("engine-ai-thread", "check");
const artifacts = join(profile, "..");
const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(artifacts, "jaal-ai.exe");
const store = join(profile, "Default", "jaal-ai", "jaal-ai.sqlite");
const shared = sharedOverlayRequested();
let browser: ReturnType<typeof Bun.spawn> | undefined;
let foreground: (() => void) | undefined;
let log = join(artifacts, "light.log");
const server = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  fetch: () => new Response("<h1>Ask fixture</h1><p>A page for the recorded Ask check.</p>", {
    headers: { "Content-Type": "text/html" },
  }),
});
const page = server.url.href;


async function start(theme: "light" | "dark") {
  if (theme === "dark") log = join(artifacts, "dark.log");
  rmSync(log, { force: true });
  browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_URL: page, JAAL_UI_THEME: theme, JAAL_UI_LOG: log,
    },
    stdout: "ignore", stderr: "ignore",
  });
  const { pid } = browser;
  foreground = watchForeground(pid, `AI thread (${theme})`);
  const size = await waitFor("browser size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/));
  const main = await waitFor("browser window", 15_000, () => topLevel(pid).find((w) => w.owner === "0"));
  const scale = Number(size[1]);
  const views = () => children(main.hwnd).filter((window) => window.visible && window.className === "Zed::Window");
  const side = await waitFor("sidebar", 10_000, () => shared ? sharedRegion(main.hwnd, log, "sidebar")
    : views().find((window) => window.rect.right - window.rect.left < 300 * scale));
  const clickSidebar = (x: number, y: number) => ps("postclick", side.hwnd, Math.round(x * scale), Math.round(y * scale));
  return { main, views, side, scale, clickSidebar };
}

async function openedBar(window: Awaited<ReturnType<typeof start>>) {
  const { main, scale, views } = window;
  return waitFor("command bar", 8_000, () => shared ? sharedRegion(main.hwnd, log, "command-bar")
    : views().find((view) => Math.abs(view.rect.right - view.rect.left - 876 * scale) < 4));
}

async function composer(window: Awaited<ReturnType<typeof start>>, theme: string) {
  const { main, clickSidebar } = window;
  // New tab occupies the row before the first Today item.
  clickSidebar(68, 156);
  const bar = await openedBar(window);
  ps("postchars", bar.hwnd, prompt);
  await waitFor("results for the typed text", 10_000, () => readLog(log).includes(`ui: suggestions for "${prompt}"`));
  ps("postkey", bar.hwnd, "down");
  await sleep(350);
  ps("print", main.hwnd, join(artifacts, `composer-${theme}.png`));
  return bar;
}

async function openAsk() {
  const url = await waitFor("loaded page for Ctrl+J", 10_000, () => {
    const targets = devToolsHttp(profile, "/json");
    if (!targets) return;
    return JSON.parse(targets).find((target: { url: string }) => target.url === page)?.webSocketDebuggerUrl;
  });
  const socket = new WebSocket(url);
  try {
    await new Promise<void>((resolve, reject) => {
      socket.onopen = () => resolve();
      socket.onerror = reject;
    });
    const commands = [
      { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } },
      ...["rawKeyDown", "keyUp"].map((type) => ({
        method: "Input.dispatchKeyEvent",
        params: { type, windowsVirtualKeyCode: 0x4a, nativeVirtualKeyCode: 0x4a, modifiers: 2 },
      })),
    ];
    for (const [index, command] of commands.entries()) {
      const id = index + 1;
      await new Promise<void>((resolve, reject) => {
        socket.onerror = reject;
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

function answer() {
  if (!existsSync(store)) return undefined;
  const db = new Database(store, { readonly: true });
  try {
    return db.query<{ status: string; text: string }, []>(`
      SELECT r.status,m.text FROM runs r JOIN messages m ON m.run_id=r.id
      WHERE m.role='assistant' ORDER BY r.rowid DESC LIMIT 1
    `).get();
  } catch {
    return undefined;
  } finally {
    db.close();
  }
}

async function close(main: string) {
  ps("close", main);
  await closeDevToolsBrowser(profile);
  const ended = await Promise.race([browser!.exited.then(() => true), sleep(15_000).then(() => false)]);
  if (!ended) throw new Error("Chrome stayed open after closing its window");
  foreground?.();
  foreground = undefined;
  browser = undefined;
}

try {
  if (!process.env.JAAL_AI_EXECUTABLE) {
    const build = Bun.spawn([process.execPath, "run", "build:ai", sidecar], {
      cwd: REPO, stdout: "inherit", stderr: "inherit",
    });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  const first = await start("light");
  const empty = await composer(first, "light");
  await waitFor("Ask first on an empty composer", 6_000, () =>
    readLog(log).includes('ui: bar first row "Ask about this page", This tab: true'));
  ps("postkey", empty.hwnd, "esc");
  await waitFor("regular composer closed", 6_000, () => readLog(log).includes("ui: command bar closed"));
  const mark = readLog(log).length;
  const fresh = () => readLog(log).slice(mark);
  await openAsk();
  const bar = await openedBar(first);
  await waitFor("Ctrl+J opens Ask with This tab", 6_000, () =>
    fresh().includes("ui: command bar opened (Ask)") &&
    fresh().includes('ui: bar first row "Ask about this page", This tab: true'));
  ps("print", first.main.hwnd, join(artifacts, "ask-composer-light.png"));
  ps("postchars", bar.hwnd, prompt);
  const enter = Number(ps("postkey", bar.hwnd, "enter", "timestamp"));
  const thinking = await waitFor("Thinking painted in the thread", 6_000, () =>
    fresh().match(/ui: Thinking painted at (\d+)/));
  const feedbackMs = Number(thinking[1]) - enter;
  record("Thinking paints within 300 ms of Enter", Number.isSafeInteger(feedbackMs) &&
    feedbackMs >= 0 && feedbackMs <= 300, `${feedbackMs} ms from key dispatch to GPUI paint`);
  await waitFor("Ask selected without moving down", 6_000, () => fresh().includes("ui: bar picked Ask"));
  record("Ctrl+J selects Ask and attaches the page", true, artifacts);
  await waitFor("partial reply rendered", 25_000, () => /ui: AI thread rendered running \([1-9]\d* reply bytes\)/.test(readLog(log)));
  await waitFor("completed reply rendered", 25_000, () => /ui: AI thread rendered completed \([1-9]\d* reply bytes\)/.test(readLog(log)));
  const reply = answer();
  if (reply?.status !== "completed" || reply.text !== recorded) throw new Error("The recorded reply is missing from SQLite");
  await sleep(350);
  ps("print", first.main.hwnd, join(artifacts, "thread-light.png"));
  record("Ask streams through the command bar into Today", true, artifacts);
  await close(first.main.hwnd);

  const second = await start("dark");
  const darkBar = await composer(second, "dark");
  ps("postkey", darkBar.hwnd, "esc");
  await waitFor("composer closed", 6_000, () => readLog(log).includes("ui: command bar closed"));
  second.clickSidebar(68, 192);
  await waitFor("persisted thread rendered after restart", 8_000, () =>
    readLog(log).includes("ui: AI thread page opened") &&
    /ui: AI thread rendered completed \([1-9]\d* reply bytes\)/.test(readLog(log)));
  if (answer()?.text !== reply.text) throw new Error("The restarted thread lost its reply");
  await sleep(350);
  ps("print", second.main.hwnd, join(artifacts, "thread-dark.png"));
  record("Today still opens the same reply after restart", true, artifacts);
  await close(second.main.hwnd);
} catch (error) {
  record("AI thread", false, String(error));
} finally {
  server.stop();
  if (browser && browser.exitCode === null) {
    stopTree(browser.pid);
    await browser.exited;
  }
  foreground?.();
}
process.exit(finish());
