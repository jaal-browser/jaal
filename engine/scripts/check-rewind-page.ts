// `bun engine/scripts/check-rewind-page.ts`: Library › Rewind on a real
// browser. With Rewind on, it visits a few local pages, opens the Library's
// Rewind, reads the day, then finds one page by a word from its text.
// Saves the page in light and dark at three widths next to the profile.
//
// Needs a built engine and the UI library in out/Release. Input is posted
// to the browser's own windows; it never takes the pointer or foreground.

import { Database } from "bun:sqlite";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground,
  openLibraryFromPeek, profileDir, ps, readLog, record, sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { pages, send, type Target } from "./devtools";

const root = profileDir("engine-rewind-page", "check");
const host = "127.0.0.1";
const PAGES: Record<string, [string, string]> = {
  lighthouse: ["Harbor lighthouses", "The harbor lighthouse at Pemaquid Point turns its lens every ten seconds."],
  pangolin: ["Pangolin scales", "A pangolin rolls into a ball, and its keratin scales overlap like roof tiles."],
  rosin: ["Violin rosin", "Rosin on the bow hair gives the string something to grip as the bow moves."],
  departure: ["Last page", "Leaving the last fixture ends the visit before it."],
};
const fixture = Bun.serve({
  hostname: host,
  port: 0,
  fetch(request) {
    const name = new URL(request.url).pathname.slice(1);
    const [title, text] = PAGES[name] ?? ["Missing", "No such fixture"];
    return new Response(
      `<!doctype html><title>${title}</title><body style="font:18px system-ui;margin:48px">` +
        `<h1>${title}</h1><p>${text}</p></body>`,
      { headers: { "content-type": "text/html" } },
    );
  },
});
const url = (name: string) => `http://${host}:${fixture.port}/${name}`;
const WIDTHS = [1366, 1100, 900];

function recorded(profile: string): { url: string; text: number }[] {
  const file = join(profile, "Default", "jaal-rewind", "rewind.sqlite");
  if (!existsSync(file)) return [];
  using db = new Database(file, { readonly: true });
  db.exec("PRAGMA busy_timeout = 1000");
  return db.query<{ url: string; text: number }, []>(
    "SELECT url, EXISTS(SELECT 1 FROM visit_text WHERE rowid=v.id) AS text FROM visits v",
  ).all();
}

async function visitAll(browser: Target, profile: string) {
  for (const name of Object.keys(PAGES)) {
    await send(browser, [{ method: "Target.createTarget", params: { url: url(name) } }]);
    await waitFor(`the ${name} page`, 12_000, () => pages(profile).some((page) => page.url === url(name)));
    // The recorder takes its picture of a page after five seconds.
    await sleep(6_000);
  }
}

async function run(theme: "light" | "dark") {
  const profile = join(root, theme);
  rmSync(profile, { recursive: true, force: true });
  mkdirSync(join(profile, "Default"), { recursive: true });
  writeFileSync(join(profile, "Default", "jaal-settings.json"), JSON.stringify({
    rewind: { enabled: true, index_text: true, save_capture: true, skipped_sites: [] },
  }));
  const log = join(root, `${theme}.log`);
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: { ...process.env, JAAL_UI_URL: "about:blank", JAAL_UI_LOG: log, JAAL_UI_THEME: theme, JAAL_UI_CHECK_REWIND: "1" },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `Rewind page ${theme}`);
  try {
    const endpoint = await waitFor("the DevTools endpoint", 30_000, () => {
      try { return JSON.parse(devToolsHttp(profile, "/json/version")).webSocketDebuggerUrl as string; }
      catch { return undefined; }
    });
    const main = await waitFor("the browser window", 30_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
    ps("place", main.hwnd, 40, 40, WIDTHS[0], 768);
    await visitAll({ id: "browser", type: "browser", url: "", title: "", webSocketDebuggerUrl: endpoint }, profile);
    const kept = await waitFor("the visits with their text", 15_000, () => {
      const rows = recorded(profile);
      return ["lighthouse", "pangolin", "rosin"].every((name) => rows.some((row) => row.url === url(name) && row.text)) && rows;
    }).catch(() => recorded(profile));
    record(`rewind page (${theme}): Rewind kept the pages it visited, with their text`, kept.filter((row) => row.text).length >= 3,
      `${kept.length} visits`);

    const scale = Number((await waitFor("the scale", 10_000, () => [...readLog(log).matchAll(/scale: ([\d.]+)/g)].at(-1)))[1]);
    const height = Number([...readLog(log).matchAll(/client_height: (\d+)/g)].at(-1)?.[1] ?? 768 / scale);
    const px = (value: number) => Math.round(value * scale);
    const views = () => children(main.hwnd).filter((view) => view.visible && view.className === "Zed::Window");
    const sidebar = views().sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0];
    // The Library button opens the peek; its Open Library opens the Library.
    ps("postclick", sidebar.hwnd, px(10 + 6 + 14), px(height - 21));
    await openLibraryFromPeek(main.hwnd, log, scale, false);
    await waitFor("the Library", 10_000, () => readLog(log).includes("ui: library opened"));
    const library = await waitFor("the Library window", 5_000, () =>
      views().find((view) => view.hwnd !== sidebar.hwnd && view.rect.left >= sidebar.rect.right - 2));
    const section = await waitFor("where Rewind is", 5_000, () =>
      [...readLog(log).matchAll(/ui: library section Rewind (\d+) (\d+)/g)].at(-1));
    const readBefore = readLog(log).length;
    ps("postclick", library.hwnd, Number(section[1]), Number(section[2]));
    const day = await waitFor("Rewind to read today", 10_000, () =>
      readLog(log).slice(readBefore).match(/ui: rewind day read, (\d+) visits/)).catch(() => undefined);
    record(`rewind page (${theme}): the Library's Rewind reads today`, Number(day?.[1] ?? 0) >= 3,
      day ? `${day[1]} visits` : "no day read");
    for (const width of WIDTHS) {
      ps("place", main.hwnd, 40, 40, width, 768);
      await sleep(900);
      const shot = join(root, `rewind-${theme}-${width}.png`);
      ps("print", main.hwnd, shot);
      record(`rewind page (${theme}): saved the day at ${width}`, existsSync(shot), shot);
    }
    ps("place", main.hwnd, 40, 40, WIDTHS[0], 768);
    await sleep(900);

    const search = await waitFor("where the search is", 5_000, () =>
      [...readLog(log).matchAll(/ui: library section Search (\d+) (\d+)/g)].at(-1));
    ps("postclick", library.hwnd, Number(search[1]), Number(search[2]));
    await sleep(300);
    const searchBefore = readLog(log).length;
    ps("postchars", library.hwnd, "lighthouse");
    const found = await waitFor("Rewind's search", 10_000, () =>
      [...readLog(log).slice(searchBefore).matchAll(/ui: rewind search found (\d+), first (\S+)/g)].at(-1)).catch(() => undefined);
    record(`rewind page (${theme}): a word from a page's text finds that page`,
      found?.[1] === "1" && found[2] === url("lighthouse"), found ? `${found[1]} found, first ${found[2]}` : "no search");
    await sleep(500);
    const shot = join(root, `rewind-${theme}-search.png`);
    ps("print", main.hwnd, shot);
    record(`rewind page (${theme}): saved the search`, existsSync(shot), shot);
  } catch (error) {
    record(`rewind page (${theme})`, false, String(error instanceof Error ? error.message : error));
  } finally {
    await closeDevToolsBrowser(profile);
    await Promise.race([browser.exited, sleep(7_000)]);
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  await run("light");
  await run("dark");
} finally {
  fixture.stop(true);
}
process.exit(finish());
