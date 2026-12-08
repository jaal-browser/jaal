// Exercise the Rewind tool and its receipt through a real jaal thread.
import { Database } from "bun:sqlite";
import { mkdirSync, existsSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, barWindowWidth, children, finish, inBackground, profileDir, ps, readLog, record, sleep,
  sharedOverlayRequested, sharedRegion, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const excerpt = "TLBs cache recent virtual-to-physical page translations.";
const pageTitle = "Translation lookaside buffers";
const visitedAt = Date.now() - 1000;
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () => new Response("<h1>Rewind Ask fixture</h1>", { headers: { "Content-Type": "text/html" } }),
});

const schema = await Bun.file(join(REPO, "crates", "jaal-ui", "src", "rewind.sql")).text();

async function journey(theme: "light" | "dark", mode: "search" | "recap") {
  const profile = profileDir(`rewind-${mode}-${theme}`, "check");
  const artifacts = join(profile, "..");
  const standard = join(profile, "Default");
  const rewind = join(standard, "jaal-rewind");
  const transcript = join(standard, "jaal-ai", "jaal-ai.sqlite");
  const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(artifacts, "jaal-ai.exe");
  const log = join(artifacts, "rewind-ask.log");
  const screenshot = join(artifacts, `rewind-${mode}-${theme}.png`);
  const prompt = mode === "search" ? "What was I reading about TLBs?" : "What did I read in the last day?";

  function seed() {
    mkdirSync(rewind, { recursive: true });
    const db = new Database(join(rewind, "rewind.sqlite"));
    try {
      db.exec(schema);
      const insert = db.query(`INSERT INTO visits
        (id,site,url,title,started_at,ended_at,active_ms,scroll_x,scroll_y,space)
        VALUES (?,?,?,?,?,?,100,0,0,'id:1')`);
      insert.run(1, "example.test", "https://example.test/tlb", pageTitle, visitedAt, visitedAt + 100);
      insert.run(2, "mail.google.com", "https://mail.google.com/fixture", "Excluded fixture", visitedAt, visitedAt + 100);
      db.run("INSERT INTO visit_text(rowid,body) VALUES (1,?),(2,?)", [excerpt, "TLBs in excluded fixture text"]);
    } finally { db.close(); }
  }

  function messages() {
    if (!existsSync(transcript)) return undefined;
    const db = new Database(transcript, { readonly: true });
    try {
      const rows = db.query<{ role: string; text: string }, []>(`SELECT m.role,m.text FROM messages m
        JOIN runs r ON r.id=m.run_id WHERE r.status='completed' ORDER BY m.rowid`).all();
      return rows.some(row => row.role === "assistant") ? rows : undefined;
    } catch { return undefined; } finally { db.close(); }
  }

  seed();
  await Bun.write(join(standard, "jaal-settings.json"), JSON.stringify({
    rewind: { enabled: true, index_text: true, save_capture: false },
  }));
  if (!existsSync(sidecar)) {
    const build = Bun.spawn([process.execPath, "run", "build:ai", sidecar], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build the Rewind fixture sidecar");
  }
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_URL: fixture.url.href, JAAL_UI_THEME: theme, JAAL_UI_LOG: log, JAAL_AI_REWIND_FIXTURE: mode,
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, "Rewind Ask fixture");
  try {
    const size = await waitFor("browser scale", 30_000, () => readLog(log).match(/scale: ([\d.]+)/));
    const scale = Number(size[1]);
    const main = await waitFor("browser window", 15_000, () => topLevel(browser.pid).find(row => row.owner === "0"));
    const views = () => children(main.hwnd).filter(row => row.visible && row.className === "Zed::Window");
    const shared = sharedOverlayRequested();
    const sidebar = await waitFor("sidebar", 10_000, () => shared ? sharedRegion(main.hwnd, log, "sidebar") :
      views().find(row => row.rect.right - row.rect.left < 300 * scale));
    ps("postclick", sidebar.hwnd, Math.round(68 * scale), Math.round(156 * scale));
    const bar = await waitFor("command bar", 8_000, () => shared ? sharedRegion(main.hwnd, log, "command-bar") :
      views().find(row => Math.abs(row.rect.right - row.rect.left - barWindowWidth(log, scale)) < 4));
    ps("postchars", bar.hwnd, prompt);
    await waitFor("Ask first in the composer", 10_000, () =>
      readLog(log).includes(`ui: composer local Ask "${prompt}"`));
    ps("postkey", bar.hwnd, "enter");
    await waitFor("Ask selected", 6_000, () => readLog(log).includes("ui: bar picked Ask"));
    const rows = await waitFor("Rewind answer and transcript", 20_000, messages);
    const expected = JSON.stringify([{ visit: 1, time: visitedAt, space: 1, title: pageTitle,
      url: "https://example.test/tlb", excerpt }]);
    record(`Rewind ${mode} returns the TLB page and excerpt (${theme})`, rows.some(row => row.role === "assistant" &&
      row.text.includes(pageTitle) && row.text.includes(excerpt)), pageTitle);
    record(`Thread shows the exact sent excerpt and excludes skipped pages (${mode}, ${theme})`,
      rows.filter(row => row.role === "rewind").map(row => row.text).join("") === expected, screenshot);
    await waitFor("the thread renders the Rewind excerpts", 8_000, () =>
      readLog(log).includes("ui: Rewind excerpts rendered in the thread"));
    await waitFor("the thread renders the completed reply", 8_000, () =>
      /ui: AI thread rendered completed \([1-9]\d* reply bytes\)/.test(readLog(log)));
    await sleep(350);
    ps("print", main.hwnd, screenshot);
  } finally {
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  for (const theme of ["light", "dark"] as const) {
    await journey(theme, "search");
    await journey(theme, "recap");
  }
} catch (error) {
  record("Rewind Ask journey", false, String(error));
} finally { fixture.stop(true); }
process.exit(finish());
