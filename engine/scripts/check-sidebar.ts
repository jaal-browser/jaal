// `bun engine/scripts/check-sidebar.ts`: checks the sidebar's lists in the
// real app. It drags a tab to pin it, drags tabs to reorder them, makes a
// folder from the right-click menu, makes a space with the + button, drags a
// tab onto that space, then quits and starts again and checks that every tab
// is back where it was.
//
// Needs a built engine and the UI library in out/Release.
// It never moves the pointer or takes the foreground: clicks and drags are
// posted to the sidebar's window, and the window gets a posted WM_CLOSE.
// Coordinates are the sidebar's DIPs from docs/design/jaal.html's layout,
// turned into pixels with the scale the app logs.

import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { EXE, barWindowWidth, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground, profileDir, ps, readLog, record, sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground } from "./accept";
import { DevTools } from "./daily-devtools";

const profile = profileDir("engine-sidebar", "check");
const log = join(profile, "..", "check-ui.log");
const file = join(profile, "Default", "jaal-sidebar.json");
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    const title = new URL(request.url).pathname.slice(1);
    return new Response(
      `<!doctype html><title>${title}</title><a style="display:block;padding:50px" target="_blank" href="/linked">Open linked tab</a>` +
        `<a style="display:block;padding:50px" href="/linked-2">Second link</a>`,
      { headers: { "Content-Type": "text/html" } },
    );
  },
});
const URLS = ["example.com", "example.org", "wikipedia.org"].map((path) => new URL(path, fixture.url).href);
const [first, second, linked, linked2] = ["first", "second", "linked", "linked-2"].map((path) => new URL(path, fixture.url).href);

type Place = { kind: "favorite" | "pinned" | "today"; id: number };
type Node = { kind: "item" | "folder"; id: number; url?: string; title: string; children?: Node[] };
type Layout = { spaces: { id: number; name: string; pinned: Node[] }[]; active_space: number; tabs: Place[] };
const layout = (): Layout => JSON.parse(readFileSync(file, "utf8"));

// Rows in the sidebar, in DIPs, on a fresh profile with three Today tabs:
// the space's label, Today, New tab, then the tabs 36 DIPs apart. An empty
// pinned list takes no room; a tab dropped on the space's label is pinned.
// Once one is, its row sits under the label and Today moves down by a row.
const LABEL = 101;
const TODAY_FIRST_UNPINNED = 192;
const PINNED = 130;
const TODAY_FIRST = 226;
const ROW = 36;

/// One foreground watch per browser this check starts.
const watchers: (() => void)[] = [];

function start(env: Record<string, string>, dir = profile, logPath = log, devTools = false) {
  rmSync(logPath, { force: true });
  const proc = Bun.spawn([EXE, `--user-data-dir=${dir}`, "--enable-logging=stderr", ...(devTools ? [devToolsFlag(dir)] : []), ...inBackground()], {
    env: { ...process.env, JAAL_UI_LOG: logPath, ...env },
    stdout: "ignore",
    stderr: "inherit",
  });
  watchers.push(watchForeground(proc.pid, "sidebar"));
  return proc;
}

/// The sidebar's window and how to turn its DIPs into its pixels.
async function sidebarOf(browser: ReturnType<typeof start>, uiLog = log) {
  const state = await waitFor("the window's size", 30_000, () =>
    readLog(uiLog).match(/client_height: (\d+), scale: ([\d.]+)/),
  );
  const height = Number(state[1]);
  const scale = Number(state[2]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  // The tallest of the app's windows; menus draw inside it.
  const hwnd = () =>
    children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0].hwnd;
  const px = (v: number) => Math.round(v * scale);
  return {
    main,
    height,
    scale,
    click: (x: number, y: number) => ps("postclick", hwnd(), px(x), px(y)),
    right: (x: number, y: number) => ps("postright", hwnd(), px(x), px(y)),
    drag: (x1: number, y1: number, x2: number, y2: number) => ps("postdrag", hwnd(), px(x1), px(y1), px(x2), px(y2)),
    key: (name: string) => ps("postkey", hwnd(), name),
  };
}

// Replay Chromium's insert, move and close events to read the native order.
function nativeTabs(uiLog = log) {
  const order: string[] = [];
  const urls = new Map<string, string>();
  for (const line of readLog(uiLog).split(/\r?\n/)) {
    const tab = line.match(/tab: Tab\(jaal_handle \{ ([^}]+) \}\)/)?.[1];
    if (!tab) continue;
    if (line.startsWith("TabInserted") || line.startsWith("TabState")) {
      const url = line.match(/, url: "([^"]*)"/)?.[1];
      if (url) urls.set(tab, url);
    }
    if (line.startsWith("TabInserted")) {
      order.splice(Number(line.match(/index: Some\((\d+)\)/)?.[1] ?? order.length), 0, tab);
    } else if (line.startsWith("TabMoved")) {
      const from = order.indexOf(tab);
      const index = line.match(/index: (\d+)/)?.[1];
      if (from !== -1 && index !== undefined) {
        order.splice(from, 1);
        order.splice(Number(index), 0, tab);
      }
    } else if (line.startsWith("TabRemoved")) {
      const from = order.indexOf(tab);
      if (from !== -1) order.splice(from, 1);
    }
  }
  return order.map((tab) => urls.get(tab));
}

const activeUrl = (uiLog: string) => readLog(uiLog).split(/\r?\n/).findLast(
  (line) => line.startsWith("TabState") && line.includes("active: true"),
)?.match(/, url: "([^"]*)"/)?.[1];

async function connectToBrowser(dir: string) {
  const ws = await waitFor("the DevTools endpoint", 15_000, () => {
    try { return JSON.parse(devToolsHttp(dir, "/json/version")).webSocketDebuggerUrl as string; }
    catch { return undefined; }
  });
  return DevTools.connect(ws);
}

async function seedRestorePages(side: Awaited<ReturnType<typeof sidebarOf>>) {
  const cdp = await connectToBrowser(profile);
  try {
    const blank = (await cdp.pages()).find((page) => page.url === "about:blank");
    if (!blank) throw new Error("Missing the launch tab");
    // Open the fixtures after Chromium is ready. Require committed pages
    // before testing restore, because provisional URLs don't enter a session.
    for (const url of URLS.toReversed()) {
      await cdp.send("Target.createTarget", { url, background: true });
      const title = new URL(url).pathname.slice(1);
      await waitFor(`the committed page ${title}`, 25_000, () =>
        readLog(log).split(/\r?\n/).some((line) =>
          line.startsWith("TabState") && line.includes(`url: "${url}"`) &&
            line.includes(`title: "${title}"`) && line.includes("loading: false"),
        ),
      );
    }
    await cdp.send("Target.closeTarget", { targetId: blank.targetId });
    await waitFor("the three fixture tabs in order", 8_000, () => JSON.stringify(nativeTabs()) === JSON.stringify(URLS));
    side.click(100, TODAY_FIRST_UNPINNED);
    await waitFor("the first fixture tab to be active", 8_000, () => activeUrl(log) === URLS[0]);
  } finally {
    cdp.close();
  }
}

async function checkNewTabs(side: Awaited<ReturnType<typeof sidebarOf>>, dir: string, uiLog: string) {
  const cdp = await connectToBrowser(dir);
  try {
    const pageFor = async (url: string) => {
      const target = await waitFor(`the page at ${url}`, 12_000, () =>
        (JSON.parse(devToolsHttp(dir, "/json")) as { id: string; type: string; url: string }[])
          .find((page) => page.type === "page" && page.url === url),
      );
      return cdp.page(target.id);
    };
    const open = async (opener: string, url: string) => {
      const page = await pageFor(opener);
      await page.key("t", 0x54, 2);
      await page.detach();
      const bar = await waitFor("the composer opened by Ctrl+T", 8_000, () =>
        sharedOverlayRequested()
          ? sharedRegion(side.main.hwnd, uiLog, "command-bar")
          : children(side.main.hwnd).find((child) => child.visible && child.className === "Zed::Window" &&
            Math.abs(child.rect.right - child.rect.left - barWindowWidth(uiLog, side.scale)) < 4),
      );
      ps("postchars", bar.hwnd, url);
      ps("postkey", bar.hwnd, "enter");
      await waitFor(`the active tab at ${url}`, 12_000, () => activeUrl(uiLog) === url);
    };
    await waitFor("the three launch tabs", 15_000, () =>
      JSON.stringify(nativeTabs(uiLog)) === JSON.stringify(URLS),
    );
    await open(URLS[0], first);
    await open(first, second);
    const expected = [second, first, ...URLS];
    await waitFor("both new tabs at the top of the native strip", 8_000, () =>
      JSON.stringify(nativeTabs(uiLog)) === JSON.stringify(expected),
    );
    const front = await pageFor(second);
    await front.key("Tab", 0x09, 2);
    await front.detach();
    await waitFor("Ctrl+Tab selects the first new tab", 8_000, () => activeUrl(uiLog) === first);
    side.click(100, TODAY_FIRST_UNPINNED);
    await waitFor("the first Today row selects the second new tab", 8_000, () => activeUrl(uiLog) === second);
    side.click(100, TODAY_FIRST_UNPINNED + ROW);
    await waitFor("the second Today row selects the first new tab", 8_000, () => activeUrl(uiLog) === first);
    record("sidebar: Ctrl+T twice puts both tabs first, newest first, and Ctrl+Tab follows that order", true, nativeTabs(uiLog).join(", "));

    // A link opened in a new tab goes right under the tab it came from.
    const openLink = await pageFor(first);
    await openLink.click(50, 50);
    await openLink.detach();
    await waitFor("the linked tab to become active, right under its opener", 12_000, () =>
      JSON.stringify(nativeTabs(uiLog).slice(0, 3)) === JSON.stringify([second, first, linked]) && activeUrl(uiLog) === linked,
    );
    side.click(100, TODAY_FIRST_UNPINNED + ROW);
    await waitFor("the second Today row selects the opener", 8_000, () => activeUrl(uiLog) === first);
    side.click(100, TODAY_FIRST_UNPINNED + 2 * ROW);
    await waitFor("the third Today row selects the linked page", 8_000, () => activeUrl(uiLog) === linked);
    record("sidebar: a target=_blank link opens right under its opener in Today and the native strip", true, nativeTabs(uiLog).join(", "));

    // Two links middle-clicked from the top tab open behind it, in order.
    side.click(100, TODAY_FIRST_UNPINNED);
    await waitFor("the first Today row selects the second new tab", 8_000, () => activeUrl(uiLog) === second);
    const opener = await pageFor(second);
    for (const y of [50, 170]) {
      for (const type of ["mousePressed", "mouseReleased"]) {
        await opener.send("Input.dispatchMouseEvent", { type, x: 50, y, button: "middle", buttons: type === "mousePressed" ? 4 : 0, clickCount: 1 });
      }
      await sleep(400);
    }
    await opener.detach();
    const under = [second, linked, linked2, first, linked];
    await waitFor("both links under their opener, in the order they were opened", 12_000, () =>
      JSON.stringify(nativeTabs(uiLog).slice(0, 5)) === JSON.stringify(under),
    );
    side.click(100, TODAY_FIRST_UNPINNED + 2 * ROW);
    await waitFor("the third Today row selects the second link", 8_000, () => activeUrl(uiLog) === linked2);
    side.click(100, TODAY_FIRST_UNPINNED + 3 * ROW);
    await waitFor("the fourth Today row selects the first new tab", 8_000, () => activeUrl(uiLog) === first);
    record("sidebar: links middle-clicked from a tab keep their order under it", true, nativeTabs(uiLog).join(", "));
  } finally {
    cdp.close();
  }
}

/// The space buttons sit centered between the downloads button at the 42
/// DIP foot's left end and the + at its right end, both 24 wide; spaces are
/// 28 wide with 2 between them.
const foot = (height: number, spaces: number) => {
  const y = height - 21;
  const inner = 236 - 20 - 12;
  const icons = spaces * 28 + (spaces - 1) * 2;
  const spacer = (inner - 24 - 24 - icons) / 2;
  return {
    y,
    space: (index: number) => 10 + 6 + 24 + spacer + index * 30 + 14,
    plus: 10 + 6 + inner - 12,
  };
};

async function quit(browser: ReturnType<typeof start>, main: { hwnd: string }, debugProfile?: string) {
  ps("close", main.hwnd);
  if (debugProfile) {
    await waitFor("the browser window to close", 10_000, () => !topLevel(browser.pid).some((w) => w.hwnd === main.hwnd));
    await closeDevToolsBrowser(debugProfile);
  }
  const ended = await Promise.race([browser.exited.then(() => true), sleep(20_000).then(() => false)]);
  if (!ended) stopTree(browser.pid);
  return ended;
}

const settle = () => sleep(900);
let browser = start({ JAAL_UI_URL: "about:blank" }, profile, log, true);
try {
  const side = await sidebarOf(browser);
  await seedRestorePages(side);
  await sleep(3000);

  side.drag(100, TODAY_FIRST_UNPINNED, 100, LABEL);
  await settle();
  let pinned = existsSync(file) ? layout().spaces[0].pinned : [];
  record(
    "sidebar: dragging a tab onto the space's name pins it",
    pinned.length === 1 && pinned[0].url === URLS[0],
    `pinned: ${JSON.stringify(pinned.map((node) => node.url ?? node.title))}`,
  );

  // Today is now example.org then Wikipedia; drag Wikipedia above.
  const beforeDrag = readLog(log).length;
  side.drag(100, TODAY_FIRST + ROW, 100, TODAY_FIRST);
  await settle();
  const moved = /TabMoved/.test(readLog(log).slice(beforeDrag)) && /on TodayTab/.test(readLog(log).slice(beforeDrag));
  record("sidebar: dragging a Today tab onto another moves it there", moved, moved ? "the engine moved the tab" : "no move in the log");

  // The pinned tab's menu: Copy link, Unpin, Add to favorites, New folder.
  side.right(100, PINNED);
  await settle();
  side.click(100, PINNED + 5 + 14 + 3 * 28);
  await settle();
  pinned = layout().spaces[0].pinned;
  record(
    "sidebar: New folder in a pinned tab's menu adds a folder before it",
    pinned.length === 2 && pinned[0].kind === "folder" && pinned[1].url === URLS[0],
    `pinned: ${JSON.stringify(pinned.map((node) => node.kind))}`,
  );

  // The + makes a space and opens its editor; Enter in its name keeps it.
  let bottom = foot(side.height, 1);
  side.click(bottom.plus, bottom.y);
  await settle();
  side.key("enter");
  await settle();
  const spaces = layout().spaces;
  record("sidebar: the + makes a space", spaces.length === 2, `spaces: ${spaces.map((space) => space.name).join(", ")}`);

  // Back to the first space, and its first Today tab (Wikipedia) onto the
  // second space's button. The folder added a row above Today.
  bottom = foot(side.height, 2);
  side.click(bottom.space(0), bottom.y);
  await settle();
  side.drag(100, TODAY_FIRST + ROW, bottom.space(1), bottom.y);
  await settle();
  const second = spaces[1].id;
  const places = layout().tabs;
  record(
    "sidebar: dragging a tab onto a space moves it there",
    places.some((place) => place.kind === "today" && place.id === second),
    `places: ${JSON.stringify(places)}`,
  );

  const before = JSON.stringify(layout().tabs);
  const savedOrder = nativeTabs();
  const quitCleanly = await quit(browser, side.main, profile);
  const after = JSON.stringify(layout().tabs);
  record("sidebar: closing the window keeps every tab's place", quitCleanly && before === after && layout().tabs.length === 3, after);

  // Start again with no tabs asked for: the session and the places return.
  const restoreLog = join(profile, "..", "restored-ui.log");
  browser = start({}, profile, restoreLog);
  const again = await sidebarOf(browser, restoreLog);
  await waitFor("the session to restore", 30_000, () => /ui: session restored, 3 tabs/.test(readLog(restoreLog)));
  await sleep(1500);
  const restored = JSON.stringify(layout().tabs);
  record("sidebar: after a restart every tab is back in its place", restored === after, restored);
  const restoredOrder = nativeTabs(restoreLog);
  record("sidebar: a restored session keeps the saved tab order",
    savedOrder.length === 3 && JSON.stringify(restoredOrder) === JSON.stringify(savedOrder),
    restoredOrder.join(", "));
  const footAgain = foot(again.height, 2);
  again.click(footAgain.space(1), footAgain.y);
  await settle();
  const active = readLog(restoreLog)
    .split(/\r?\n/)
    .filter((line) => line.startsWith("TabState") && line.includes("active: true"))
    .pop();
  record(
    "sidebar: switching to the second space shows its tab",
    /ui: space \d+/.test(readLog(restoreLog)) && (active ?? "").includes("wikipedia.org"),
    active?.slice(0, 160) ?? "no active tab",
  );
  await quit(browser, again.main);

  // Use a separate profile for the creation journey so its DevTools session
  // and closed tabs do not affect the session restore above.
  const newProfile = profileDir("engine-sidebar-new-tabs", "check");
  const newLog = join(newProfile, "..", "check-ui.log");
  browser = start({ JAAL_UI_URL: URLS.join("|") }, newProfile, newLog, true);
  const fresh = await sidebarOf(browser, newLog);
  await checkNewTabs(fresh, newProfile, newLog);
  await quit(browser, fresh.main, newProfile);
} catch (error) {
  record("sidebar", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
  fixture.stop(true);
}
for (const watcher of watchers) watcher();
process.exit(finish());
