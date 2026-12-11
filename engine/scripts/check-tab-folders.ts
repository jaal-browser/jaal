// `bun engine/scripts/check-tab-folders.ts`: holding a dragged tab on
// another tab's middle makes a folder holding both, in light and dark. The
// fourth Today tab is carried onto the third, held there past the hold time,
// and let go: a new folder at the end of the pinned list holds the third tab
// and then the fourth, and Today keeps the others. The fifth, below them both,
// shows how the rows under a new folder move. The drag is filmed, and
// screenshots show the armed row and the new folder.
//
// The profile is the sidebar-drag check's: one favorite and a closed folder,
// so the rows sit where that check measured them. Drags are posted to the
// sidebar's window: the pointer, the keyboard and the foreground stay the
// developer's.

import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
const TODAY = ["a", "b", "c", "d", "e"].map(page);
const root = profileDir("engine-tab-folders", "check");

type Node = { kind: "item" | "folder"; id: number; url?: string; title: string; children?: Node[] };
type Layout = { spaces: { pinned: Node[] }[] };

// The sidebar-drag check's rows, in DIPs: 236 wide, one row of favorites,
// the closed Reading folder, then Today's tabs 36 apart.
const X = 100;
const TODAY_FIRST = 282;
const ROW = 36;
// The film: enough frames for the rest, the arm and the landing, and how
// long the pointer rests on c before it lets go: the 250 ms hold, the
// 250 ms armed look, and some.
const FRAMES = 90;
const HOLD_MS = 800;

function seed(profile: string) {
  const layout = {
    version: 1,
    next_id: 100,
    favorites: [{ id: 2, url: page("favorite"), title: "Favorite" }],
    spaces: [
      {
        id: 1,
        name: "Personal",
        icon: "planet:ring",
        pinned: [{ kind: "folder", id: 3, title: "Reading", open: false, children: [{ kind: "item", id: 10, url: page("reading"), title: "Reading 1" }], color: "blue" }],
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
  const pinned = (): Node[] => (JSON.parse(readFileSync(file, "utf8")) as Layout).spaces[0].pinned;
  seed(profile);
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: { ...process.env, JAAL_UI_THEME: theme, JAAL_UI_URL: TODAY.join("|"), JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `tab folders (${theme})`);
  const name = (what: string) => `tab folders (${theme}): ${what}`;
  try {
    const state = await waitFor("the window's size", 30_000, () => readLog(log).match(/client_height: (\d+), scale: ([\d.]+)/));
    const scale = Number(state[2]);
    const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
    const hwnd = () =>
      children(main.hwnd)
        .filter((c) => c.visible && c.className === "Zed::Window")
        .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0].hwnd;
    const px = (v: number) => Math.round(v * scale);
    const screenshot = (what: string) => ps("print", hwnd(), join(root, `${what}-${theme}.png`));
    await waitFor("the tabs", 30_000, () => (readLog(log).match(/TabInserted/g) ?? []).length >= TODAY.length);
    await sleep(3000);

    // d onto c's middle, held well past the hold time, then let go, filmed
    // from the press to the folder's rows settling: fold-<theme>-<n>.png.
    // The last frame before the release is the armed row.
    const frames = ps("postdragseries", hwnd(), `${px(X)},${px(TODAY_FIRST + 3 * ROW)}`, `${px(X)},${px(TODAY_FIRST + 2 * ROW)}`, join(root, `fold-${theme}`), FRAMES, HOLD_MS);
    console.log(`fold frames (${theme}): ${frames} ms`);
    const armed = frames.split(" ").indexOf("up") - 1;
    if (armed >= 0) copyFileSync(join(root, `fold-${theme}-${armed}.png`), join(root, `armed-${theme}.png`));
    record(name("resting on a tab's middle arms it"), /ui: drag folds onto Tab/.test(readLog(log)), `frames at ${frames} ms`);
    await waitFor("the drop", 3_000, () => /ui: dropped 1 rows into a new folder/.test(readLog(log)));
    await sleep(900);
    screenshot("dropped");
    const nodes = pinned();
    const made = nodes.at(-1);
    const urls = made?.children?.map((node) => node.url) ?? [];
    record(
      name("holding a tab on another tab makes a folder holding both, the held-on tab first"),
      made?.kind === "folder" && made.id !== 3 && JSON.stringify(urls) === JSON.stringify([TODAY[2], TODAY[3]]),
      `pinned: ${JSON.stringify(nodes.map((node) => node.title))}; new folder: ${JSON.stringify(urls)}`,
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
