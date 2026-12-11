// The thread page's prompt box with the recorded providers: "> New thread"
// opens an empty thread over a page, the page is taken from its offer chip,
// the model and reasoning are picked with the keyboard, `@` lists tabs, and
// the prompt sends with the picked effort and a title job. Saves light and
// dark captures of the new thread, the picker, the `@` list and the sent
// thread.
import { Database } from "bun:sqlite";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, barWindowWidth, children, closeDevToolsBrowser, devToolsFlag, finish, inBackground, profileDir, ps,
  readLog, record, sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const prompt = "Plan a calm weekend in Lisbon";
const profile = profileDir("engine-thread-prompt", "check");
const artifacts = join(profile, "..");
const screenshots = join(artifacts, "thread-prompt-screens");
const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(artifacts, "jaal-ai.exe");
const store = join(profile, "Default", "jaal-ai", "jaal-ai.sqlite");
const appSettings = join(profile, "jaal-ai", "settings.json");
const shared = sharedOverlayRequested();
mkdirSync(screenshots, { recursive: true });
// Both accounts signed in, so the picker's rail shows two labs.
for (const root of [join(profile, "jaal-ai"), join(profile, "Default", "jaal-ai")]) {
  mkdirSync(root, { recursive: true });
  writeFileSync(join(root, "fake-providers.json"), JSON.stringify({ codex: true, claude: true }));
}
const server = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  fetch: () => new Response("<!doctype html><title>Lisbon guide</title><h1>Lisbon guide</h1><p>Trams, tiles and custard tarts.</p>", {
    headers: { "Content-Type": "text/html" },
  }),
});
const page = server.url.href;
let browser: ReturnType<typeof Bun.spawn> | undefined;
let foreground: (() => void) | undefined;
let log = join(artifacts, "light.log");

const current = () => readLog(log);
const marker = (prefix: string, after = 0, timeout = 8_000) =>
  waitFor(prefix, timeout, () => current().slice(after).split(/\r?\n/).findLast((line) => line.startsWith(prefix)));

function starts(): { model: string | null; effort: string | null; smallJob: boolean; prompt: string }[] {
  for (const root of [join(profile, "Default", "jaal-ai"), join(profile, "jaal-ai")]) {
    const file = join(root, "fake-starts.jsonl");
    if (existsSync(file)) {
      return readFileSync(file, "utf8").trim().split("\n").filter(Boolean).map((line) => JSON.parse(line));
    }
  }
  return [];
}

function titles(): string[] {
  if (!existsSync(store)) return [];
  const db = new Database(store, { readonly: true });
  try {
    return db.query<{ title: string }, []>("SELECT title FROM threads").all().map((row) => row.title);
  } catch {
    return [];
  } finally {
    db.close();
  }
}

async function start(theme: "light" | "dark") {
  log = join(artifacts, `${theme}.log`);
  rmSync(log, { force: true });
  // Each run starts from the account defaults, so the picker opens on Sol.
  rmSync(appSettings, { force: true });
  browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_FAKE: "slow-claude", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_URL: page, JAAL_UI_THEME: theme, JAAL_UI_LOG: log,
    },
    stdout: "ignore", stderr: "ignore",
  });
  const { pid } = browser;
  foreground = watchForeground(pid, `thread prompt (${theme})`);
  const size = await waitFor("browser size", 30_000, () => current().match(/scale: ([\d.]+)/));
  const main = await waitFor("browser window", 15_000, () => topLevel(pid).find((w) => w.owner === "0"));
  const scale = Number(size[1]);
  const views = () => children(main.hwnd).filter((window) => window.visible && window.className === "Zed::Window");
  const side = await waitFor("sidebar", 10_000, () => shared ? sharedRegion(main.hwnd, log, "sidebar")
    : views().find((window) => window.rect.right - window.rect.left < 300 * scale));
  const baseline = views().map((window) => window.hwnd);
  return { main, views, side, scale, baseline };
}

type Window = Awaited<ReturnType<typeof start>>;

async function newThread(window: Window) {
  const { main, scale, side, views } = window;
  const before = current().length;
  // New tab is the row before the first Today item.
  ps("postclick", side.hwnd, Math.round(68 * scale), Math.round(156 * scale));
  const bar = await waitFor("command bar", 8_000, () => shared ? sharedRegion(main.hwnd, log, "command-bar")
    : views().find((view) => Math.abs(view.rect.right - view.rect.left - barWindowWidth(log, scale)) < 4));
  ps("postchars", bar.hwnd, ">new thread");
  await sleep(400);
  ps("postkey", bar.hwnd, "enter");
  await marker("ui: bar runs NewThread", before);
  await marker("ui: new thread page, not started", before);
  await marker("ui: AI thread page opened", before);
}

/** The thread page's window, and a click on one of its traced targets. */
function threadPage(window: Window) {
  const view = () => shared ? sharedRegion(window.main.hwnd, log, "ai-thread")
    : window.views().filter((view) => !window.baseline.includes(view.hwnd))
      .sort((a, b) => (b.rect.right - b.rect.left) - (a.rect.right - a.rect.left))[0];
  const click = async (target: string, after = 0) => {
    const thread = await waitFor("the thread page", 8_000, view);
    const { x, y } = await waitFor(target, 8_000, () => {
      const line = current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(`ui: thread target ${target} `));
      if (!line) return;
      const [x0, y0, x1, y1] = line.split(" ").slice(-4).map(Number);
      if (x0 < x1 && y0 < y1) return { x: Math.floor((x0 + x1) / 2), y: Math.floor((y0 + y1) / 2) };
    });
    ps("postclick", thread.hwnd, x, y);
  };
  const key = async (name: string) => {
    const thread = await waitFor("the thread page", 8_000, view);
    ps("postkey", thread.hwnd, name);
    await sleep(120);
  };
  const type = async (text: string) => {
    const thread = await waitFor("the thread page", 8_000, view);
    ps("postchars", thread.hwnd, text);
    await sleep(200);
  };
  return { click, key, type };
}

async function capture(window: Window, name: string) {
  await sleep(300);
  const file = join(screenshots, `${name}.png`);
  ps("print", window.main.hwnd, file);
  return file;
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

async function run(theme: "light" | "dark") {
  const window = await start(theme);
  await newThread(window);
  const thread = threadPage(window);
  // Settings has never opened in this profile, so the page asks for the
  // accounts itself. The dark run starts on the list this saves.
  if (theme === "light") {
    await marker("ui: AI providers checked", 0, 20_000);
    record("thread prompt: a new thread finds the signed-in accounts without Settings", true, log);
  }
  await marker("ui: thread target thread-offered-page ");
  await capture(window, `${theme}-new-thread`);
  record(`thread prompt (${theme}): a new thread opens empty, offering the page`, true, screenshots);

  let before = current().length;
  await thread.click("thread-offered-page");
  await marker("ui: thread took the offered page", before);

  before = current().length;
  await thread.click("thread-model-chip");
  await marker("ui: thread model picker opened", before);
  await marker("ui: thread target picker-lab-claude ", before);
  await capture(window, `${theme}-picker`);
  // The picker opens on GPT-6.2-Sol. Down to Astra, Enter moves to its
  // Thinking column at Medium, Down to High, Enter closes.
  before = current().length;
  for (const name of ["down", "enter", "down", "enter"]) await thread.key(name);
  const picked = await marker("ui: thread model ", before);
  record(`thread prompt (${theme}): the keyboard picks a model and its reasoning`,
    picked.trimEnd() === "ui: thread model codex\tGPT-6.2-Astra\tHigh", picked);

  before = current().length;
  await thread.type("@");
  await marker("ui: thread target mention-row-0 ", before);
  await capture(window, `${theme}-mention`);
  await thread.key("esc");

  const sent = starts().length;
  before = current().length;
  await thread.type(prompt);
  await thread.key("enter");
  await waitFor("the run and its title job", 15_000, () => starts().length >= sent + 2);
  const run = starts().slice(sent).find((entry) => !entry.smallJob);
  const title = starts().slice(sent).find((entry) => entry.smallJob);
  record(`thread prompt (${theme}): the prompt runs on the picked model and effort`,
    run?.model === "gpt-6.2-astra" && run.effort === "high", JSON.stringify(run));
  record(`thread prompt (${theme}): the first prompt asks the small model for a title`, Boolean(title), JSON.stringify(title));
  await waitFor("completed reply rendered", 25_000, () =>
    /ui: AI thread rendered completed \([1-9]\d* reply bytes\)/.test(current().slice(before)));
  await waitFor("the generated title", 10_000, () => titles().includes("Fixture thread title"));
  const settings = JSON.parse(readFileSync(appSettings, "utf8"));
  record(`thread prompt (${theme}): the pick becomes the default`,
    settings.provider === "codex" && settings.models?.codex === "gpt-6.2-astra" && settings.effort === "high",
    `provider ${settings.provider}, models ${JSON.stringify(settings.models)}, effort ${settings.effort}`);
  await capture(window, `${theme}-thread`);

  // `/` lists jaal's commands, then the agent's and its skills.
  before = current().length;
  await thread.type("/");
  await marker("ui: thread target slash-row-0 ", before);
  await capture(window, `${theme}-slash`);
  const rows = current().slice(before).match(/ui: thread target slash-row-\d+ /g) ?? [];
  record(`thread prompt (${theme}): / lists jaal's commands, then the agent's and its skills`,
    new Set(rows).size >= 6, `${new Set(rows).size} rows`);
  await thread.key("esc");
  await thread.key("backspace");

  await queued(window, theme);
  await close(window.main.hwnd);
}

/** A Claude thread queues a follow-up typed while its turn runs. */
async function queued(window: Window, theme: string) {
  await newThread(window);
  const thread = threadPage(window);
  let before = current().length;
  await thread.click("thread-model-chip");
  await marker("ui: thread model picker opened", before);
  // Left to the labs, down to Claude, right to its models, Enter on the
  // first, Enter on its effort.
  for (const name of ["left", "down", "right", "enter", "enter"]) await thread.key(name);
  await marker("ui: thread model claude", before);
  before = current().length;
  await thread.type("Compare index funds and bonds over 30 years");
  await thread.key("enter");
  await waitFor("the Claude turn running", 15_000, () => current().slice(before).includes("ui: AI thread rendered running"));
  before = current().length;
  await thread.type("Also add a 5% row for a balanced fund");
  await thread.key("enter");
  await marker("ui: follow-up queued", before);
  await marker("ui: thread target queued-0 ", before);
  await capture(window, `${theme}-queued`);
  record(`thread prompt (${theme}): a follow-up typed during a Claude turn waits above the box`, true, screenshots);
}

try {
  if (!process.env.JAAL_AI_EXECUTABLE) {
    const build = Bun.spawn([process.execPath, "run", "build:ai", sidecar], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  await run("light");
  await run("dark");
} catch (error) {
  record("thread prompt", false, String(error));
} finally {
  server.stop();
  if (browser && browser.exitCode === null) {
    stopTree(browser.pid);
    await browser.exited;
  }
  foreground?.();
}
process.exit(finish());
