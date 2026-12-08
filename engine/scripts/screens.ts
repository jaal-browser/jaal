// `bun engine/scripts/screens.ts [--out DIR] [--sections] [--composer] [--thread]`:
// screenshots for a design review, from the real browser. For each theme
// (light, dark) and width (laptop 1366, wide 1920, plus a narrow light
// window under the Library's 760 DIP details breakpoint) it saves the
// window with a page and the sidebar, then with the Library open, plus a
// frame strip of the Library opening. With --sections it also saves each
// Library section. With --composer it saves the composer instead of the
// Library: empty, with typed text, giving tabs with `@`, and its model list.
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
// It holds the checks' desktop lock (accept.ts), runs one browser at a time,
// waits for 3 GiB of free memory before each, and stops each one by its PID
// when its pictures are taken, or when the script ends early.

import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { freemem } from "node:os";
import { join, resolve } from "node:path";
import {
  EXE,
  children,
  devToolsFlag,
  devToolsHttp,
  inBackground,
  profileDir,
  ps,
  readLog,
  rectOf,
  sleep,
  stopTree,
  topLevel,
  waitFor,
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
// it, so the composer's model chip and list have something to show.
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
  "https://vercel.com/",
];

// A Library a person might have after a few days: tasks over today,
// yesterday and earlier in the week, some with several pages, one saved,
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
    saved: false,
    ...extra,
  });
  const tasks = [
    task("Kolam patterns and their geometry", [[SITES[1][0], SITES[1][1]]], 6 * day, 25),
    task("Rust GPUI layout docs", [[SITES[4][0], SITES[4][1]], ["https://docs.rs/gpui/latest/gpui/struct.Div.html", "Div in gpui - Rust"]], 5 * day + 3 * hour, 40, { saved: true }),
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
const files = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    const name = new URL(request.url).pathname.slice(1);
    const attachment = (body: BodyInit, extra: Record<string, string> = {}) =>
      new Response(body, { headers: { "content-disposition": `attachment; filename="${name}"`, ...extra } });
    if (name === "kolam-patterns.pdf") return attachment(REPORT);
    if (name === "flight-itinerary.ics") return attachment("BEGIN:VCALENDAR\nEND:VCALENDAR\n");
    if (name === "chromium-src.tar.gz") {
      // 200 MB promised, a little sent: it stays in progress for the shots.
      const stream = new ReadableStream({
        async start(controller) {
          controller.enqueue(new Uint8Array(4 * 1024 * 1024));
          await sleep(120_000);
          controller.close();
        },
      });
      return attachment(stream, { "content-length": String(200 * 1024 * 1024) });
    }
    return new Response("not found", { status: 404 });
  },
});
const DOWNLOADS = ["kolam-patterns.pdf", "flight-itinerary.ics", "chromium-src.tar.gz"];

// The Library's sections across its top bar, by the middle of each label in
// DIPs from the Library's left edge, and the bar's middle.
const SECTION_X: [string, number][] = [["history", 51], ["rewind", 129], ["later", 242], ["saved", 320], ["downloads", 399]];
const BAR_Y = 32;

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
    JSON.stringify({ download: { default_directory: saved, prompt_for_download: false, directory_upgrade: true } }),
  );
  const log = join(profile, "..", `screens-${name}.log`);
  rmSync(log, { force: true });
  while (freemem() < 3 * 1024 ** 3) {
    console.log(`waiting for 3 GiB of free memory (${(freemem() / 1024 ** 3).toFixed(1)} GiB)`);
    await sleep(10_000);
  }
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

    // Each download from a new tab, as a link would start it (a second one
    // from the same page would wait on Chrome's multiple-files prompt).
    for (const file of DOWNLOADS) {
      devToolsHttp(profile, `/json/new?http://127.0.0.1:${files.port}/${file}`, "PUT");
      await sleep(700);
    }
    const listed = () => [...readLog(log).matchAll(/ui: downloads: (.*)/g)].at(-1)?.[1] ?? "";
    await waitFor("the downloads", 15_000, () => DOWNLOADS.every((file) => listed().includes(file))).catch(() =>
      console.log(`${name}: downloads listed: ${listed() || "none"}`),
    );
    // The downloads popover opened for them; Esc closes it.
    ps("postkey", sidebar().hwnd, "esc");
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
    const before = views().map((v) => v.hwnd);
    const side = sidebar();
    const frames = ps("postclickseries", main.hwnd, side.hwnd, px(10 + 6 + 14), px(clientHeight - 21), join(OUT, `${name}-open`), FRAMES);
    await waitFor("the Library", 5_000, () => readLog(log).includes("ui: library opened"));
    await sleep(600);
    ps("print", main.hwnd, join(OUT, `${name}-library.png`));
    // The strip shows the page area only: from the sidebar's right edge.
    const window = rectOf(ps("rect", main.hwnd));
    strip(join(OUT, `${name}-open`), FRAMES, side.rect.right - window.left, join(OUT, `${name}-open-strip.png`));
    console.log(`${name}: open frames at ${frames} ms`);

    if (SECTIONS) {
      const library = views().find((v) => !before.includes(v.hwnd));
      if (library) {
        for (const [section, x] of SECTION_X) {
          ps("postclick", library.hwnd, px(x), px(BAR_Y));
          await sleep(500);
          ps("print", main.hwnd, join(OUT, `${name}-library-${section}.png`));
        }
      }
    }
    console.log(`${name}: saved`);
  } finally {
    stopTree(browser.pid);
    running = undefined;
  }
}

/// The composer over the page: empty, typed, `@` with two tabs given, and
/// the model list.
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
    // The bar's window: as wide as the bar and its shadow's margins.
    return waitFor("the composer's window", 5_000, () => views().find((v) => Math.abs(v.rect.right - v.rect.left - px(876)) < 4));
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
  ps("postchars", bar.hwnd, "Compare these two @");
  // The tab list comes from the bar alone, without Chrome.
  await sleep(300);
  await shot("mention");
  from = lines();
  ps("postkey", bar.hwnd, "enter");
  ps("postkey", bar.hwnd, "enter");
  await waitFor("two tabs given", 15_000, () => (since(from).match(/ui: bar mentioned/g) ?? []).length >= 2);
  await shot("mention-chips");
  // The model chip ends the field's row: its chevron is 20 DIPs in from
  // the bar's right edge (margin 128, padding 12).
  from = lines();
  ps("postclick", bar.hwnd, px(876 - 128 - 12 - 12), px(128 + 1 + 26));
  await waitFor("the model list", 15_000, () => since(from).includes("ui: bar model list true"));
  await shot("models");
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
    views().find((v) => Math.abs(v.rect.right - v.rect.left - px(876)) < 4));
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
  files.stop(true);
});

const FRAMES = 8;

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
files.stop(true);
console.log(`screens in ${OUT}`);
