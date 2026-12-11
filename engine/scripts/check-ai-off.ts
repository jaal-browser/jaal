// A saved thread and a cleanup rule in a fresh Windows profile with AI off.
import assert from "node:assert/strict";
import { Database } from "bun:sqlite";
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, devToolsFlag, devToolsHttp, escapeBar, finish, inBackground, openLibraryFromPeek,
  profileDir, ps,
  readLog, record, sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor,
  watchForeground,
} from "./accept";
import { DevTools } from "./daily-devtools";
import { REPO } from "./lib";

const root = profileDir("engine-ai-off", "check");
const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(root, "jaal-ai.exe");
const fixture = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  fetch: () => new Response("<!doctype html><title>Fixture notes</title><main>Fixture notes</main>", {
    headers: { "content-type": "text/html" },
  }),
});
const startPage = new URL("notes", fixture.url).href;
const shared = sharedOverlayRequested();

function seed(profile: string) {
  mkdirSync(join(profile, "jaal-ai"), { recursive: true });
  writeFileSync(join(profile, "jaal-ai", "settings.json"), '{"enabled":false}');
  writeFileSync(join(profile, "jaal-ai", "providers.json"), JSON.stringify({
    version: 1, checkedAt: 0, instances: [
      { id: "codex", name: "Codex", status: "signedIn", account: "Fixture account" },
      { id: "claude", name: "Claude Code", status: "signedOut" },
    ],
  }));
  const defaults = join(profile, "Default");
  mkdirSync(join(defaults, "jaal-ai"), { recursive: true });
  writeFileSync(join(defaults, "jaal-sidebar.json"), JSON.stringify({
    version: 1, next_id: 3, active_space: 1, tabs: [], favorites: [],
    spaces: [
      { id: 1, name: "Personal", icon: "user", pinned: [] },
      { id: 2, name: "Dev", icon: "code", pinned: [] },
    ],
  }));
  const db = new Database(join(defaults, "jaal-ai", "jaal-ai.sqlite"));
  try {
    db.exec(`
      CREATE TABLE threads (id TEXT PRIMARY KEY, space INTEGER, title TEXT, provider TEXT, closed INTEGER);
      CREATE TABLE runs (id TEXT PRIMARY KEY, thread_id TEXT, status TEXT, error TEXT);
      CREATE TABLE messages (run_id TEXT, role TEXT, text TEXT);
      CREATE TABLE approvals (run_id TEXT, id TEXT, title TEXT, detail TEXT);
      INSERT INTO threads VALUES ('a9', 1, 'Saved thread', 'codex', 0);
      INSERT INTO runs VALUES ('run', 'a9', 'completed', NULL);
      INSERT INTO messages VALUES ('run', 'user', 'What is in the fixture?');
      INSERT INTO messages VALUES ('run', 'assistant', 'The fixture contains notes.');
    `);
  } finally {
    db.close();
  }
}

const pipes = () => readdirSync("\\\\.\\pipe\\").filter((name) => name.startsWith("jaal-ai-v1-"));

function assertNoWorker(pid: number, existingPipes: Set<string>, log: string) {
  const observedPipes = pipes().filter((name) => !existingPipes.has(name));
  // A second check can start a sidecar on another desktop. Match its pipe
  // by name without collecting the rest of any process's command line.
  const processSnapshot = `
    Get-CimInstance Win32_Process |
      Select-Object ProcessId, ParentProcessId, Name, @{Name='AiPipe';Expression={
        if ($_.Name -ieq 'jaal-ai.exe' -and $_.CommandLine -match 'jaal-ai-v1-[a-f0-9-]{36}') {
          $Matches[0]
        }
      }} |
      ConvertTo-Json -Compress
  `;
  const processes = Bun.spawnSync([
    "powershell", "-NoProfile", "-NonInteractive", "-Command",
    processSnapshot,
  ]);
  assert.equal(processes.exitCode, 0, processes.stderr.toString());
  const rows: { ProcessId: number; ParentProcessId: number; Name: string; AiPipe: string | null }[] =
    JSON.parse(processes.stdout.toString());
  assert(rows.some((row) => row.ProcessId === pid), "browser missing from the process snapshot");
  const descendants = new Set([pid]);
  while (true) {
    const previous = descendants.size;
    for (const row of rows) {
      if (descendants.has(row.ParentProcessId)) descendants.add(row.ProcessId);
    }
    if (descendants.size === previous) break;
  }
  assert(!rows.some((row) =>
    descendants.has(row.ProcessId) && /^jaal-ai\.exe$/i.test(row.Name)), "jaal-ai is in the browser PID tree");
  const foreignPipes = new Set(rows
    .filter((row) => !descendants.has(row.ProcessId))
    .map((row) => row.AiPipe));
  const activePipes = new Set(pipes());
  assert.deepEqual(
    observedPipes.filter((name) => activePipes.has(name) && !foreignPipes.has(name)),
    [],
    "a new jaal-ai pipe has no owner outside the browser PID tree",
  );
  assert(!/ui: AI (worker started|one-shot process ran)/.test(readLog(log)), "jaal-ai started and already exited");
}

async function exercise(theme: "light" | "dark") {
  const profile = join(root, theme);
  const log = join(root, `${theme}.log`);
  rmSync(log, { force: true });
  seed(profile);
  const existingPipes = new Set(pipes());
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_CHECK_AI_OFF: "1", JAAL_UI_CHECK_CLEANUP: "1", JAAL_UI_URL: startPage,
      JAAL_UI_THEME: theme, JAAL_UI_LOG: log,
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `AI off (${theme})`);
  const current = () => readLog(log);
  const line = (prefix: string, after = 0) =>
    waitFor(prefix, 8_000, () => current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(prefix)));
  let cdp: DevTools | undefined;
  try {
    const endpoint = await waitFor("DevTools endpoint", 30_000, () => {
      try { return JSON.parse(devToolsHttp(profile, "/json/version")).webSocketDebuggerUrl as string; }
      catch { return undefined; }
    });
    cdp = await DevTools.connect(endpoint);
    await waitFor("fixture tab", 10_000, () => {
      const targets: { url: string }[] = JSON.parse(devToolsHttp(profile, "/json"));
      return targets.some((target) => target.url === startPage);
    });
    const tab = (await cdp.pages()).find((page) => page.url === startPage);
    assert(tab, "the fixture tab opened");
    const page = await cdp.page(tab.targetId);
    await waitFor("fixture title", 10_000, () => current().includes('title: "Fixture notes"'));
    const size = await waitFor("browser scale", 10_000, () => current().match(/scale: ([\d.]+)/));
    const scale = Number(size[1]);
    const main = await waitFor("browser window", 10_000, () => topLevel(browser.pid).find((window) => window.owner === "0"));
    const views = () => children(main.hwnd).filter((view) => view.visible && view.className === "Zed::Window");
    const view = (name: string, native: () => ReturnType<typeof views>[number] | undefined) =>
      waitFor(name, 8_000, () => shared ? sharedRegion(main.hwnd, log, name) : native());
    const sidebar = await view("sidebar", () => views().find((item) => item.rect.right - item.rect.left < 300 * scale));
    const baseline = new Set(views().map((item) => item.hwnd));
    const extra = () => views().find((item) => !baseline.has(item.hwnd));
    const click = (hwnd: string, x: number, y: number) => ps("postclick", hwnd, Math.round(x), Math.round(y));
    const cleanup = async (label: string, after = 0) => {
      const [x, y] = (await line(`ui: cleanup control [${label}] `, after)).split(" ").slice(-2).map(Number);
      click(sidebar.hwnd, x * scale, y * scale);
    };
    const capture = async (name: string) => {
      await sleep(300);
      const path = join(root, `${theme}-${name}.png`);
      ps("print", main.hwnd, path);
      console.log(path);
    };
    const openComposer = async () => {
      const before = current().length;
      await page.key("t", 0x54, 2);
      await line("ui: command bar opened (NewTab)", before);
      return view("command-bar", extra);
    };

    assertNoWorker(browser.pid, existingPipes, log);
    await capture("sidebar");
    let bar = await openComposer();
    const query = "Why do browser tabs pile up?";
    ps("postchars", bar.hwnd, query);
    const controls = await line(`ui: composer controls ${JSON.stringify(query)} `);
    assert(controls.includes('[("↵", "Open")]') && !controls.includes('"Ask"') && controls.endsWith("attachment=false"), controls);
    await capture("composer");

    let before = current().length;
    await escapeBar(bar.hwnd, log);
    await line("ui: command bar closed", before);
    bar = await openComposer();
    ps("postchars", bar.hwnd, "@Fixture");
    const filtered = await line('ui: composer controls "@Fixture" ', before);
    assert.match(filtered, /\["Tab"\] attachment=false$/);
    await capture("open-tabs");
    before = current().length;
    ps("postkey", bar.hwnd, "enter");
    await line("ui: bar picked SwitchTo(", before);
    await line("ui: command bar closed", before);

    bar = await openComposer();
    before = current().length;
    ps("postchars", bar.hwnd, ">");
    const commands = await line('ui: composer controls "" [("↵", "Run")', before);
    assert(!commands.includes('"Ask"'), commands);
    await capture("commands");
    before = current().length;
    ps("postkey", bar.hwnd, "esc");
    await line("ui: command bar closed", before);
    before = current().length;
    await page.key("j", 0x4a, 2);
    await page.key("m", 0x4d, 10);
    await sleep(300);
    assert(!current().slice(before).includes("ui: command bar opened"));

    before = current().length;
    await cleanup("Clean up options");
    await line("ui: cleanup menu toggled", before);
    await line("ui: cleanup control [Add a rule] ", before);
    await capture("cleanup-menu");
    await cleanup("Add a rule", before);
    const edit = current().length;
    await line("ui: cleanup control [Dev] ", before);
    await capture("cleanup-rule");
    ps("postchars", sidebar.hwnd, "Fixture");
    await capture("cleanup-rule-typed");
    await cleanup("Dev", before);
    await cleanup("Next", edit);
    await capture("cleanup-rule-next");
    await cleanup("Save rule", edit);
    const reopen = current().length;
    // Controls log their place as they paint, and the sidebar may not paint again
    // after Save rule. Clean up has not moved since the editor opened.
    await cleanup("Clean up", edit);
    await line("ui: cleanup applied 1 moves", reopen);
    await capture("cleanup-result");

    const [top, bottom] = ps("client", sidebar.hwnd).trim().split(/\s+/).map(Number).filter((_, i) => i % 2 === 1);
    click(sidebar.hwnd, 30 * scale, bottom - top - 21 * scale);
    await line("ui: library peek opened (Recent)");
    await openLibraryFromPeek(main.hwnd, log, scale, shared);
    await line("ui: library opened (History)");
    const library = await view("library", extra);
    // Threads are listed in Archive, the second section: 126 DIPs in, 32 down.
    click(library.hwnd, 126 * scale, 32 * scale);
    const [threadX, threadY] = (await line("ui: library thread target ")).split(" ").slice(-2).map(Number);
    await capture("library-archive");
    click(library.hwnd, threadX, threadY);
    await line("ui: AI thread page opened");
    await line("ui: AI thread is read-only");
    const transcript = await line("ui: AI thread rendered completed");
    assert.match(transcript, /\([1-9]\d* reply bytes\)/);
    assert(!current().includes("ui: sidebar thread target "), "a saved thread appeared in Today");
    await capture("old-thread");

    await page.key(",", 0xbc, 2);
    await line("ui: settings opened");
    const settings = await view("settings", extra);
    // A short window, like the Depot runner's, draws the accounts below the
    // "AI is off" card and the fold, so scroll each target into view first.
    const clickSetting = async (target: string) => {
      const prefix = `ui: settings target ${target} `;
      const [left, top, right, bottom] = ps("client", settings.hwnd).trim().split(/\s+/).map(Number);
      let found = await line(prefix);
      for (let turn = 0; ; turn++) {
        const [x0, y0, x1, y1] = found.split(" ").slice(-4).map(Number);
        if (y0 >= 0 && y1 <= bottom - top) return click(settings.hwnd, (x0 + x1) / 2, (y0 + y1) / 2);
        if (turn === 20) throw new Error(`${target} never scrolled into view`);
        const after = current().length;
        ps("postwheel", settings.hwnd, Math.floor((right - left) * 0.6), Math.floor((bottom - top) / 2), 1, y0 < 0 ? "up" : "down");
        found = await line(prefix, after);
      }
    };
    const clickSection = async (name: string) => {
      await clickSetting(`section-${name}`);
      await line(`ui: settings target layout-${name}-${theme} `);
    };
    await clickSection("Ai");
    await line("ui: settings target ai-master-false ");
    await line("ui: settings target ai-provider-codex-signedIn-default ");
    await line("ui: settings target ai-provider-claude-signedOut-other ");
    assert(!/ui: settings target (ai-feature-|select-DefaultModel|select-SmallModel)/.test(current()));
    await capture("settings-ai");
    await clickSetting("ai-enable-codex-true");
    await line("ui: settings target ai-enable-codex-false ");
    const saved = JSON.parse(readFileSync(join(profile, "jaal-ai", "settings.json"), "utf8"));
    assert.equal(saved.enabled, false);
    assert.deepEqual(saved.disabled, ["codex"]);
    await clickSection("Passwords");
    await capture("settings-passwords");
    assertNoWorker(browser.pid, existingPipes, log);

    await cdp.send("Browser.close").catch(() => {});
    const exited = await Promise.race([browser.exited.then(() => true), sleep(15_000).then(() => false)]);
    assert(exited, "the browser exited");
  } finally {
    cdp?.close();
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  if (!process.env.JAAL_AI_EXECUTABLE) {
    const build = Bun.spawn([process.execPath, "run", "build:ai", sidecar], {
      cwd: REPO, stdout: "inherit", stderr: "inherit",
    });
    assert.equal(await build.exited, 0, "could not build jaal-ai.exe");
  }
  for (const theme of ["light", "dark"] as const) {
    await exercise(theme);
    record(`AI off (${theme})`, true, root);
  }
} catch (error) {
  record("AI off", false, String(error));
} finally {
  fixture.stop(true);
}
process.exit(finish());
