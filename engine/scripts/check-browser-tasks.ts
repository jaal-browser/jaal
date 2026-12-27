// Real-page browser tasks through a thread's tools: a link to another site,
// slow search results, confirm(), a form in a frame, an ARIA combobox, a hover
// menu, a new tab, going back, a virtualized list, shadow DOM, a large page, a
// third-party frame and a redirect through another site. Before those, once
// each: a late write, a download, a program and a file input, whose cards this
// check answers with clicks.
// The fake provider runs scripted plans (ai/browser-tasks-fixture.ts) five
// times; the check reports each task and the time and tokens per call.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { Database } from "bun:sqlite";
import {
  EXE, barWindowWidth, children, finish, inBackground, owned, profileDir, ps, readLog, record,
  sharedOverlayRequested, sharedRegion, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { ASKING_ABI, UNSUPPORTED, engineAbiMinor } from "../../ai/browser-tasks-fixture";
import { startTaskSites } from "./browser-task-site";
import { REPO } from "./lib";

const ROUNDS = 5;
const sites = startTaskSites();
const shared = sharedOverlayRequested();
const prompt = "Run the browser task fixtures.";

type Row = { round: number; task: string; tool?: string; ms: number; tokens?: number; done?: boolean; error?: string };

function assistantText(store: string): string {
  if (!existsSync(store)) return "";
  const db = new Database(store, { readonly: true });
  try {
    return db.query<{ text: string }, []>(
      "SELECT text FROM messages WHERE role='assistant' ORDER BY rowid DESC LIMIT 1",
    ).get()?.text ?? "";
  } catch {
    return "";
  } finally {
    db.close();
  }
}

/// What the check clicks on the card for each held request, by its path.
const ANSWERS: Record<string, "approve" | "deny"> = {
  "/api/late": "deny", "/report.txt": "approve", "/files": "deny",
};

/// Clicks the next card the thread shows. `seen` is how much of the log it
/// has read; the card logs where its buttons are each time it's drawn.
function cardClicker(log: string, click: (x: number, y: number) => void) {
  let seen = 0;
  let pending: "approve" | "deny" | undefined;
  return () => {
    const text = readLog(log);
    if (!pending) {
      // A line with an outcome is a request that's over, so it has no card.
      const held = /BrowserApproval \{.*url: \S*?:\d+(\/[^\s,]*),(?!.*outcome:)/.exec(text.slice(seen));
      if (!held) return;
      seen += held.index + held[0].length;
      pending = ANSWERS[held[1]!];
      return;
    }
    const target = [...text.slice(seen).matchAll(new RegExp(`^ui: browser fixture ${pending} ([\\d.]+) ([\\d.]+)`, "gm"))].at(-1);
    if (!target) return;
    seen = text.length;
    pending = undefined;
    click(Number(target[1]), Number(target[2]));
  };
}

const median = (values: number[]) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted.length ? sorted[Math.floor((sorted.length - 1) / 2)] : NaN;
};
const percentile = (values: number[], p: number) => {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * p) - 1)];
};

function report(rows: Row[]) {
  const finished = rows.filter(row => row.done !== undefined);
  const calls = rows.filter(row => row.tool);
  for (const task of [...new Set(finished.map(row => row.task))]) {
    const runs = finished.filter(row => row.task === task);
    const passed = runs.filter(row => row.done).length;
    const times = runs.map(row => row.ms);
    const failure = runs.find(row => !row.done)?.error ?? "";
    record(`browser task ${task}`, passed === runs.length,
      `${passed}/${runs.length} passed; median ${median(times)} ms (${Math.min(...times)}-${Math.max(...times)})` +
      (failure ? `; ${failure.slice(0, 200)}` : ""));
  }
  for (const tool of [...new Set(calls.map(row => row.tool!))]) {
    const of = calls.filter(row => row.tool === tool && !row.error);
    if (!of.length) continue;
    const ms = of.map(row => row.ms);
    const tokens = of.map(row => row.tokens ?? 0);
    console.log(`  ${tool}: ${of.length} calls; ${median(ms)} ms median (${Math.min(...ms)}-${Math.max(...ms)}); ` +
      `${median(tokens)} tokens median, p90 ${percentile(tokens, 0.9)}`);
  }
}

async function main(sidecar: string) {
  const profile = profileDir("ai-browser-tasks", "check");
  const artifacts = join(profile, "..");
  const log = join(artifacts, "browser-tasks.log");
  const taskLog = join(artifacts, "browser-tasks-calls.log");
  const store = join(profile, "Default", "jaal-ai", "jaal-ai.sqlite");
  const downloads = join(artifacts, "downloads");
  mkdirSync(downloads, { recursive: true });
  mkdirSync(join(profile, "Default"), { recursive: true });
  writeFileSync(join(profile, "Default", "Preferences"), JSON.stringify({
    download: { default_directory: downloads, prompt_for_download: false, directory_upgrade: true },
  }));
  rmSync(log, { force: true });
  rmSync(taskLog, { force: true });
  mkdirSync(join(profile, "jaal-ai"), { recursive: true });
  writeFileSync(join(profile, "jaal-ai", "settings.json"), JSON.stringify({ browserUse: true }));
  // Chromium's own log, uploaded with the artifacts: the engine's last words
  // when it goes down mid-task.
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, "--enable-logging=stderr", ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_URL: "about:blank", JAAL_UI_LOG: log,
      // The cards log where their buttons are.
      JAAL_AI_BROWSER_FIXTURE_URL: sites.a,
      JAAL_AI_BROWSER_TASKS: JSON.stringify({ a: sites.a, b: sites.b, log: taskLog, uiLog: log, rounds: ROUNDS, budget: 90_000 }),
    },
    stdout: "ignore", stderr: Bun.file(join(artifacts, "browser-stderr.log")),
  });
  const foreground = watchForeground(browser.pid, "browser tasks");
  try {
    const scale = Number((await waitFor("browser scale", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
    const main = await waitFor("browser window", 15_000, () =>
      topLevel(browser.pid).find((item) => item.owner === "0"));
    const views = () => children(main.hwnd).filter((item) => item.visible && item.className === "Zed::Window");
    const sidebar = await waitFor("sidebar", 10_000, () => shared
      ? sharedRegion(main.hwnd, log, "sidebar") :
      views().find((item) => item.rect.right - item.rect.left < 300 * scale));
    ps("postclick", sidebar.hwnd, Math.round(68 * scale), Math.round(156 * scale));
    const bar = await waitFor("command bar", 8_000, () => shared
      ? sharedRegion(main.hwnd, log, "command-bar") :
      views().find((view) => Math.abs(view.rect.right - view.rect.left - barWindowWidth(log, scale)) < 4));
    ps("postchars", bar.hwnd, prompt);
    await waitFor("the Ask result", 10_000, () => readLog(log).includes(`ui: suggestions for "${prompt}"`));
    ps("postkey", bar.hwnd, "down");
    ps("postkey", bar.hwnd, "enter");
    let dialogs = 0;
    const answer = cardClicker(log, (x, y) => {
      const thread = shared ? sharedRegion(main.hwnd, log, "ai-thread") :
        // The widest view: a finished download opens a toast in its own.
        views().filter(view => view.hwnd !== sidebar.hwnd)
          .sort((a, b) => (b.rect.right - b.rect.left) - (a.rect.right - a.rect.left))[0];
      if (thread) ps("postclick", thread.hwnd, Math.round(x * scale), Math.round(y * scale));
    });
    // Tasks still running at the deadline fail, but the rounds that finished
    // are still reported below.
    await waitFor("the task fixtures to finish", 140_000, () => {
      dialogs = Math.max(dialogs, owned(main.hwnd).filter(window => window.className === "#32770").length);
      answer();
      return assistantText(store).includes("Browser tasks finished.") || browser.exitCode !== null;
    }).catch(error => record("browser tasks finished in time", false, String(error)));
    const abi = engineAbiMinor(readLog(log));
    if (abi >= ASKING_ABI) {
      record("browser tasks: a denied late write never leaves", sites.lateWrites() === 0, `${sites.lateWrites()} sent`);
      const saved = readdirSync(downloads);
      record("browser tasks: only the approved download is on disk", saved.join() === "report.txt", saved.join(", "));
      record("browser tasks: no file dialog opens", dialogs === 0, `${dialogs} open at once`);
    } else {
      console.log(`skipped the late write, downloads and uploads: they need engine ABI 1.${ASKING_ABI}, this one is 1.${abi}`);
    }
  } finally {
    if (browser.exitCode !== null) console.log(`the browser exited by itself with code ${browser.exitCode}`);
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
  const rows = existsSync(taskLog)
    ? readFileSync(taskLog, "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as Row)
    : [];
  if (rows.some(row => row.done === false) || !rows.length) {
    console.log("UI log, browser and thread lines:");
    for (const line of readLog(log).split("\n").filter(line => /browser|thread|lease|ai:/i.test(line)).slice(-60)) console.log("  " + line);
  }
  if (!rows.length) throw new Error("The task fixtures logged nothing");
  for (const [task, why] of Object.entries(UNSUPPORTED)) console.log(`skipped browser task ${task} (${why})`);
  report(rows);
}

try {
  const path = process.env.JAAL_AI_EXECUTABLE ?? join(REPO, "target", "release", "jaal-ai.exe");
  if (!existsSync(path)) {
    const build = Bun.spawn([process.execPath, "run", "build:ai"], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  await main(path);
} catch (error) {
  record("browser tasks", false, String(error));
} finally {
  sites.stop();
}
process.exit(finish());
