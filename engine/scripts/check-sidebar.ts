// `bun engine/scripts/check-sidebar.ts`: checks the sidebar's lists in the
// real app. It drags a tab to pin it, drags tabs to reorder them, makes a
// folder from the right-click menu, makes a space with the + button, drags a
// tab onto that space, then quits and starts again and checks that every tab
// is back where it was.
//
// Needs a built engine and the UI library in out/Release, and the network.
// It never moves the pointer or takes the foreground: clicks and drags are
// posted to the sidebar's window, and the window gets a posted WM_CLOSE.
// Coordinates are the sidebar's DIPs from docs/design/jaal.html's layout,
// turned into pixels with the scale the app logs.

import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { EXE, menuPopup, children, finish, inBackground, profileDir, ps, readLog, record, sleep, stopTree, topLevel, waitFor, watchForeground } from "./accept";

const URLS = ["https://example.com/", "https://example.org/", "https://www.wikipedia.org/"];
const profile = profileDir("engine-sidebar", "check");
const log = join(profile, "..", "check-ui.log");
const file = join(profile, "Default", "jaal-sidebar.json");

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

function start(env: Record<string, string>) {
  rmSync(log, { force: true });
  const proc = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: { ...process.env, JAAL_UI_LOG: log, ...env },
    stdout: "ignore",
    stderr: "ignore",
  });
  watchers.push(watchForeground(proc.pid, "sidebar"));
  return proc;
}

/// The sidebar's window and how to turn its DIPs into its pixels.
async function sidebarOf(browser: ReturnType<typeof start>) {
  const state = await waitFor("the window's size", 30_000, () =>
    readLog(log).match(/client_height: (\d+), scale: ([\d.]+)/),
  );
  const height = Number(state[1]);
  const scale = Number(state[2]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  // The tallest of the app's child windows is the sidebar.
  const hwnd = () =>
    children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0].hwnd;
  const px = (v: number) => Math.round(v * scale);
  return {
    main,
    height,
    px,
    click: (x: number, y: number) => ps("postclick", hwnd(), px(x), px(y)),
    right: (x: number, y: number) => ps("postright", hwnd(), px(x), px(y)),
    drag: (x1: number, y1: number, x2: number, y2: number) => ps("postdrag", hwnd(), px(x1), px(y1), px(x2), px(y2)),
    key: (name: string) => ps("postkey", hwnd(), name),
  };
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

async function quit(browser: ReturnType<typeof start>, main: { hwnd: string }) {
  ps("close", main.hwnd);
  const ended = await Promise.race([browser.exited.then(() => true), sleep(20_000).then(() => false)]);
  if (!ended) stopTree(browser.pid);
  return ended;
}

const settle = () => sleep(900);
let browser = start({ JAAL_UI_URL: URLS.join("|") });
try {
  const side = await sidebarOf(browser);
  await waitFor("the three tabs", 30_000, () => (readLog(log).match(/TabInserted/g) ?? []).length >= 3);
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
  side.drag(100, TODAY_FIRST + ROW, 100, TODAY_FIRST);
  await settle();
  const moved = /TabMoved/.test(readLog(log)) && /on TodayTab/.test(readLog(log));
  record("sidebar: dragging a Today tab onto another moves it there", moved, moved ? "the engine moved the tab" : "no move in the log");

  // The pinned tab's menu: Copy link, Unpin, Add to favorites, New folder.
  side.right(100, PINNED);
  const menu = await waitFor("pinned tab menu", 5_000, () => menuPopup(side.main.hwnd));
  await settle();
  ps("postclick", menu.hwnd, side.px(100), side.px(5 + 14 + 3 * 28));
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
  const quitCleanly = await quit(browser, side.main);
  const after = JSON.stringify(layout().tabs);
  record("sidebar: closing the window keeps every tab's place", quitCleanly && before === after && layout().tabs.length === 3, after);

  // Start again with no tabs asked for: the session and the places return.
  browser = start({});
  const again = await sidebarOf(browser);
  await waitFor("the session to restore", 30_000, () => /ui: session restored, 3 tabs/.test(readLog(log)));
  await sleep(1500);
  const restored = JSON.stringify(layout().tabs);
  record("sidebar: after a restart every tab is back in its place", restored === after, restored);
  const footAgain = foot(again.height, 2);
  again.click(footAgain.space(1), footAgain.y);
  await settle();
  const active = readLog(log)
    .split(/\r?\n/)
    .filter((line) => line.startsWith("TabState") && line.includes("active: true"))
    .pop();
  record(
    "sidebar: switching to the second space shows its tab",
    /ui: space \d+/.test(readLog(log)) && (active ?? "").includes("wikipedia.org"),
    active?.slice(0, 160) ?? "no active tab",
  );
  await quit(browser, again.main);
} catch (error) {
  record("sidebar", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
for (const watcher of watchers) watcher();
process.exit(finish());
