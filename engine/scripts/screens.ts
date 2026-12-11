// `bun engine/scripts/screens.ts [--out DIR] [--sections] [--composer] [--thread]`:
// screenshots for a design review, from the real browser. For each theme
// (light, dark) and width (laptop 1366, wide 1920, plus a narrow light window
// under 760 DIPs, where the Library's search moves under its sections) it
// saves the window with a page and the sidebar, the Library peek at
// Downloads (where the downloads opened it) and at Recent, a frame strip of
// the peek opening, then the Library open. With --sections it also saves
// each pane of the peek and each Library section, and History and Archive
// again with their first row selected. With --composer it saves the
// composer instead of the Library: empty, typed, and "new th" offering a
// new thread.
// With --thread it asks the recorded provider (ai/fixtures/codex-steps.jsonl)
// and saves the thread page while it works and when it is done.
//
// The profile under target/profiles/screens has a Library of realistic tasks
// and three downloads (two finished, one still running). The tabs it opens
// are real sites, one for every host in the Library, so their favicons load
// (needs the network) and rows show the site's icon as in daily use.
//
// Like the checks, it never takes the foreground: clicks are posted to the
// windows. Set JAAL_ENGINE_OUT to an engine mirror to shoot a worktree's UI.
// It runs one browser at a time: before each it waits for 3 GiB of free
// memory, then takes the checks' desktop lock (accept.ts), and it stops the
// browser by its PID and lets the lock go when its pictures are taken.

import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { join, resolve } from "node:path";
import {
  EXE,
  children,
  devToolsFlag,
  devToolsHttp,
  holdDesktopWhenFree,
  inBackground,
  libraryPeek,
  openLibraryFromPeek,
  profileDir,
  ps,
  readLog,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  barFit,
  barWindowWidth,
} from "./accept";
import { REPO } from "./lib";

const arg = (name: string) => {
  const at = process.argv.indexOf(name);
  return at > 0 ? process.argv[at + 1] : undefined;
};
const OUT = resolve(arg("--out") ?? join(REPO, "target", "screens"));
const SECTIONS = process.argv.includes("--sections");
const COMPOSER = process.argv.includes("--composer");
const THREAD = process.argv.includes("--thread");
// The thread's question. The composer lists Ask second for it, after the
// search, as check-ai-thread.ts relies on.
const QUESTION = "Compare Vercel and Cloudflare pricing for a small app";
const SIDECAR = process.env.JAAL_AI_EXECUTABLE ?? join(REPO, "target", "screens-ai", "jaal-ai.exe");

// Settings → AI's list of providers, as two signed-in accounts would leave
// it, so the composer offers threads.
const PROVIDERS = {
  version: 1,
  checkedAt: 0,
  instances: [
    { id: "codex", driver: "codex", name: "ChatGPT", status: "signedIn", models: [
      { id: "gpt-6.2-sol", name: "Sol", default: true }, { id: "gpt-6-luna", name: "Luna", small: true },
    ] },
    { id: "claude", driver: "claude", name: "Claude", status: "signedIn", models: [
      { id: "opus", name: "Opus 5.5", default: true }, { id: "sonnet", name: "Sonnet 5.5" },
    ] },
  ],
};
mkdirSync(OUT, { recursive: true });

const SITES = [
  ["https://github.com/zed-industries/zed", "GitHub - zed-industries/zed: Code at the speed of thought"],
  ["https://en.wikipedia.org/wiki/Kolam", "Kolam - Wikipedia"],
  ["https://developer.mozilla.org/en-US/docs/Web/CSS/color_value/oklch", "oklch() - CSS | MDN"],
  ["https://news.ycombinator.com/", "Hacker News"],
  ["https://docs.rs/gpui/latest/gpui/", "gpui - Rust"],
] as const;

// The Library's other hosts, open in the background so each has its icon,
// as it would after a person visited them.
const MORE_SITES = [
  "https://www.google.com/travel/flights",
  "https://oklch.com/",
  "https://evilmartians.com/chronicles/oklch-in-css-why-quit-rgb-hsl",
  "https://chromium.googlesource.com/chromium/src/+/main/docs/ui/views/overview.md",
  "https://resources.arc.net/hc/en-us/articles/19230317960215-Library",
  "https://www.newyorker.com/",
];
// The tab that starts the downloads goes here afterwards.
const LAST_SITE = "https://vercel.com/";

// A Library a person might have after a few days: tasks over today,
// yesterday and earlier in the week, some with several pages, and
// two waiting in Later.
function fixture(now: number) {
  const hour = 3600;
  const day = 24 * hour;
  const page = (url: string, title: string) => ({ url, title, front_secs: 120 });
  let id = 1;
  const task = (title: string, pages: [string, string][], closedAgo: number, minutes: number, extra = {}) => ({
    id: id++,
    title,
    named: "longest",
    space: 1,
    pages: pages.map(([url, title]) => page(url, title)),
    opened: now - closedAgo - minutes * 60,
    closed: now - closedAgo,
    how: "closed",
    ...extra,
  });
  const tasks = [
    task("Kolam patterns and their geometry", [[SITES[1][0], SITES[1][1]]], 6 * day, 25),
    task("Rust GPUI layout docs", [[SITES[4][0], SITES[4][1]], ["https://docs.rs/gpui/latest/gpui/struct.Div.html", "Div in gpui - Rust"]], 5 * day + 3 * hour, 40),
    task("Flights to Hyderabad in January", [["https://www.google.com/travel/flights", "Google Flights"]], 2 * day, 12),
    task("Design system tokens in OKLCH", [[SITES[2][0], SITES[2][1]], ["https://oklch.com/", "OKLCH Color Picker & Converter"], ["https://evilmartians.com/chronicles/oklch-in-css-why-quit-rgb-hsl", "OKLCH in CSS: why we moved from RGB and HSL"]], day + 5 * hour, 55),
    task("zed-industries/zed", [[SITES[0][0], SITES[0][1]]], day + 2 * hour, 18),
    task("Show HN: a browser built on GPUI", [[SITES[3][0], SITES[3][1]], ["https://news.ycombinator.com/item?id=1", "Show HN | Hacker News"]], 5 * hour, 9),
    task("Chromium views and native windows on Windows", [["https://chromium.googlesource.com/chromium/src/+/main/docs/ui/views/overview.md", "Views overview"]], 3 * hour, 31, { how: "archived" }),
    task("Arc's Library and Spaces", [["https://resources.arc.net/hc/en-us/articles/19230317960215-Library", "Library – Arc Help Center"]], 2 * hour, 6),
    task("Weekend reading list", [["https://www.newyorker.com/", "The New Yorker"]], 40 * 60, 3, {
      how: "snoozed",
      later: { wake: now + 2 * day, label: "This weekend", count: 1 },
    }),
    task("Invoice from Vercel", [["https://vercel.com/dashboard", "Dashboard – Vercel"]], 20 * 60, 2, {
      how: "snoozed",
      later: { wake: now + 3 * hour, label: "In 3 hours", count: 1 },
    }),
    task("GitHub pull requests", [[SITES[0][0], SITES[0][1]], ["https://github.com/pulls", "Pull requests"]], 8 * 60, 14),
  ];
  return { version: 1, next_id: id, tasks };
}

type Shot = { theme: "light" | "dark"; width: number; height: number };
const SHOTS: Shot[] = [
  { theme: "light", width: 1366, height: 800 },
  { theme: "dark", width: 1366, height: 800 },
  { theme: "light", width: 1920, height: 1080 },
  { theme: "dark", width: 1920, height: 1080 },
  // Narrower than the details panel needs: a click opens the task.
  { theme: "light", width: 960, height: 760 },
];

// Downloads served from this script: two that finish and one that never does.
const REPORT = "%PDF-1.4\n".padEnd(180 * 1024, " ");
// node:http, not Bun.serve: Bun drops a streamed body's Content-Length,
// and without it Chrome can't show "x of y MB" for the running file.
const files = createServer((request, response) => {
  const name = (request.url ?? "/").slice(1);
  const attachment = (extra: Record<string, string> = {}) =>
    response.writeHead(200, { "content-disposition": `attachment; filename="${name}"`, ...extra });
  if (name === "kolam-patterns.pdf") {
    attachment();
    response.end(REPORT);
  } else if (name === "flight-itinerary.ics") {
    attachment();
    response.end("BEGIN:VCALENDAR\nEND:VCALENDAR\n");
  } else if (name === "chromium-src.tar.gz") {
    // 200 MB promised, 46 MB sent: it stays in progress for the shots.
    attachment({ "content-length": String(200 * 1024 * 1024) });
    response.write(new Uint8Array(46 * 1024 * 1024));
  } else if (name === "files") {
    response.writeHead(200, { "content-type": "text/html" });
    response.end("<!doctype html><title>Files</title><p>files</p>");
  } else {
    response.writeHead(404);
    response.end("not found");
  }
});
await new Promise<void>((done) => files.listen(0, "127.0.0.1", done));
const FILES_PORT = (files.address() as AddressInfo).port;
const DOWNLOADS = ["kolam-patterns.pdf", "flight-itinerary.ics", "chromium-src.tar.gz"];

// The Library's sections, in their row's order. The Library logs which fit
// on its row and which are in More ("ui: library row"), and where each item
// is ("ui: library section"), so a narrow window shoots them all too.
const LIBRARY_SECTIONS = ["History", "Archive", "Rewind", "Later", "Downloads"];
const lastMatch = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].at(-1);

async function shoot({ theme, width, height }: Shot) {
  const name = `${theme}-${width}`;
  const profile = profileDir("screens", name);
  rmSync(profile, { recursive: true, force: true });
  mkdirSync(join(profile, "Default"), { recursive: true });
  writeFileSync(join(profile, "Default", "jaal-library.json"), JSON.stringify(fixture(Math.floor(Date.now() / 1000))));
  // Installed-wide, beside the profiles, where jaal-ai caches it.
  mkdirSync(join(profile, "jaal-ai"), { recursive: true });
  writeFileSync(join(profile, "jaal-ai", "providers.json"), JSON.stringify(PROVIDERS));
  // Downloads land in the profile's own folder, without asking.
  const saved = join(profile, "..", `screens-${name}-saved`);
  rmSync(saved, { recursive: true, force: true });
  mkdirSync(saved, { recursive: true });
  writeFileSync(
    join(profile, "Default", "Preferences"),
    JSON.stringify({
      download: { default_directory: saved, prompt_for_download: false, directory_upgrade: true },
      // All three from one page, without Chrome's multiple-downloads prompt.
      profile: { default_content_setting_values: { automatic_downloads: 1 } },
    }),
  );
  const log = join(profile, "..", `screens-${name}.log`);
  rmSync(log, { force: true });
  const releaseDesktop = await holdDesktopWhenFree(3 * 1024 ** 3);
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: {
      ...process.env,
      JAAL_UI_URL: [...SITES.map(([url]) => url), ...MORE_SITES].join("|"),
      JAAL_UI_LOG: log,
      JAAL_UI_THEME: theme,
      ...(THREAD ? { JAAL_AI_PROVIDER: "fake", JAAL_AI_FAKE: "steps", JAAL_AI_EXECUTABLE: SIDECAR } : {}),
    },
    stdout: "ignore",
    stderr: "ignore",
  });
  running = browser.pid;
  try {
    const main = await waitFor("the browser window", 30_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
    ps("place", main.hwnd, 40, 40, width, height);
    await waitFor("the pages", 30_000, () => SITES.every(([url]) => readLog(log).includes(new URL(url).host)));
    // Favicons and the pages' first paint.
    await sleep(5000);
    const scale = Number((await waitFor("the scale", 10_000, () => [...readLog(log).matchAll(/scale: ([\d.]+)/g)].at(-1)))[1]);
    const clientHeight = Number([...readLog(log).matchAll(/client_height: (\d+)/g)].at(-1)?.[1] ?? height / scale);
    const px = (v: number) => Math.round(v * scale);
    const views = () => children(main.hwnd).filter((c) => c.visible && c.className === "Zed::Window");
    const sidebar = () => views().sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0];

    // The downloads start from links on one page, which then goes on to a
    // real site. A tab opened straight onto a file would close itself and
    // land in the Library as a task.
    const page = `http://127.0.0.1:${FILES_PORT}/files`;
    devToolsHttp(profile, `/json/new?${page}`, "PUT");
    await waitFor("the files page", 10_000, () => target(profile, page));
    await sleep(500);
    await evaluate(
      target(profile, page)!,
      `for (const f of ${JSON.stringify(DOWNLOADS)}) { const a = document.createElement("a"); a.href = "/" + f; a.download = f; document.body.append(a); a.click(); }`,
    );
    const listed = () => [...readLog(log).matchAll(/ui: downloads: (.*)/g)].at(-1)?.[1] ?? "";
    await waitFor("the downloads", 15_000, () => DOWNLOADS.every((file) => listed().includes(file))).catch(() =>
      console.log(`${name}: downloads listed: ${listed() || "none"}`),
    );
    await evaluate(target(profile, page)!, `location.href = ${JSON.stringify(LAST_SITE)}`);
    await waitFor("the last site", 15_000, () => readLog(log).includes(new URL(LAST_SITE).host));
    await sleep(2000);
    // The downloads opened the Library peek at Downloads; Esc closes it.
    const downloadsPeek = libraryPeek(main.hwnd, log, scale, false);
    if (downloadsPeek) ps("print", main.hwnd, join(OUT, `${name}-peek-downloads.png`));
    ps("postkey", (downloadsPeek ?? sidebar()).hwnd, "esc");
    await sleep(400);
    ps("print", main.hwnd, join(OUT, `${name}-sidebar.png`));
    if (COMPOSER) {
      await composer(main.hwnd, sidebar().hwnd, views, log, px, name);
      console.log(`${name}: saved`);
      return;
    }
    if (THREAD) {
      await thread(main.hwnd, sidebar().hwnd, views, log, px, name);
      console.log(`${name}: saved`);
      return;
    }

    // The Library's button: the foot's first, as check-library.ts clicks it.
    // It opens the peek over the sidebar's corner.
    const side = sidebar();
    const frames = ps("postclickseries", main.hwnd, side.hwnd, px(10 + 6 + 14), px(clientHeight - 21), join(OUT, `${name}-open`), FRAMES);
    await waitFor("the peek", 5_000, () => readLog(log).includes("ui: library peek opened (Recent)"));
    await sleep(600);
    ps("print", main.hwnd, join(OUT, `${name}-peek.png`));
    if (SECTIONS) await peekPanes(main.hwnd, log, scale, name);
    // Its Open Library grows it into the Library.
    const before = views().map((v) => v.hwnd);
    await openLibraryFromPeek(main.hwnd, log, scale, false);
    await waitFor("the Library", 5_000, () => readLog(log).includes("ui: library opened"));
    await sleep(600);
    ps("print", main.hwnd, join(OUT, `${name}-library.png`));
    // The peek grows over the sidebar, so the strip shows the whole window.
    strip(join(OUT, `${name}-open`), FRAMES, 0, join(OUT, `${name}-open-strip.png`));
    console.log(`${name}: open frames at ${frames} ms`);

    if (SECTIONS) {
      const library = views().find((v) => !before.includes(v.hwnd));
      if (library) {
        const place = async (item: string, after = 0) => {
          const found = await waitFor(`where ${item} is`, 5_000, () =>
            lastMatch(readLog(log).slice(after), new RegExp(`ui: library section ${item} (\\d+) (\\d+)`, "g")),
          );
          return [Number(found[1]), Number(found[2])];
        };
        let moreShot = false;
        for (const label of LIBRARY_SECTIONS) {
          const section = label.toLowerCase();
          const row = lastMatch(readLog(log), /ui: library row (\S*) more (\S*)/g);
          if (row?.[2].split(",").includes(label)) {
            const opened = readLog(log).length;
            const [mx, my] = await place("More");
            ps("postclick", library.hwnd, mx, my);
            // The menu snaps into the window after its first frame; take the
            // item's place once it has settled.
            await place(label, opened);
            await sleep(400);
            const [x, y] = await place(label, opened);
            if (!moreShot) ps("print", main.hwnd, join(OUT, `${name}-library-more.png`));
            moreShot = true;
            ps("postclick", library.hwnd, x, y);
          } else {
            const [x, y] = await place(label);
            ps("postclick", library.hwnd, x, y);
          }
          await sleep(500);
          ps("print", main.hwnd, join(OUT, `${name}-library-${section}.png`));
          // Down selects the first row, which shows its actions; in
          // Archive, Right then lists the task's pages under it.
          if (section === "history" || section === "archive") {
            ps("postkey", library.hwnd, "down");
            if (section === "archive") ps("postkey", library.hwnd, "right");
            await sleep(500);
            ps("print", main.hwnd, join(OUT, `${name}-library-${section}-selected.png`));
          }
        }
      }
    }
    console.log(`${name}: saved`);
  } finally {
    stopTree(browser.pid);
    running = undefined;
    releaseDesktop();
  }
}

/// The composer over the page: empty, typed, and "new th" offering a new
/// thread.
async function composer(
  main: string,
  side: string,
  views: () => ReturnType<typeof children>,
  log: string,
  px: (v: number) => number,
  name: string,
) {
  // Complete lines only: the empty piece after the last newline would
  // otherwise count, and the first line written after it be skipped.
  const lines = () => readLog(log).split("\n").length - 1;
  const since = (from: number) => readLog(log).split("\n").slice(from).join("\n");
  const open = async () => {
    const from = lines();
    // New tab, the row above Today's first, as check-ai-thread.ts clicks it.
    ps("postclick", side, px(68), px(156));
    await waitFor("the composer", 5_000, () => since(from).includes("ui: command bar opened"));
    const fit = barFit(log);
    if (!fit) throw new Error("the bar opened without its width and margin in the log");
    // The bar's window: as wide as the bar and its shadow's margins.
    const window = await waitFor("the composer's window", 5_000, () =>
      views().find((v) => Math.abs(v.rect.right - v.rect.left - px(fit.width + 2 * fit.margin)) < 4),
    );
    return { ...window, fit };
  };
  const shot = async (what: string) => {
    await sleep(500);
    ps("print", main, join(OUT, `${name}-composer-${what}.png`));
  };
  const close = async (bar: { hwnd: string }) => {
    const from = lines();
    ps("postkey", bar.hwnd, "esc");
    ps("postkey", bar.hwnd, "esc");
    ps("postkey", bar.hwnd, "esc");
    await waitFor("the composer to close", 5_000, () => since(from).includes("ui: command bar closed"));
  };

  let bar = await open();
  await shot("empty");
  let from = lines();
  ps("postchars", bar.hwnd, "git");
  await waitFor("results for git", 8_000, () => since(from).includes(`ui: suggestions for "git"`));
  await shot("typed");
  await close(bar);

  bar = await open();
  from = lines();
  ps("postchars", bar.hwnd, "new th");
  await waitFor("New thread on top", 8_000, () => /ui: composer local {2}"New thread"/.test(since(from)));
  await shot("new-thread");
  await close(bar);
}

/// A thread on the recorded provider: its page while a step runs, and
/// when the reply is in.
async function thread(
  main: string,
  side: string,
  views: () => ReturnType<typeof children>,
  log: string,
  px: (v: number) => number,
  name: string,
) {
  const from = readLog(log).split("\n").length - 1;
  const since = () => readLog(log).split("\n").slice(from).join("\n");
  ps("postclick", side, px(68), px(156));
  await waitFor("the composer", 5_000, () => since().includes("ui: command bar opened"));
  const bar = await waitFor("the composer's window", 5_000, () =>
    views().find((v) => Math.abs(v.rect.right - v.rect.left - px(barWindowWidth(log, 1))) < 4));
  ps("postchars", bar.hwnd, QUESTION);
  // A question ranks Ask first and stays local; anything else waits for
  // Chrome's rows, with Ask second.
  const askFirst = `ui: composer local Ask "${QUESTION}"`;
  await waitFor("results for the question", 15_000, () =>
    since().includes(askFirst) || since().includes(`ui: suggestions for "${QUESTION}"`));
  if (!since().includes(askFirst)) {
    ps("postkey", bar.hwnd, "down");
    await sleep(300);
  }
  ps("postkey", bar.hwnd, "enter");
  await waitFor("the thread page", 8_000, () => since().includes("ui: AI thread page opened"));
  await waitFor("a step running", 20_000, () => /ui: AI thread steps [2-9]/.test(since()));
  await sleep(300);
  ps("print", main, join(OUT, `${name}-thread-running.png`));
  await waitFor("the reply", 30_000, () => /ui: AI thread rendered completed \([1-9]\d* reply bytes\)/.test(since()));
  await sleep(800);
  ps("print", main, join(OUT, `${name}-thread-done.png`));
}

/// The DevTools socket of the page at `url`, if one is open.
function target(profile: string, url: string): string | undefined {
  try {
    const pages = JSON.parse(devToolsHttp(profile, "/json")) as { type: string; url: string; webSocketDebuggerUrl: string }[];
    return pages.find((p) => p.type === "page" && p.url === url)?.webSocketDebuggerUrl;
  } catch {
    return undefined;
  }
}

/// Runs `expression` in a page as if the person clicked.
function evaluate(socketUrl: string, expression: string) {
  const socket = new WebSocket(socketUrl);
  return new Promise<void>((resolve) => {
    socket.onopen = () =>
      socket.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, userGesture: true } }));
    socket.onmessage = () => {
      socket.close();
      resolve();
    };
    socket.onerror = () => resolve();
  });
}

/// The browser being shot, stopped if the script ends before its run does.
let running: number | undefined;
for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.on(signal, () => {
    if (running) stopTree(running);
    process.exit(1);
  });
}
process.on("exit", () => {
  if (running) stopTree(running);
  files.closeAllConnections();
  files.close();
});

const FRAMES = 8;

/// The peek's rail, top to bottom, with each item's middle in DIPs from the
/// panel's top: Recent, then a divider, then the Library's parts.
const PEEK_PANES: [string, number][] = [
  ["History", 69], ["Archive", 103], ["Rewind", 137], ["Later", 171], ["Downloads", 205], ["Recent", 24],
];

async function peekPanes(main: string, log: string, scale: number, name: string) {
  const peek = await waitFor("the peek", 5_000, () => libraryPeek(main, log, scale, false));
  for (const [pane, middle] of PEEK_PANES) {
    ps("postclick", peek.hwnd, peek.left + Math.round(60 * scale), peek.top + Math.round(middle * scale));
    await waitFor(`the peek's ${pane}`, 5_000, () => readLog(log).includes(`ui: library peek pane ${pane}`));
    await sleep(500);
    ps("print", main, join(OUT, `${name}-peek-${pane.toLowerCase()}.png`));
  }
}

/// Frames `prefix-0.png`… side by side, from `left` pixels in, each half
/// its size, in one picture.
function strip(prefix: string, count: number, left: number, out: string) {
  const script = `
Add-Type -AssemblyName System.Drawing
$frames = 0..${count - 1} | ForEach-Object { [System.Drawing.Image]::FromFile("${prefix}-$_.png") }
$cw = $frames[0].Width - ${left}; $ch = $frames[0].Height
$w = [int]($cw / 2); $h = [int]($ch / 2)
$bmp = New-Object System.Drawing.Bitmap ($w * $frames.Count), $h
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.InterpolationMode = 'HighQualityBicubic'
for ($i = 0; $i -lt $frames.Count; $i++) {
  $g.DrawImage($frames[$i], (New-Object System.Drawing.Rectangle ($i * $w), 0, $w, $h), (New-Object System.Drawing.Rectangle ${left}, 0, $cw, $ch), 'Pixel')
}
$bmp.Save("${out}"); $g.Dispose(); $frames | ForEach-Object { $_.Dispose() }
for ($i = 0; $i -lt ${count}; $i++) { Remove-Item "${prefix}-$i.png" }
`;
  Bun.spawnSync(["powershell", "-NoProfile", "-Command", script]);
}

if (THREAD && !process.env.JAAL_AI_EXECUTABLE) {
  const build = Bun.spawnSync([process.execPath, "run", "build:ai", SIDECAR], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
  if (build.exitCode !== 0) throw new Error("Could not build jaal-ai.exe");
}
const only = arg("--only");
for (const shot of SHOTS.filter((s) => !only || `${s.theme}-${s.width}` === only)) await shoot(shot);
files.closeAllConnections();
files.close();
console.log(`screens in ${OUT}`);
