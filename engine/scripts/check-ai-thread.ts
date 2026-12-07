// Drive Ask through the GPUI command bar, then reopen the thread after Chrome exits.
import { Database } from "bun:sqlite";
import { existsSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, finish, inBackground, profileDir, ps, readLog, record,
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

async function start(theme: "light" | "dark") {
  if (theme === "dark") log = join(artifacts, "dark.log");
  rmSync(log, { force: true });
  browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_URL: "about:blank", JAAL_UI_THEME: theme, JAAL_UI_LOG: log,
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

async function composer(window: Awaited<ReturnType<typeof start>>, theme: string) {
  const { main, scale, views, clickSidebar } = window;
  // New tab occupies the row before the first Today item.
  clickSidebar(68, 156);
  const bar = await waitFor("command bar", 8_000, () => shared ? sharedRegion(main.hwnd, log, "command-bar")
    : views().find((view) => Math.abs(view.rect.right - view.rect.left - 876 * scale) < 4));
  ps("postchars", bar.hwnd, prompt);
  await waitFor("results for the typed text", 10_000, () => readLog(log).includes(`ui: suggestions for "${prompt}"`));
  ps("postkey", bar.hwnd, "down");
  await sleep(350);
  ps("print", main.hwnd, join(artifacts, `composer-${theme}.png`));
  return bar;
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
  const bar = await composer(first, "light");
  ps("postkey", bar.hwnd, "enter");
  await waitFor("Ask selected", 6_000, () => readLog(log).includes("ui: bar picked Ask"));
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
  if (browser && browser.exitCode === null) {
    stopTree(browser.pid);
    await browser.exited;
  }
  foreground?.();
}
process.exit(finish());
