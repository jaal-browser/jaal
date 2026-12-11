// Drive Ask through the GPUI command bar, then reopen the thread after Chrome exits.
import { Database } from "bun:sqlite";
import { existsSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, closeDevToolsBrowser, devToolsFlag, finish, inBackground, profileDir, ps, readLog, record,
  sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground,
  barWindowWidth,
} from "./accept";
import { CTRL, FOCUS, keyPress, pages, send } from "./devtools";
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
    : views().find((view) => Math.abs(view.rect.right - view.rect.left - barWindowWidth(log, scale)) < 4));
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

// Ctrl+T lists the open thread under Recent, finds it by its words, and
// "new thread" offers a fresh thread page as the top hit.
async function threadsInComposer(window: Awaited<ReturnType<typeof start>>) {
  const mark = readLog(log).length;
  const since = () => readLog(log).slice(mark);
  window.clickSidebar(68, 156);
  let bar = await openedBar(window);
  const recent = await waitFor("Recent in the empty composer", 6_000, () =>
    since().match(/ui: bar empty: recent \[([^\]]*)\]/));
  await sleep(350);
  ps("print", window.main.hwnd, join(artifacts, "composer-recent-dark.png"));
  ps("topshot", window.main.hwnd, join(artifacts, "composer-recent-dark-screen.png"));
  ps("print", window.main.hwnd, join(artifacts, "composer-recent-dark-after.png"));
  console.log("children composer-recent-dark: " + JSON.stringify(children(window.main.hwnd)));
  // Which window style brings back the thread under the bar's clear margins.
  const under = children(window.main.hwnd).find((item) => item.className === "Zed::Window" && item.rect.top < bar.rect.top && item.rect.left === bar.rect.left)!;
  const CLIPSIBLINGS = 0x4000000, LAYERED = 0x80000, TRANSPARENT = 0x20;
  const variant = (name: string, ...changes: [string, number, number, number][]) => {
    for (const [hwnd, clear, set, unset] of changes) console.log(`restyle ${name} ${hwnd}: ${ps("restyle", hwnd, clear, set, unset)}`);
    ps("topshot", window.main.hwnd, join(artifacts, `variant-${name}.png`));
  };
  variant("1-bar-transparent", [bar.hwnd, 0, TRANSPARENT, 0]);
  variant("2-bar-layered", [bar.hwnd, 0, LAYERED, TRANSPARENT]);
  variant("3-thread-no-clipsiblings", [bar.hwnd, 0, 0, LAYERED], [under.hwnd, CLIPSIBLINGS, 0, 0]);
  record("The empty composer lists the open thread under Recent",
    recent[1].includes("In two short paragraphs"), `recent [${recent[1]}]`);

  ps("postchars", bar.hwnd, "tabs pile");
  const found = await waitFor("the thread row for typed words", 6_000, () =>
    since().match(/ui: bar threads "tabs pile" \[([^\]]*)\]/));
  await sleep(350);
  ps("print", window.main.hwnd, join(artifacts, "composer-thread-match-dark.png"));
  record("Typing words from a thread's title lists that thread", found[1].includes("In two short paragraphs"), `threads [${found[1]}]`);
  let from = readLog(log).length;
  ps("postkey", bar.hwnd, "enter");
  await waitFor("the matched thread opening", 6_000, () =>
    readLog(log).slice(from).includes("ui: bar picked OpenThread(") &&
    readLog(log).slice(from).includes("ui: AI thread page opened"));
  record("Enter on the matched thread opens its page", true, artifacts);

  from = readLog(log).length;
  window.clickSidebar(68, 156);
  bar = await openedBar(window);
  await waitFor("the composer to open again", 6_000, () => readLog(log).slice(from).includes("ui: command bar opened"));
  ps("postchars", bar.hwnd, "new thread");
  await waitFor("New thread as the top hit", 6_000, () =>
    /ui: composer local {2}"New thread"/.test(readLog(log).slice(from)));
  await sleep(500);
  ps("print", window.main.hwnd, join(artifacts, "composer-new-thread-dark.png"));
  ps("topshot", window.main.hwnd, join(artifacts, "composer-new-thread-dark-screen.png"));
  ps("print", window.main.hwnd, join(artifacts, "composer-new-thread-dark-after.png"));
  console.log("children composer-new-thread-dark: " + JSON.stringify(children(window.main.hwnd)));
  ps("postkey", bar.hwnd, "enter");
  await waitFor("New thread opening an unstarted thread page", 6_000, () => {
    const lines = readLog(log).slice(from);
    return lines.includes("ui: bar picked NewThread") && lines.includes("ui: new thread page, not started") &&
      lines.includes("ui: AI thread page opened");
  });
  await sleep(350);
  ps("print", window.main.hwnd, join(artifacts, "new-thread-page-dark.png"));
  record("Typing new thread and pressing Enter opens a thread page that waits for its prompt",
    !readLog(log).slice(from).includes("ui: new thread started"), artifacts);
}

async function openAsk() {
  const target = await waitFor("loaded page for Ctrl+J", 10_000, () =>
    pages(profile).find((target) => target.url === page));
  await send(target, [FOCUS, ...keyPress(0x4a, CTRL)]);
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
  const opened = readLog(log);
  record("Ctrl+T opens on places to go, not on Ask",
    opened.includes("ui: bar empty: recent [") && !opened.includes('ui: bar first row "Ask about this page"'), log);
  ps("postkey", empty.hwnd, "esc");
  await waitFor("the first Esc clearing the words", 6_000, () => readLog(log).includes("ui: bar cleared"));
  record("The first Esc clears the words and leaves the composer open", !readLog(log).includes("ui: command bar closed"), log);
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
  ps("postkey", darkBar.hwnd, "esc");
  await waitFor("composer closed", 6_000, () => readLog(log).includes("ui: command bar closed"));
  second.clickSidebar(68, 192);
  await waitFor("persisted thread rendered after restart", 8_000, () =>
    readLog(log).includes("ui: AI thread page opened") &&
    /ui: AI thread rendered completed \([1-9]\d* reply bytes\)/.test(readLog(log)));
  if (answer()?.text !== reply.text) throw new Error("The restarted thread lost its reply");
  await sleep(350);
  ps("print", second.main.hwnd, join(artifacts, "thread-dark.png"));
  ps("topshot", second.main.hwnd, join(artifacts, "thread-dark-screen.png"));
  ps("print", second.main.hwnd, join(artifacts, "thread-dark-after.png"));
  console.log("children thread-dark: " + JSON.stringify(children(second.main.hwnd)));
  record("Today still opens the same reply after restart", true, artifacts);
  await threadsInComposer(second);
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
