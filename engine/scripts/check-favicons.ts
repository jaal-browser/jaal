// Two pages on one origin have different icons. Unloading the pinned tab and
// restarting leaves a saved row that can only get its icon from local history.
import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { deflateSync } from "node:zlib";
import {
  EXE, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, escapeBar, finish,
  inBackground, openLibraryFromPeek, profileDir, ps, readLog, record, sharedOverlayRequested,
  sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground,
  barWindowWidth,
} from "./accept";
import { targets as allTargets } from "./devtools";
import { DevTools } from "./daily-devtools";

function icon(red: boolean): Uint8Array {
  const chunk = (type: string, data: Uint8Array) => {
    const bytes = Buffer.concat([Buffer.from(type), data]);
    const length = Buffer.alloc(4);
    const crc = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    crc.writeUInt32BE(Bun.hash.crc32(bytes));
    return Buffer.concat([length, bytes, crc]);
  };
  const header = Buffer.from([0, 0, 0, 32, 0, 0, 0, 32, 8, 6, 0, 0, 0]);
  const pixels = Buffer.alloc(32 * (1 + 32 * 4));
  for (let y = 0; y < 32; y++) {
    for (let x = 0; x < 32; x++) {
      const inside = red ? y >= 4 && y < 28 && Math.abs(x - 15.5) < y / 2
        : Math.hypot(x - 15.5, y - 15.5) < 13;
      if (inside) pixels.set(red ? [230, 36, 62, 255] : [35, 128, 244, 255], y * 129 + 1 + 4 * x);
    }
  }
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", header),
    chunk("IDAT", deflateSync(pixels)), chunk("IEND", new Uint8Array()),
  ]);
}

const icons = { pinned: icon(true), today: icon(false), journal: icon(true) };
let pinnedRequests = 0;
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    const path = new URL(request.url).pathname;
    if (path === "/pinned" || path === "/pinned.png") pinnedRequests++;
    if (path === "/plain") {
      return new Response("<!doctype html><title>No favicon</title>", { headers: { "Content-Type": "text/html" } });
    }
    for (const [page, png] of Object.entries(icons)) {
      if (path === `/${page}.png`) return new Response(png, { headers: { "Content-Type": "image/png" } });
      if (path === `/${page}`) {
        return new Response(`<!doctype html><title>${page}</title><link rel="icon" href="/${page}.png" sizes="32x32">`, {
          headers: { "Content-Type": "text/html" },
        });
      }
    }
    return new Response(null, { status: 404 });
  },
});
const pinned = new URL("pinned", server.url).href;
const today = new URL("today", server.url).href;
const journal = new URL("journal", server.url).href;
const plain = new URL("plain", server.url).href;
const profile = profileDir("engine-favicons", "check");
const sidebarFile = join(profile, "Default", "jaal-sidebar.json");
const shared = sharedOverlayRequested();
const browsers: ReturnType<typeof start>[] = [];
const watchers: (() => void)[] = [];

function start(theme: "light" | "dark") {
  const log = join(profile, "..", `${theme}-ui.log`);
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: {
      ...process.env, JAAL_UI_LOG: log, JAAL_UI_THEME: theme,
      JAAL_UI_TRACE_FAVICONS: "1",
      JAAL_UI_URL: theme === "light" ? "about:blank" : "",
    },
    stdout: "ignore",
    stderr: "ignore",
  });
  watchers.push(watchForeground(browser.pid, `favicons (${theme})`));
  return { browser, log };
}

type Run = ReturnType<typeof start>;
const mainWindow = (run: Run) => topLevel(run.browser.pid).find((w) => w.owner === "0");
const targets = () => allTargets(profile);

async function sidebar(run: Run) {
  const main = await waitFor("the browser window", 15_000, () => mainWindow(run));
  return waitFor("the sidebar", 15_000, () => shared
    ? sharedRegion(main.hwnd, run.log, "sidebar")
    : children(main.hwnd).filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0]);
}

async function realIcon(run: Run, url: string, source: "tab" | "history") {
  await waitFor(`a real ${source} favicon for ${url}`, 15_000, () =>
    readLog(run.log).split(/\r?\n/).includes(`ui: favicon ${source} ${url}`));
  record(`favicons: ${source} supplied a real icon`, true, url);
}

async function openFixtures(run: Run) {
  await sidebar(run);
  const url = await waitFor("the DevTools endpoint", 15_000, () => {
    try { return JSON.parse(devToolsHttp(profile, "/json/version")).webSocketDebuggerUrl as string; }
    catch { return undefined; }
  });
  const cdp = await DevTools.connect(url);
  try {
    const blank = (await cdp.pages()).find((page) => page.url === "about:blank");
    if (!blank) throw new Error("Missing the launch tab");
    for (const page of [plain, journal, today, pinned]) {
      await cdp.send("Target.createTarget", { url: page, background: true });
      await waitFor(`the fixture ${page}`, 15_000, () =>
        readLog(run.log).split(/\r?\n/).some((line) =>
          line.startsWith("TabState") && line.includes(`url: "${page}"`) &&
            line.includes("loading: false") && !line.includes('title: ""'),
        ),
      );
    }
    await cdp.send("Target.closeTarget", { targetId: blank.targetId });
    await waitFor("the launch tab to close", 10_000, () => !targets().some((target) => target.id === blank.targetId));
  } finally {
    cdp.close();
  }
}

async function screenshot(run: Run, theme: string) {
  const side = await sidebar(run);
  const png = join(profile, "..", `sidebar-${theme}.png`);
  // Let GPUI paint the invalidated image before asking Windows for the frame.
  await sleep(500);
  ps("print", side.hwnd, png);
  record(`favicons: captured the ${theme} sidebar`, existsSync(png), png);
}

async function rendered(run: Run, surface: string, kind: "image" | "globe", url: string) {
  const prefix = `ui: favicon rendered ${surface} `;
  await waitFor(`the ${surface} to render a ${kind} for ${url}`, 15_000, () =>
    readLog(run.log).split(/\r?\n/).includes(`${prefix}${kind} ${url}`),
  );
  const usesOnlyIcons = readLog(run.log).split(/\r?\n/)
    .filter((line) => line.startsWith(prefix) && line.endsWith(` ${url}`))
    .every((line) => line === `${prefix}image ${url}` || line === `${prefix}globe ${url}`);
  record(`favicons: the ${surface} renders the ${kind} with no letter fallback`, usesOnlyIcons, url);
}

async function composerAndLibrary(run: Run, theme: string) {
  const side = await sidebar(run);
  const main = await waitFor("the browser window", 10_000, () => mainWindow(run));
  const size = await waitFor("the sidebar scale", 10_000, () => readLog(run.log).match(/client_height: (\d+), scale: ([\d.]+)/));
  const height = Number(size[1]);
  const scale = Number(size[2]);
  const px = (value: number) => Math.round(value * scale);
  const views = () => children(main.hwnd).filter((view) => view.visible && view.className === "Zed::Window");
  const capture = async (name: string) => {
    await sleep(500);
    const png = join(profile, "..", `${name}-${theme}.png`);
    ps("print", main.hwnd, png);
    record(`favicons: captured the ${theme} ${name}`, existsSync(png), png);
  };

  // The pin adds one row before New tab.
  ps("postclick", side.hwnd, px(68), px(192));
  const bar = await waitFor("the composer", 10_000, () => shared
    ? sharedRegion(main.hwnd, run.log, "command-bar")
    : views().find((view) => Math.abs(view.rect.right - view.rect.left - barWindowWidth(run.log, scale)) < 4),
  );
  // Match the open tab by title so the favicon stays in the results.
  ps("postchars", bar.hwnd, "today");
  await waitFor("Chrome's completed suggestions for today", 10_000, () =>
    readLog(run.log).includes('ui: suggestions for "today"'),
  );
  await rendered(run, "composer-row", "image", today);
  await capture("composer");
  await escapeBar(bar.hwnd, run.log);
  await waitFor("the composer to close", 10_000, () => readLog(run.log).includes("ui: command bar closed"));

  ps("postclick", side.hwnd, px(30), px(height - 21));
  await openLibraryFromPeek(main.hwnd, run.log, scale, shared);
  const library = await waitFor("the Library", 10_000, () => shared
    ? sharedRegion(main.hwnd, run.log, "library")
    : views().find((view) => view.hwnd !== side.hwnd && view.rect.left >= side.rect.right - 2),
  );
  await rendered(run, "library", "image", journal);
  await capture("library");
  ps("postkey", library.hwnd, "esc");
  await waitFor("the Library to close", 10_000, () => readLog(run.log).includes("ui: library closed"));
}

try {
  const light = start("light");
  browsers.push(light);
  await openFixtures(light);
  await realIcon(light, pinned, "tab");
  await realIcon(light, today, "tab");
  await realIcon(light, journal, "tab");
  const side = await sidebar(light);
  const [, scale] = await waitFor("the sidebar scale", 10_000, () => readLog(light.log).match(/scale: ([\d.]+)/));
  const px = (v: number) => Math.round(v * Number(scale));
  // Same sidebar positions as check-sidebar.ts on a fresh profile.
  ps("postdrag", side.hwnd, px(100), px(192), px(100), px(101));
  await waitFor("the first page to be pinned", 10_000, () =>
    existsSync(sidebarFile) && JSON.parse(readFileSync(sidebarFile, "utf8"))
      .spaces.some((space: { pinned: { url?: string }[] }) => space.pinned.some((item) => item.url === pinned)));
  const journalTab = await waitFor("the page that will go to the Library", 10_000, () => targets().find((t) => t.type === "page" && t.url === journal));
  devToolsHttp(profile, `/json/close/${journalTab.id}`);
  await rendered(light, "pinned", "image", pinned);
  await rendered(light, "today", "globe", plain);
  await screenshot(light, "light");
  await composerAndLibrary(light, "light");

  // The Unload action keeps the saved pin available after its live tab closes.
  const pinnedRow = 130;
  ps("postright", side.hwnd, px(100), px(pinnedRow));
  await sleep(500);
  ps("postclick", side.hwnd, px(100), px(pinnedRow + 5 + 4 * 28 + 9 + 14));
  await waitFor("the pinned tab to unload", 10_000, () =>
    readLog(light.log).includes("ui: menu UnloadTab") &&
    targets().some((t) => t.url === today) && !targets().some((t) => t.url === pinned),
  );
  const main = await waitFor("the first browser window", 10_000, () => mainWindow(light));
  ps("close", main.hwnd);
  await waitFor("the first browser window to close", 10_000, () => !mainWindow(light));
  await closeDevToolsBrowser(profile);
  await Promise.race([light.browser.exited, sleep(20_000).then(() => { throw new Error("first browser did not quit"); })]);

  const requestsBeforeRestart = pinnedRequests;
  const dark = start("dark");
  browsers.push(dark);
  await realIcon(dark, pinned, "history");
  await realIcon(dark, today, "tab");
  await rendered(dark, "pinned", "image", pinned);
  await rendered(dark, "today", "globe", plain);
  await screenshot(dark, "dark");
  await composerAndLibrary(dark, "dark");
  record("favicons: the pinned page stays closed on restart", !targets().some((t) => t.url === pinned), pinned);
  record("favicons: the saved icon needs no request to its site", pinnedRequests === requestsBeforeRestart, pinned);
} catch (error) {
  record("favicon browser check completed", false, String(error));
} finally {
  for (const { browser } of browsers) {
    if (browser.exitCode === null) {
      await closeDevToolsBrowser(profile);
      await Promise.race([browser.exited, sleep(5_000)]);
      if (browser.exitCode === null) stopTree(browser.pid);
      await browser.exited;
    }
  }
  for (const watch of watchers) watch();
  server.stop(true);
}
process.exit(finish());
