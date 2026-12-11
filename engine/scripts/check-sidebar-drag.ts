// `bun engine/scripts/check-sidebar-drag.ts`: checks dragging, selecting and
// the fixed favorites in the real app, in light and dark. It reorders Today
// by dragging, drags a tab into a folder, Ctrl+clicks three tabs and makes a
// folder of them from their menu, then opens a long folder and scrolls the
// lists to check that the favorites stay where they were.
//
// Pages come from a local server. The profile starts with one favorite and a
// closed folder of 24 pages, so the list can grow long without opening tabs.
// Clicks, drags and wheel turns are posted to the sidebar's window: the
// pointer, the keyboard and the foreground stay the developer's.

import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { EXE, children, finish, inBackground, profileDir, ps, readLog, record, sleep, stopTree, topLevel, waitFor, watchForeground } from "./accept";

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: (request) => {
    const name = new URL(request.url).pathname.slice(1) || "home";
    return new Response(`<title>Page ${name}</title><body>${name}</body>`, { headers: { "Content-Type": "text/html" } });
  },
});
const page = (name: string) => new URL(`/${name}`, server.url).href;
const TODAY = ["a", "b", "c", "d"].map(page);
const root = profileDir("engine-sidebar-drag", "check");

type Node = { kind: "item" | "folder"; id: number; url?: string; title: string; open?: boolean; children?: Node[] };
type Layout = { favorites: { url: string }[]; spaces: { pinned: Node[] }[] };

// The sidebar in DIPs, 236 wide, with one row of favorites: the lists start
// 64 DIPs lower than with none (10 above the 52 DIP tiles, 2 below).
const X = 100;
const LABEL = 165;
const READING = 194;
const TODAY_FIRST = 290;
const ROW = 36;

/// The first entry of a menu opened at `y`: 5 DIPs of padding, 28 DIP rows.
const firstEntry = (y: number) => y + 5 + 14;

function seed(profile: string) {
  const items: Node[] = Array.from({ length: 24 }, (_, index) => ({
    kind: "item",
    id: 10 + index,
    url: page(`reading-${index + 1}`),
    title: `Reading ${index + 1}`,
  }));
  const layout = {
    version: 1,
    next_id: 100,
    favorites: [{ id: 2, url: page("favorite"), title: "Favorite" }],
    spaces: [
      {
        id: 1,
        name: "Personal",
        icon: "planet:ring",
        pinned: [{ kind: "folder", id: 3, title: "Reading", open: false, children: items, color: "blue" }],
      },
    ],
    active_space: 1,
    tabs: [],
    sidebar_width: 236,
  };
  mkdirSync(join(profile, "Default"), { recursive: true });
  writeFileSync(join(profile, "Default", "jaal-sidebar.json"), JSON.stringify(layout, null, 2));
}

async function check(theme: "light" | "dark") {
  const profile = join(root, theme);
  const log = join(root, `${theme}-ui.log`);
  const file = join(profile, "Default", "jaal-sidebar.json");
  const layout = (): Layout => JSON.parse(readFileSync(file, "utf8"));
  const pinned = () => layout().spaces[0].pinned;
  const folder = () => pinned().find((node) => node.kind === "folder" && node.id !== 3);
  const reading = () => pinned().find((node) => node.id === 3);
  seed(profile);
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: { ...process.env, JAAL_UI_THEME: theme, JAAL_UI_URL: TODAY.join("|"), JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `sidebar drag (${theme})`);
  const name = (what: string) => `sidebar drag (${theme}): ${what}`;
  try {
    const state = await waitFor("the window's size", 30_000, () => readLog(log).match(/client_height: (\d+), scale: ([\d.]+)/));
    const scale = Number(state[2]);
    const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
    const hwnd = () =>
      children(main.hwnd)
        .filter((c) => c.visible && c.className === "Zed::Window")
        .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0].hwnd;
    const px = (v: number) => Math.round(v * scale);
    const settle = () => sleep(900);
    const screenshot = (what: string) => ps("print", hwnd(), join(root, `${what}-${theme}.png`));
    await waitFor("the four tabs", 30_000, () => (readLog(log).match(/TabInserted/g) ?? []).length >= 4);
    await sleep(3000);
    record(name("the seeded favorite and folder load"), layout().favorites.length === 1 && pinned().length === 1, JSON.stringify(pinned().map((node) => node.title)));

    // d, the fourth Today tab, dragged up past b's middle: a, d, b, c. Exactly
    // on the middle is the tie where the gap could go either way.
    // Filmed from the press to the row settling: reorder-<theme>-<n>.png.
    const frames = ps("postdragseries", hwnd(), `${px(X)},${px(TODAY_FIRST + 3 * ROW)}`, `${px(X)},${px(TODAY_FIRST + ROW - 6)}`, join(root, `reorder-${theme}`), 45, 120);
    console.log(`reorder frames (${theme}): ${frames} ms`);
    await settle();
    const dropped = /ui: dropped 1 rows on TodayTab/.test(readLog(log)) && /TabMoved/.test(readLog(log));
    record(name("dragging a Today tab up moves it there"), dropped, dropped ? "the engine moved the tab" : "no drop on a Today tab in the log");

    // Esc while carrying b puts it back. The hold ends off c's middle, where
    // resting would arm a folder instead of showing the gap.
    ps("postdraghold", hwnd(), px(X), px(TODAY_FIRST + ROW), px(X), px(TODAY_FIRST + 3 * ROW - 12));
    await sleep(300);
    screenshot("dragging");
    ps("postkey", hwnd(), "esc");
    await sleep(300);
    ps("postrelease", hwnd(), px(X), px(TODAY_FIRST + 3 * ROW));
    await settle();
    const cancelled = /ui: drag cancelled/.test(readLog(log)) && (readLog(log).match(/ui: dropped/g) ?? []).length === 1;
    record(name("Esc during a drag puts the tab back"), cancelled, cancelled ? "cancelled" : "no cancel in the log");

    // c, the last Today tab, onto Reading's row: into the folder. This goes
    // before the new folder: three tabs from one host moved into a folder make
    // Clean up offer a rule above Today, which moves Today's rows down.
    ps("postdrag", hwnd(), px(X), px(TODAY_FIRST + 3 * ROW), px(X), px(READING));
    await settle();
    const into = reading()?.children?.map((node) => node.url) ?? [];
    record(name("dragging a tab onto a folder's row puts it in the folder"), into.at(-1) === TODAY[2], JSON.stringify(into.slice(-2)));
    // A drop opens the folder; closed again, Today is back where it was.
    ps("postclick", hwnd(), px(X), px(READING));
    await settle();

    // Ctrl+click the first three: a, d, b.
    for (let index = 0; index < 3; index++) {
      ps("postmodclick", hwnd(), px(X), px(TODAY_FIRST + index * ROW), "ctrl");
      await sleep(250);
    }
    await settle();
    const selected = [...readLog(log).matchAll(/ui: (\d+) rows selected/g)].pop()?.[1];
    record(name("Ctrl+click selects three tabs"), selected === "3", `${selected ?? "no"} rows selected`);
    screenshot("selected");

    // The first selected row, so the menu opens below the pointer even in
    // the Depot runner's 524 DIP window: from the third, its 159 DIPs pass
    // the sidebar's bottom edge and it flips up over the rows.
    ps("postright", hwnd(), px(X), px(TODAY_FIRST));
    await settle();
    screenshot("selection-menu");
    ps("postclick", hwnd(), px(X), px(firstEntry(TODAY_FIRST)));
    await settle();
    ps("postkey", hwnd(), "enter");
    await settle();
    const made = folder();
    const urls = made?.children?.map((node) => node.url) ?? [];
    record(
      name("New folder from the selection holds the three tabs in order"),
      JSON.stringify(urls) === JSON.stringify([TODAY[0], TODAY[3], TODAY[1]]),
      JSON.stringify(urls),
    );

    // Open Reading: 25 more rows, more than the window shows.
    ps("postclick", hwnd(), px(X), px(READING));
    await settle();
    const before = [...readLog(log).matchAll(/ui: lists scrolled (\d+), favorites at Some\((\d+)\)/g)].pop();
    screenshot("top");
    ps("postwheel", hwnd(), px(X), px(LABEL + 200), 6, "down");
    await settle();
    const after = [...readLog(log).matchAll(/ui: lists scrolled (\d+), favorites at Some\((\d+)\)/g)].pop();
    screenshot("scrolled");
    record(
      name("the favorites stay put while the lists scroll under them"),
      !!before && !!after && Number(after[1]) > Number(before[1]) + 50 && after[2] === before[2],
      `before ${before?.[0] ?? "none"}; after ${after?.[0] ?? "none"}`,
    );
  } catch (error) {
    record(name("run"), false, String(error instanceof Error ? error.message : error));
  } finally {
    stopTree(browser.pid);
    foreground();
  }
}

try {
  await check("light");
  await check("dark");
} finally {
  server.stop(true);
}
process.exit(finish());
