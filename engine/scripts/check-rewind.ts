// `bun engine/scripts/check-rewind.ts [--screens]`: Library › Rewind, the
// A7b acceptance in docs/ai.md.
//
// A fresh profile gets four spaces and Rewind's scripted week, written
// through the store's own writes by the rewind-fixture tool, with the
// moment's Wikipedia page as its picture. In Rewind, Page Up, Home and
// Right step to yesterday's 3:40 PM: the page shows the Wikipedia page and
// its seven tabs. Restore opens them in a new folder in School, loading only
// the front one, and leaves Today's tabs alone; Undo takes the folder away.
// Search finds the moment by its words.
//
// With --screens it saves each state, light and dark, at 1366 and 1920 DIPs
// wide, to target/screens/rewind, named as the mockup's shots in
// docs/design/2026-12-08/a7b-rewind/shots.
//
// Needs a built engine and the UI library in out/Release. Clicks and keys
// are posted to windows; the pointer and the foreground are left alone.

import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import {
  EXE,
  children,
  devToolsFlag,
  finish,
  holdDesktopWhenFree,
  inBackground,
  profileDir,
  ps,
  readLog,
  record,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
} from "./accept";
import { pages } from "./devtools";
import { REPO } from "./lib";

const SCREENS = process.argv.includes("--screens");
const OUT = join(REPO, "target", "screens", "rewind");
const MOMENT_URL = "https://en.wikipedia.org/wiki/Translation_lookaside_buffer";
const MOMENT = `ui: rewind moment 3:40 PM, 7 tabs, ${MOMENT_URL}`;
const MOMENT_TABS = [
  MOMENT_URL,
  "https://www.youtube.com/watch?v=tlb-explained",
  "https://docs.google.com/document/d/cs3410-notes",
  "https://canvas.instructure.com/courses/3410/assignments/6",
  "https://www.google.com/search?q=tlb+reach+formula",
  "https://stackoverflow.com/questions/tlb-reach",
  "https://open.spotify.com/playlist/deep-focus",
];
// The fixture's spaces and hues; Dev is active, as in the mockup.
const SPACES: [string, string, number][] = [
  ["School", "school", 42],
  ["Dev", "code", 250],
  ["Personal", "user", 155],
  ["Work", "book", 300],
];
const TODAY = ["https://example.com/", "https://example.org/"];

// The Library's foot button and its Rewind section, as check-library.ts
// and screens.ts click them, in DIPs.
const REWIND_SECTION = { x: 205, y: 32 };

type Shot = { theme: "light" | "dark"; width: number; height: number };
type State = "day" | "paused" | "aioff" | "first" | "off";

function fixtureTool(): string {
  const build = spawnSync("bun", ["scripts/heavy.ts", "cargo", "build", "-p", "jaal-ui", "--bin", "rewind-fixture"], {
    cwd: REPO,
    stdio: "inherit",
  });
  if (build.status !== 0) throw new Error("could not build rewind-fixture");
  const metadata = spawnSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], { cwd: REPO, encoding: "utf8" });
  const target = (JSON.parse(metadata.stdout) as { target_directory: string }).target_directory;
  return join(target, "debug", "rewind-fixture.exe");
}

/// The moment's picture: the Wikipedia page as the mockup draws it, cut
/// from its "restored" state, at the size a capture is stored.
function renderCaptures(dir: string): string | undefined {
  const root = join(homedir(), "AppData", "Local", "ms-playwright");
  const shell = existsSync(root)
    ? readdirSync(root)
        .filter((d) => d.startsWith("chromium_headless_shell-"))
        .sort()
        .map((d) => join(root, d, "chrome-headless-shell-win64", "chrome-headless-shell.exe"))
        .findLast(existsSync)
    : undefined;
  if (!shell) {
    console.log("no chrome-headless-shell: the moment has no picture (bunx playwright install chromium-headless-shell)");
    return undefined;
  }
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const mockup = pathToFileURL(join(REPO, "docs", "design", "2026-12-08", "a7b-rewind.html")).href;
  const wrapper = join(dir, "page.html");
  // The restored state draws the page in the area right of the 236 DIP
  // sidebar, inset 8; a capture is 960 wide.
  writeFileSync(
    wrapper,
    `<!doctype html><body style="margin:0;overflow:hidden"><iframe src="${mockup}?state=restored&theme=light&w=1366&shot" ` +
      `style="position:absolute;left:-236px;top:-8px;width:1366px;height:768px;border:0"></iframe>`,
  );
  const name = `${MOMENT_URL.replace(/^https:\/\//, "").replace(/[^A-Za-z0-9]/g, "-")}.png`;
  const shot = spawnSync(shell, [
    "--hide-scrollbars",
    `--force-device-scale-factor=${960 / 1122}`,
    "--allow-file-access-from-files",
    "--virtual-time-budget=2000",
    "--window-size=1122,752",
    `--screenshot=${join(dir, name)}`,
    pathToFileURL(wrapper).href,
  ]);
  if (shot.status !== 0) throw new Error(`could not draw the capture: ${shot.stderr}`);
  rmSync(wrapper);
  return dir;
}

function seed(profile: string, state: State, tool: string, captures: string | undefined) {
  rmSync(profile, { recursive: true, force: true });
  const defaults = join(profile, "Default");
  mkdirSync(defaults, { recursive: true });
  writeFileSync(
    join(defaults, "jaal-sidebar.json"),
    JSON.stringify({
      version: 1,
      next_id: SPACES.length + 1,
      active_space: 2,
      tabs: [],
      favorites: [],
      spaces: SPACES.map(([name, icon, hue], i) => ({ id: i + 1, name, icon, hue, pinned: [] })),
    }),
  );
  writeFileSync(
    join(defaults, "jaal-settings.json"),
    JSON.stringify({ rewind: { enabled: state !== "off", paused: state === "paused" } }),
  );
  if (state === "aioff") {
    mkdirSync(join(profile, "jaal-ai"), { recursive: true });
    writeFileSync(join(profile, "jaal-ai", "settings.json"), '{"enabled":false}');
  }
  if (state === "first" || state === "off") return;
  const args = ["--profile", defaults, ...(captures ? ["--captures", captures] : [])];
  const wrote = spawnSync(tool, args, { encoding: "utf8" });
  if (wrote.status !== 0) throw new Error(`rewind-fixture: ${wrote.stderr}`);
  console.log(wrote.stdout.trim());
}

type Folder = { kind: string; title?: string; children?: { kind: string; url?: string }[] };
function schoolPinned(profile: string): Folder[] {
  try {
    const layout = JSON.parse(readFileSync(join(profile, "Default", "jaal-sidebar.json"), "utf8")) as {
      spaces: { name: string; pinned: Folder[] }[];
    };
    return layout.spaces.find((space) => space.name === "School")?.pinned ?? [];
  } catch {
    return [];
  }
}

const openPages = (profile: string) =>
  pages(profile)
    .map((page) => page.url)
    .filter((url) => !url.startsWith("devtools:"))
    .sort();

async function session(state: State, shot: Shot | undefined, tool: string, captures: string | undefined) {
  const name = shot ? `${state}-${shot.theme}-${shot.width}` : state;
  const profile = profileDir("engine-rewind", name);
  seed(profile, state, tool, captures);
  const log = join(profile, "..", `rewind-${name}.log`);
  rmSync(log, { force: true });
  const release = await holdDesktopWhenFree(3 * 1024 ** 3);
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: {
      ...process.env,
      JAAL_UI_URL: TODAY.join("|"),
      JAAL_UI_LOG: log,
      ...(shot ? { JAAL_UI_THEME: shot.theme } : {}),
    },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `rewind ${name}`);
  try {
    await drive(state, shot, name, profile, log, browser.pid);
  } catch (error) {
    record(`rewind (${name})`, false, String(error instanceof Error ? error.message : error));
  } finally {
    stopTree(browser.pid);
    foreground();
    release();
  }
}

async function drive(state: State, shot: Shot | undefined, name: string, profile: string, log: string, pid: number) {
  const main = await waitFor("the browser window", 30_000, () => topLevel(pid).find((w) => w.owner === "0"));
  const scale = Number((await waitFor("the scale", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  if (shot) ps("place", main.hwnd, 0, 0, Math.round(shot.width * scale), Math.round(shot.height * scale));
  await waitFor("the pages", 30_000, () => TODAY.every((url) => readLog(log).includes(new URL(url).host)));
  await sleep(2000);
  const height = Number([...readLog(log).matchAll(/client_height: (\d+)/g)].at(-1)?.[1]);
  const px = (v: number) => Math.round(v * scale);
  const views = () => children(main.hwnd).filter((c) => c.visible && c.className === "Zed::Window");
  const sidebar = () => views().sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0];
  const save = (what: string) => {
    if (!shot) return;
    mkdirSync(OUT, { recursive: true });
    ps("print", main.hwnd, join(OUT, `${what}-${shot.theme}-${shot.width}.png`));
  };
  const control = (which: string) => {
    const at = [...readLog(log).matchAll(new RegExp(`ui: rewind control ${which} (\\d+) (\\d+)`, "g"))].at(-1);
    return at && { x: Number(at[1]), y: Number(at[2]) };
  };

  const openRewind = async () => {
    const before = views().map((v) => v.hwnd);
    const side = sidebar();
    const opened = readLog(log).split("ui: library opened").length;
    ps("postclick", side.hwnd, px(10 + 6 + 14), px(height - 21));
    await waitFor("the Library", 5_000, () => readLog(log).split("ui: library opened").length > opened);
    const library = await waitFor("the Library's window", 5_000, () => views().find((v) => !before.includes(v.hwnd)));
    ps("postclick", library.hwnd, px(REWIND_SECTION.x), px(REWIND_SECTION.y));
    await sleep(800);
    return library;
  };

  const library = await openRewind();
  if (state === "off" || state === "first" || state === "paused") {
    await sleep(600);
    save(state);
    record(`rewind (${name}): the ${state} state draws`, true, `${OUT}`);
    return;
  }

  // Yesterday, its first visit, then a visit at a time to 3:40 PM.
  ps("postkey", library.hwnd, "pageup");
  await sleep(500);
  ps("postkey", library.hwnd, "home");
  await sleep(300);
  for (let step = 0; step < 80 && !readLog(log).includes(MOMENT); step++) {
    ps("postkey", library.hwnd, "right");
    await sleep(120);
  }
  const reached = await waitFor("the moment", 3_000, () => readLog(log).includes(MOMENT)).catch(() => false);
  record(
    `rewind (${name}): scrubbing to yesterday's 3:40 PM shows the Wikipedia page and its 7 tabs`,
    reached === true,
    reached ? MOMENT : ([...readLog(log).matchAll(/ui: rewind moment .*/g)].at(-1)?.[0] ?? "no moment"),
  );
  await sleep(800);
  if (state === "aioff") {
    save("aioff");
    return;
  }
  save("day");

  // Restore, from the button beside the moment's name.
  const today = openPages(profile);
  const restore = control("restore");
  if (!restore) throw new Error("no Restore button logged");
  ps("postclick", library.hwnd, px(restore.x), px(restore.y));
  await sleep(700);
  save("restore");
  ps("postkey", library.hwnd, "enter");
  await waitFor("the confirmation's Enter", 5_000, () => readLog(log).includes('ui: rewind restore 7 tabs into "TLBs and paging"'));
  await waitFor("the restore", 5_000, () => readLog(log).includes("ui: rewind restored 7 tabs"));
  const folder = await waitFor("the folder in School", 5_000, () => schoolPinned(profile).find((n) => n.kind === "folder"))
    .catch(() => undefined);
  const urls = folder?.children?.map((child) => child.url) ?? [];
  const opened = await waitFor("the front tab", 10_000, () => {
    const now = openPages(profile);
    return now.some((url) => url.includes("Translation_lookaside_buffer")) && now;
  }).catch(() => openPages(profile));
  const added = opened.filter((url) => !today.includes(url));
  const kept = today.every((url) => opened.includes(url));
  record(
    `rewind (${name}): Restore puts the 7 tabs in a new School folder, opens only the front one, and leaves Today alone`,
    folder?.title === "TLBs and paging" &&
      JSON.stringify(urls) === JSON.stringify(MOMENT_TABS) &&
      added.length === 1 &&
      added[0].includes("Translation_lookaside_buffer") &&
      kept,
    `folder "${folder?.title}" with ${urls.length} pages; opened ${added.join(", ") || "nothing"}; Today ${kept ? "kept" : `was ${today.join(", ")}, now ${opened.join(", ")}`}`,
  );
  await sleep(700);
  save("restored");

  // Undo, at the toast's right end above the foot.
  ps("postclick", sidebar().hwnd, px(10 + 216 - 12 - 14), px(height - 42 - 6 - 19));
  const undone = await waitFor("the folder to go", 5_000, () => !schoolPinned(profile).some((n) => n.kind === "folder"))
    .catch(() => false);
  record(`rewind (${name}): Undo takes the restored folder away`, undone === true, `${schoolPinned(profile).length} pinned in School`);

  // Search, from the Library's own field.
  const again = await openRewind();
  const field = await waitFor("the search field", 5_000, () => control("search")).catch(() => undefined);
  if (!field) throw new Error("no search field logged");
  ps("postclick", again.hwnd, px(field.x), px(field.y));
  await sleep(200);
  ps("postchars", again.hwnd, "tlb miss");
  const hits = await waitFor("the hits", 5_000, () => readLog(log).match(/ui: rewind search (\d+) hits/)).catch(() => undefined);
  record(`rewind (${name}): search finds the moment's words`, Number(hits?.[1] ?? 0) > 0, hits?.[0] ?? "no search");
  await sleep(600);
  save("search");

  ps("postkey", again.hwnd, "esc");
  await sleep(300);
  const week = control("week");
  if (week) {
    ps("postclick", again.hwnd, px(week.x), px(week.y));
    await sleep(900);
    save("week");
  }
}

const tool = fixtureTool();
const captures = renderCaptures(join(profileDir("engine-rewind", "captures")));
if (SCREENS) {
  const shots: Shot[] = [
    { theme: "light", width: 1366, height: 768 },
    { theme: "dark", width: 1366, height: 768 },
    { theme: "light", width: 1920, height: 1080 },
    { theme: "dark", width: 1920, height: 1080 },
  ];
  for (const shot of shots) {
    for (const state of ["day", "aioff", "paused", "first", "off"] as State[]) await session(state, shot, tool, captures);
  }
} else {
  await session("day", undefined, tool, captures);
}
process.exit(finish());
