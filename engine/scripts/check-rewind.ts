// Exercise Rewind against the runtime's SQLite store and loopback pages.
import { Database } from "bun:sqlite";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  closeDevToolsBrowser, devToolsFlag, devToolsHttp, EXE, finish, inBackground,
  profileDir, readLog, record, sleep, stopTree, waitFor, watchForeground,
} from "./accept";
import { pages, send, type Target } from "./devtools";

const root = profileDir("engine-rewind", "check");
const domain = "127.0.0.1";
const hits = new Set<string>();
const fixture = Bun.serve({
  hostname: domain,
  port: 0,
  fetch(request) {
    const route = new URL(request.url).pathname;
    hits.add(route);
    return new Response(`<!doctype html><title>Rewind fixture ${route}</title><main>Local fixture content</main>`, {
      headers: { "content-type": "text/html" },
    });
  },
});
const url = (name: string, host = domain) => `http://${host}:${fixture.port}/${name}`;
const profile = join(root, "regular");
const database = (directory: string) => join(directory, "Default", "jaal-rewind", "rewind.sqlite");
const day = 24 * 60 * 60 * 1_000;
type Row = { id: number; url: string; text: number; capture: number };

function rows(directory = profile): Row[] {
  if (!existsSync(database(directory))) return [];
  using db = new Database(database(directory), { readonly: true });
  db.exec("PRAGMA busy_timeout = 1000");
  return db.query<Row, []>(`
    SELECT v.id, v.url, EXISTS(SELECT 1 FROM visit_text WHERE rowid=v.id) AS text,
      EXISTS(SELECT 1 FROM visit_captures WHERE visit=v.id) AS capture
    FROM visits v ORDER BY v.id
  `).all();
}

function seed(directory: string, ai: boolean, paused = false) {
  mkdirSync(join(directory, "Default"), { recursive: true });
  mkdirSync(join(directory, "jaal-ai"), { recursive: true });
  writeFileSync(join(directory, "Default", "jaal-settings.json"), JSON.stringify({
    rewind: { enabled: true, paused, index_text: true, save_capture: true, skipped_sites: ["localhost"] },
  }));
  writeFileSync(join(directory, "jaal-ai", "settings.json"), JSON.stringify({ enabled: ai }));
}

async function session(directory: string, name: string, run: (browser: Target, log: string) => Promise<void>) {
  const log = join(root, `${name}.log`);
  rmSync(log, { force: true });
  const browser = Bun.spawn([
    EXE, `--user-data-dir=${directory}`, devToolsFlag(directory),
    ...inBackground(),
  ], {
    env: {
      ...process.env, JAAL_UI_URL: "about:blank", JAAL_UI_CHECK_REWIND: "1",
      JAAL_UI_LOG: log, JAAL_AI_PROVIDER: "fake",
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `Rewind ${name}`);
  try {
    const endpoint = await waitFor("browser DevTools endpoint", 20_000, () => {
      try { return JSON.parse(devToolsHttp(directory, "/json/version")).webSocketDebuggerUrl as string; }
      catch { return undefined; }
    });
    await waitFor("jaal sidebar", 20_000, () => readLog(log).includes("gpui started"));
    await run({ id: "browser", type: "browser", url: "", title: "", webSocketDebuggerUrl: endpoint }, log);
  } finally {
    await closeDevToolsBrowser(directory);
    await Promise.race([browser.exited, sleep(7_000)]);
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

async function visit(browser: Target, directory: string, page: string, browserContextId?: string) {
  const [target] = await send<{ targetId?: string }>(browser, [{
    method: "Target.createTarget", params: { url: page, ...(browserContextId && { browserContextId, newWindow: true }) },
  }]);
  if (!target.targetId) throw new Error("Could not open a fixture tab");
  await waitFor(`fixture page ${page}`, 12_000, () =>
    hits.has(new URL(page).pathname) && pages(directory).some(item => item.id === target.targetId && item.url === page && item.title.startsWith("Rewind fixture")),
  );
  // The recorder requests its first viewport after five seconds.
  await sleep(6_000);
  return target.targetId;
}

async function proof() {
  seed(profile, true);
  await session(profile, "ai-on", async (browser, log) => {
    await waitFor("Rewind and AI settings", 12_000, () =>
      readLog(log).includes("rewind fixture: enabled=true paused=false ai=true"));
    await visit(browser, profile, url("ai-on"));
    await visit(browser, profile, url("excluded", "localhost"));
    await visit(browser, profile, url("control"));
    const baseline = await waitFor("the AI-on visit has text and a capture", 12_000, () =>
      rows().find(row => row.url === url("ai-on") && row.text && row.capture));
    record("Rewind records with AI on", true, `visit ${baseline.id} has text and a capture`);
    record("Rewind excludes a skipped site", !rows().some(row => row.url === url("excluded", "localhost")),
      "the fixture loaded, and the store has no visit for it");
  });

  using db = new Database(database(profile));
  const oldUrl = url("old");
  const old = Date.now() - 91 * day;
  const { id } = db.query<{ id: number }, [string, number, number]>(`
    INSERT INTO visits(site,url,title,started_at,ended_at,active_ms,scroll_x,scroll_y)
    VALUES ('127.0.0.1', ?, 'Expired fixture', ?, ?, 5000, 0, 0) RETURNING id
  `).get(oldUrl, old, old + 5_000)!;
  db.run("INSERT INTO visit_text(rowid,body) VALUES (?, 'expired fixture')", [id]);
  db.run("INSERT INTO visit_captures(visit,webp) VALUES (?, x'01')", [id]);
  if (!rows().some(row => row.id === id && row.text && row.capture)) throw new Error("Retention fixture was not seeded");

  seed(profile, false);
  await session(profile, "ai-off", async (browser, log) => {
    await waitFor("Rewind and AI settings", 12_000, () =>
      readLog(log).includes("rewind fixture: enabled=true paused=false ai=false"));
    await visit(browser, profile, url("ai-off"));
    await visit(browser, profile, url("departure"));
    await waitFor("the AI-off visit has text and a capture", 12_000, () =>
      rows().find(row => row.url === url("ai-off") && row.text && row.capture));
    record("Rewind records with AI off", true, "the fixture visit has text and a capture");
    const expired = rows().find(row => row.id === id);
    record("Rewind expires old content and preserves activity", !!expired && !expired.text && !expired.capture,
      "the seeded 91-day-old activity row remains, with no text or capture");
  });

  seed(profile, false, true);
  const beforePause = rows().length;
  await session(profile, "paused", async (browser, log) => {
    await waitFor("Rewind and AI settings", 12_000, () =>
      readLog(log).includes("rewind fixture: enabled=true paused=true ai=false"));
    await visit(browser, profile, url("paused"));
    await visit(browser, profile, url("paused-departure"));
    record("Pausing Rewind stops recording", rows().length === beforePause, "two fixtures loaded with no new visits");
  });

  const privateProfile = join(root, "private");
  seed(privateProfile, false);
  await session(privateProfile, "private", async (browser, log) => {
    const [context] = await send<{ browserContextId?: string }>(browser, [{ method: "Target.createBrowserContext" }]);
    const browserContextId = context.browserContextId;
    if (!browserContextId) throw new Error("Could not create a private browser context");
    const targetId = await visit(browser, privateProfile, url("private"), browserContextId);
    const [info] = await send<{ targetInfo?: { browserContextId?: string } }>(browser, [{
      method: "Target.getTargetInfo", params: { targetId },
    }]);
    if (info.targetInfo?.browserContextId !== browserContextId) throw new Error("Fixture tab escaped the private context");
    await waitFor("jaal observed the private tab", 12_000, () =>
      readLog(log).split("\n").some(line => line.startsWith("TabState(") && line.includes(url("private"))));
    const departure = url("private-departure");
    await send(pages(privateProfile).find(item => item.id === targetId), [{
      method: "Page.navigate", params: { url: departure },
    }]);
    await waitFor("jaal observed the private departure", 12_000, () =>
      readLog(log).split("\n").some(line => line.startsWith("TabState(") && line.includes(departure) && line.includes("loading: false")));
    await sleep(1_000);
    await send(browser, [{ method: "Target.disposeBrowserContext", params: { browserContextId } }]);
  });
  const stores = [...new Bun.Glob("**/rewind.sqlite").scanSync({ cwd: privateProfile })];
  record("Rewind excludes private windows", stores.length === 0, "the private visit produced no store");
}

try {
  await proof();
} catch (error) {
  record("Rewind journey", false, String(error));
} finally {
  fixture.stop(true);
}
process.exit(finish());
