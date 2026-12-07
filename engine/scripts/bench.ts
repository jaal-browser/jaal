// `bun engine/scripts/bench.ts [--runs 5] [--tests start,memory,idle,scroll,tabs,gpu,scroll-tabs,interaction] [--compare-overlays]`:
// benchmarks jaal on the Windows engine. It prints one line per run and a median and range per
// number, and writes them to target/bench/engine-windows.json.
// --compare-overlays alternates modes and writes one result file per mode.
// --tests tabs --chrome <chrome.exe> compares the tab workload with the same Chromium version.
//
// Needs a built engine and `cargo build -p jaal-ui --release`.
//
// What each test measures:
// - start: from just before the process is created to the first tab's load
//   finishing (the engine's event), with bakeoff page 1 and the 5,000-row
//   sidebar. The engine has no first-paint event yet.
// - memory: 10 s after that, the private working set of the browser and
//   every process under it, added up. Private pages are counted once each;
//   shared ones not at all.
// - idle: CPU time the same processes use over the next 60 s, as a share of
//   one core.
// - tabs: browser and process-tree private working set and private commit,
//   after 1, 20 and 100 tabs have loaded from 10 loopback sites and settled
//   for 10 s at each count.
// - gpu: the tab workload plus the nominal bytes in jaal's D3D11 textures.
// - scroll: the UI scrolls its 5,000 rows by 40 px a frame for 5 s and marks
//   every frame it draws. Dropped frames are the
//   gaps longer than a frame at the display's refresh rate.
// - interaction: GPUI render intervals during the sidebar's peek animations
//   and during command bar typing, plus edit-to-next-render latency.
// - scroll-tabs: the tab workload, followed by wheel scrolling the real sidebar.
//
// Not here: tab switch (needs a page-shown event from the engine) and resize
// (the page is Chrome's to redraw, and Chrome's frames aren't marked).

import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { freemem } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import {
  EXE, SKIP_SETUP, UI_LIBRARY, children, devToolsFlag, devToolsPort, launch,
  profileDir, ps, psCommand, readLog, sharedRegion, sleep, stopTree, topLevel, waitFor, width,
} from "./accept";
import { DevTools, type Page, type Target } from "./daily-devtools";
import { REPO } from "./lib";

const defaultTests = ["start", "memory", "idle", "scroll"] as const;
const allTests = [...defaultTests, "tabs", "gpu", "scroll-tabs", "interaction"] as const;
const arg = (name: string) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : undefined;
};
const runs = Number(arg("runs") ?? 5);
const compareOverlays = process.argv.includes("--compare-overlays");
const chrome = arg("chrome");
type OverlayMode = "fix-a" | "gpui";
const tests: readonly string[] = arg("tests")?.split(",") ?? defaultTests;
const tabWorkload = tests.includes("tabs") || tests.includes("gpu") || tests.includes("scroll-tabs");
if (!Number.isInteger(runs) || runs < 1) throw new Error("--runs must be a positive integer");
if (tests.some((test) => !allTests.some((known) => known === test))) throw new Error(`unknown tests: ${tests.join(",")}`);
if (process.argv.includes("--chrome") && (!chrome || !existsSync(chrome) || !tabWorkload)) {
  throw new Error("--chrome needs a browser executable and a tab workload");
}
if (tabWorkload && freemem() < 3 * 1024 ** 3) {
  throw new Error("the tab workload requires 3 GiB of free RAM before launching a browser");
}
const out = join(REPO, "target", "bench");
mkdirSync(out, { recursive: true });

const ui = join(REPO, "target", "release", "jaal_ui.dll");
copyFileSync(ui, UI_LIBRARY);
const page = pathToFileURL(join(REPO, "bakeoff", "pages", "page-1.html")).href;
if (!existsSync(join(REPO, "bakeoff", "pages", "page-1.html"))) throw new Error("no bakeoff/pages; run `bun run pages`");

const refreshHz = Number(psCommand("(Get-CimInstance Win32_VideoController | Select-Object -First 1).CurrentRefreshRate")) || 60;

type Mark = { name: string; ms: number; pid: number };
function marks(log: string): Mark[] {
  if (!existsSync(log)) return [];
  return readFileSync(log, "utf8")
    .split("\n")
    .slice(0, -1)
    .filter(Boolean)
    .map((line) => JSON.parse(line) as Mark);
}

/// Private working set is resident RAM. Private bytes include paged-out memory.
type ProcessMemory = {
  cpu_s: number;
  private_mb: number;
  browser_private_mb: number;
  committed_mb: number;
  browser_committed_mb: number;
  processes: number;
};
function tree(pid: number): ProcessMemory {
  const text = psCommand(`
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
    $ids = @(${pid})
    for ($i = 0; $i -lt $ids.Count; $i++) { $ids += @($all | Where-Object { $_.ParentProcessId -eq $ids[$i] } | ForEach-Object { $_.ProcessId }) }
    $perf = Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess }
    $browser = $perf | Where-Object { $_.IDProcess -eq ${pid} } | Select-Object -First 1
    if (!$browser) { throw 'No browser process counters for ${pid}' }
    $cpu = (Get-Process -Id $ids -ErrorAction SilentlyContinue | Measure-Object -Property CPU -Sum).Sum
    @{
      cpu_s = $cpu
      private_mb = ($perf | Measure-Object -Property WorkingSetPrivate -Sum).Sum / 1MB
      browser_private_mb = $browser.WorkingSetPrivate / 1MB
      committed_mb = ($perf | Measure-Object -Property PrivateBytes -Sum).Sum / 1MB
      browser_committed_mb = $browser.PrivateBytes / 1MB
      processes = @($perf).Count
    } | ConvertTo-Json -Compress
  `);
  if (!text) throw new Error(`could not sample process ${pid}`);
  return JSON.parse(text) as ProcessMemory;
}

function start(name: string, env: Record<string, string>, overlay?: OverlayMode) {
  const log = join(out, `${name}.jsonl`);
  rmSync(log, { force: true });
  // Keeps a screen saver from starting mid-run: it would stop the window
  // from being composed.
  ps("wake");
  ps("move", 400 + Math.round(Math.random() * 200), 400);
  if (overlay && freemem() < 3 * 1024 ** 3) {
    throw new Error("the overlay comparison requires 3 GiB of free RAM before launching a browser");
  }
  const t0 = Date.now();
  const proc = launch(profileDir("engine-bench", name), {
    JAAL_UI_URL: page,
    JAAL_UI_FAKE_ROWS: "5000",
    JAAL_BENCH_LOG: log,
    ...(overlay ? { JAAL_UI_OVERLAYS: overlay } : {}),
    ...env,
  });
  return { proc, log, t0 };
}

type Sample = Record<string, number>;
const tabCounts = [1, 20, 100];
const fixtureDir = join(REPO, "bakeoff", "pages");
const fixtures = tabWorkload ? Array.from({ length: 10 }, (_, i) => Bun.file(join(fixtureDir, `page-${i + 1}.html`))) : [];
const fixtureIndex = (tab: number) => (tab - 1) % fixtures.length;
const tabServer = tabWorkload ? Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    const index = Number(new URL(request.url).pathname.match(/^\/tab\/(\d+)$/)?.[1]);
    if (!(index >= 1 && index <= tabCounts.at(-1)!)) return new Response(null, { status: 404 });
    return new Response(fixtures[fixtureIndex(index)], { headers: { "Content-Type": "text/html; charset=utf-8" } });
  },
}) : undefined;

async function waitForFixture(tab: Page, href: string) {
  const expression = `(() => {
    if (location.href !== ${JSON.stringify(href)} || document.readyState !== "complete" || !document.title || !document.body?.childElementCount) return 0;
    const end = performance.getEntriesByType("navigation")[0]?.loadEventEnd;
    return end ? performance.timeOrigin + end : 0;
  })()`;
  const deadline = Date.now() + 10_000;
  while (Date.now() < deadline) {
    try {
      const loadedAt = await tab.evaluate<number>(expression);
      if (loadedAt > 0) return loadedAt;
    } catch (error) {
      if (!/execution context was destroyed|cannot find context/i.test(String(error))) throw error;
    }
    await sleep(50);
  }
  throw new Error(`tab did not load its fixture: ${href}`);
}

async function measureTabs(name: string, overlay?: OverlayMode, chromeExe?: string) {
  const url = (index: number) => `http://fixture-${fixtureIndex(index)}.localhost:${tabServer!.port}/tab/${index}`;
  const profile = profileDir("engine-bench", name);
  const log = join(out, `${name}.jsonl`);
  const gpuLog = join(out, `${name}-gpu.jsonl`);
  const uiLog = join(out, `${name}-ui.log`);
  const measureGpu = tests.includes("gpu") && !chromeExe;
  const scrollTabs = tests.includes("scroll-tabs") && !chromeExe;
  rmSync(log, { force: true });
  rmSync(gpuLog, { force: true });
  rmSync(uiLog, { force: true });
  if (scrollTabs) ps("wake");
  const t0 = Date.now();
  const proc = Bun.spawn([
    chromeExe ?? EXE, `--user-data-dir=${profile}`, devToolsFlag(profile),
    "--no-first-run", "--no-default-browser-check", ...(chromeExe ? [url(1)] : [SKIP_SETUP]),
  ], {
    env: {
      ...process.env, JAAL_UI_URL: url(1), JAAL_UI_FAKE_ROWS: "0", JAAL_BENCH_LOG: log,
      ...(measureGpu ? { JAAL_BENCH_GPU_LOG: gpuLog } : {}),
      ...(scrollTabs ? { JAAL_BENCH_TAB_SCROLL: "1", JAAL_UI_LOG: uiLog } : {}),
      ...(overlay ? { JAAL_UI_OVERLAYS: overlay } : {}),
    },
    stdout: "ignore", stderr: "ignore",
  });
  const sample: Sample = {};
  let cdp: DevTools | undefined;
  try {
    const port = await waitFor("the browser's DevTools port", 30_000, () => {
      if (proc.exitCode !== null) throw new Error(`browser exited with ${proc.exitCode}`);
      return devToolsPort(profile);
    });
    const origin = `http://127.0.0.1:${port}`;
    const version = await (await fetch(`${origin}/json/version`, { signal: AbortSignal.timeout(5_000) })).json() as {
      Browser: string; webSocketDebuggerUrl: string;
    };
    cdp = await DevTools.connect(version.webSocketDebuggerUrl);
    const crashes: string[] = [];
    cdp.listen(({ method, params }) => {
      if (method === "Target.targetCrashed") crashes.push(String(params.targetId));
    });
    await cdp.send("Target.setDiscoverTargets", { discover: true });

    // The first tab is opened by the browser. Wait for its target before adding background tabs.
    let first: Target | undefined;
    const readyBy = Date.now() + 30_000;
    while (!first && Date.now() < readyBy) {
      first = (await cdp.pages()).find(({ url: href }) => href === url(1));
      if (!first) await sleep(100);
    }
    if (!first) throw new Error(`the browser never opened ${url(1)}`);
    const work = cdp;
    let opened = 0;
    for (const count of tabCounts) {
      while (opened < count) {
        const href = url(++opened);
        const { targetId } = opened === 1 ? first : await work.send<{ targetId: string }>("Target.createTarget", { url: "about:blank", background: true });
        const tab = await work.page(targetId);
        try {
          if (opened > 1) {
            const { errorText } = await tab.send<{ errorText?: string }>("Page.navigate", { url: href });
            if (errorText) throw new Error(`${href}: ${errorText}`);
          }
          const loadedAt = await waitForFixture(tab, href);
          if (opened === 1) sample.fixture_start_ms = loadedAt - t0;
        } finally {
          await tab.detach();
        }
      }
      await sleep(10_000);
      const pages = await work.pages();
      const expected = new Set(Array.from({ length: count }, (_, i) => url(i + 1)));
      if (pages.length !== count || pages.some(({ url: href }) => !expected.delete(href)) || crashes.length) {
        throw new Error(`expected ${count} loaded tabs, found ${pages.length} with ${crashes.length} crashes`);
      }
      const memory = tree(proc.pid);
      sample[`tabs_${count}_browser_private_mb`] = memory.browser_private_mb;
      sample[`tabs_${count}_total_private_mb`] = memory.private_mb;
      sample[`tabs_${count}_browser_committed_mb`] = memory.browser_committed_mb;
      sample[`tabs_${count}_total_committed_mb`] = memory.committed_mb;
      sample[`tabs_${count}_processes`] = memory.processes;
      if (measureGpu) {
        const windows = new Map<number, [number, number, number]>();
        const lines = readFileSync(gpuLog, "utf8").split("\n");
        // A write in progress can only affect the last, unterminated line.
        for (const line of lines.slice(0, -1)) {
          const [handle, atlas, buffers, paths] = JSON.parse(line) as [number, number, number, number];
          windows.set(handle, [atlas, buffers, paths]);
        }
        if (!windows.size) throw new Error("no GPUI texture measurements; rebuild jaal_ui.dll");
        for (const [index, kind] of ["atlas", "swap_chain", "paths"].entries()) {
          const bytes = [...windows.values()].reduce((sum, window) => sum + window[index], 0);
          sample[`tabs_${count}_gpui_${kind}_mb`] = bytes / 1024 ** 2;
        }
      }
      if (count === 1 && tests.includes("idle")) {
        const idleStart = performance.now();
        await sleep(60_000);
        sample.fixture_idle_cpu_pct = ((tree(proc.pid).cpu_s - memory.cpu_s) / (performance.now() - idleStart)) * 100_000;
      }
    }
    if (overlay && !marks(log).some(({ name }) => name === (overlay === "gpui" ? "overlay_shared" : "overlay_fix_a"))) {
      throw new Error(`${name} did not start in ${overlay} mode`);
    }
    if (scrollTabs) measureTabScroll(proc.pid, log, uiLog, sample);
    return { sample, version: version.Browser };
  } finally {
    cdp?.close();
    stopTree(proc.pid);
    await sleep(1500);
  }
}

function measureTabScroll(pid: number, log: string, uiLog: string, sample: Sample) {
  const main = topLevel(pid).find(({ owner }) => owner === "0");
  if (!main) throw new Error("could not find the browser window for the wheel test");
  const sidebar = marks(log).some(({ name }) => name === "overlay_shared")
    ? sharedRegion(main.hwnd, uiLog, "sidebar")
    : children(main.hwnd).find(({ visible, className }) => visible && className === "Zed::Window");
  if (!sidebar) throw new Error("could not find the sidebar for the wheel test");
  ps("front", main.hwnd);
  if (ps("foreground") !== main.hwnd) throw new Error("the benchmark browser is not in the foreground");
  const { left, right, top, bottom } = sidebar.rect;
  ps("wheel", Math.round((left + right) / 2), Math.round((top + bottom) / 2), "down", 26);
  const frames = marks(log).filter(({ name }) => name === "tab_scroll_frame").map(({ ms }) => ms);
  if (frames.length < 5) throw new Error(`the wheel moved the real sidebar on only ${frames.length} frames`);
  frameMetrics(sample, "tabs_scroll", frames);
}

function frameMetrics(sample: Sample, name: string, frames: number[]) {
  const intervals = frames.slice(1).map((t, i) => t - frames[i]);
  const budget = 1000 / refreshHz;
  sample[`${name}_frames`] = frames.length;
  sample[`${name}_dropped`] = intervals.reduce((n, d) => n + Math.max(0, Math.round(d / budget) - 1), 0);
  sample[`${name}_p95_ms`] = p95(intervals);
}

function p95(values: number[]) {
  return [...values].sort((a, b) => a - b)[Math.ceil(values.length * 0.95) - 1];
}

async function measureInteraction(run: number, overlay?: OverlayMode): Promise<Sample> {
  const name = `interaction-${run}${overlay ? `-${overlay}` : ""}`;
  const uiLog = join(out, `${name}-ui.log`);
  rmSync(uiLog, { force: true });
  const { proc, log } = start(name, { JAAL_UI_FAKE_ROWS: "0", JAAL_BENCH_FRAMES: "1", JAAL_UI_LOG: uiLog }, overlay);
  try {
    await waitFor("the first tab to load", 60_000, () => marks(log).some(({ name }) => name === "first_load"));
    const shared = marks(log).some(({ name }) => name === "overlay_shared");
    if (overlay && shared !== (overlay === "gpui")) throw new Error(`run ${run} did not start in ${overlay} mode`);
    const scale = Number((await waitFor("the window's scale", 10_000, () => readLog(uiLog).match(/scale: ([\d.]+)/)))[1]);
    const main = await waitFor("the browser window", 10_000, () => topLevel(proc.pid).find(({ owner }) => owner === "0"));
    const px = (dip: number) => Math.round(dip * scale);
    const gpuiChildren = () => children(main.hwnd).filter(({ visible, className }) => visible && className === "Zed::Window");
    const region = (regionName: string, dipWidth: number) => shared
      ? sharedRegion(main.hwnd, uiLog, regionName)
      : gpuiChildren().map((child) => ({ ...child, x: 0, y: 0 })).find(({ rect }) => Math.abs(width(rect) - px(dipWidth)) < 4);
    const sidebar = await waitFor("the sidebar", 5_000, () => region("sidebar", 236));

    ps("postclick", sidebar.hwnd, sidebar.x + px(90), sidebar.y + px(58));
    const bar = await waitFor("the command bar", 5_000, () => region("command-bar", 620 + 256));
    await sleep(500);
    const query = "> history downloads settings";
    ps("postchars", bar.hwnd, query);
    const edited = (entries: Mark[]) => entries.filter(({ name }) => name === "command_edit").map(({ ms }) => ms);
    const rendered = (entries: Mark[]) => entries.filter(({ name }) => name === "command_frame").map(({ ms }) => ms);
    const typing = await waitFor("each command bar edit and its frame", 5_000, () => {
      const entries = marks(log);
      const inputs = edited(entries);
      const frames = rendered(entries);
      return inputs.length === query.length && frames.at(-1)! >= inputs.at(-1)! ? { inputs, frames } : undefined;
    });
    const lastEdit = typing.inputs.at(-1)!;
    const lastFrame = typing.frames.find((time) => time >= lastEdit)!;
    const typingFrames = typing.frames.filter((ms) => ms >= typing.inputs[0] && ms <= lastFrame);
    if (typingFrames.length < 2) throw new Error(`command bar drew only ${typingFrames.length} typing frames`);
    const sample: Sample = { command_edit_to_render_p95_ms: p95(typing.inputs.map((input) => typingFrames.find((frame) => frame >= input)! - input)) };
    // A typing gap can include the interval between input events.
    sample.command_typing_frames = typingFrames.length;
    sample.command_typing_interval_p95_ms = p95(typingFrames.slice(1).map((time, i) => time - typingFrames[i]));
    ps("postkey", bar.hwnd, "esc");
    await waitFor("the command bar to close", 5_000, () => readLog(uiLog).includes("ui: command bar closed"));

    ps("postclick", sidebar.hwnd, sidebar.x + px(23), sidebar.y + px(21));
    const edge = await waitFor("the sidebar edge", 5_000, () => region("sidebar-edge", 8));
    ps("postmove", edge.hwnd, edge.x + px(4), edge.y + px(300));
    await waitFor("the sidebar to slide out", 5_000, () => readLog(uiLog).includes("ui: sidebar slid out in"));
    ps("postleave", edge.hwnd);
    await waitFor("the sidebar to slide away", 5_000, () => readLog(uiLog).includes("ui: sidebar slid away in"));

    for (const phase of ["sidebar_slide_out", "sidebar_slide_away"]) {
      const frames = marks(log).filter(({ name }) => name === phase).map(({ ms }) => ms);
      if (frames.length < 5) throw new Error(`${phase}: only ${frames.length} frame marks`);
      frameMetrics(sample, phase, frames);
    }
    return sample;
  } finally {
    stopTree(proc.pid);
    await sleep(1500);
  }
}

async function measure(run: number, overlay?: OverlayMode): Promise<Sample> {
  const sample: Sample = {};
  const suffix = overlay ? `-${overlay}` : "";
  const verifyOverlay = (log: string) => {
    if (overlay && !marks(log).some((mark) => mark.name === (overlay === "gpui" ? "overlay_shared" : "overlay_fix_a"))) {
      throw new Error(`run ${run} did not start in ${overlay} mode`);
    }
  };

  if (tests.some((t) => t === "start" || t === "memory" || t === "idle")) {
    const s = start(`run-${run}${suffix}`, {}, overlay);
    try {
      const loaded = await waitFor("the first tab to load", 60_000, () => marks(s.log).find((m) => m.name === "first_load"));
      verifyOverlay(s.log);
      const uiMain = marks(s.log).find((m) => m.name === "ui_main");
      sample.start_ms = loaded.ms - s.t0;
      if (uiMain) sample.start_to_ui_ms = uiMain.ms - s.t0;
      if (tests.includes("memory") || tests.includes("idle")) {
        await sleep(10_000);
        const before = tree(s.proc.pid);
        sample.memory_mb = before.private_mb;
        sample.browser_memory_mb = before.browser_private_mb;
        sample.processes = before.processes;
        if (tests.includes("idle")) {
          const t = Date.now();
          await sleep(60_000);
          const after = tree(s.proc.pid);
          sample.idle_cpu_pct = ((after.cpu_s - before.cpu_s) / ((Date.now() - t) / 1000)) * 100;
        }
      }
      // The numbers mean nothing if the browser died on the way.
      if (s.proc.exitCode !== null) throw new Error(`the browser exited with code ${s.proc.exitCode}`);
    } finally {
      stopTree(s.proc.pid);
      await sleep(1500);
    }
  }

  if (tests.includes("scroll")) {
    const s = start(`scroll-${run}${suffix}`, { JAAL_BENCH_SCROLL: "1", JAAL_BENCH_FRAMES: "1" }, overlay);
    // The UI quits by itself when its 5 s are up.
    const code = await Promise.race([s.proc.exited, sleep(60_000).then(() => "timeout" as const)]);
    if (code === "timeout") stopTree(s.proc.pid);
    const frames = marks(s.log)
      .filter((m) => m.name === "frame")
      .map((m) => m.ms)
      .sort((a, b) => a - b);
    if (code !== 0 || frames.length < 60) throw new Error(`scroll run ${run}: exit ${code}, ${frames.length} frame marks`);
    verifyOverlay(s.log);
    // A gap of 2.4 budgets is 1 missed frame, 3.4 is 2, and so on (the
    // bake-off's rule).
    frameMetrics(sample, "scroll", frames);
    await sleep(1500);
  }

  if (tests.includes("interaction")) Object.assign(sample, await measureInteraction(run, overlay));
  console.log(`run ${run}${suffix}: ${Object.entries(sample).map(([k, v]) => `${k} ${v.toFixed(1)}`).join(", ")}`);
  return sample;
}

const median = (values: number[]) => {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
};
function report(samples: Sample[], variant?: string, version?: string) {
  const summary: Record<string, { median: number; min: number; max: number }> = {};
  for (const key of Object.keys(samples[0] ?? {})) {
    const values = samples.map((s) => s[key]);
    summary[key] = { median: median(values), min: Math.min(...values), max: Math.max(...values) };
    console.log(`${variant ? `${variant} ` : ""}${key}: median ${summary[key].median.toFixed(1)}, range ${summary[key].min.toFixed(1)} to ${summary[key].max.toFixed(1)}`);
  }
  const path = join(out, variant ? `engine-windows-${variant}.json` : "engine-windows.json");
  const overlay = variant === "fix-a" || variant === "gpui" ? variant : undefined;
  writeFileSync(path, JSON.stringify({ runs, refreshHz, overlay, version, samples, summary }, null, 2));
  console.log(`display ${refreshHz} Hz; wrote ${path}`);
}

const modes: (OverlayMode | undefined)[] = compareOverlays ? ["fix-a", "gpui"] : [undefined];
const results = new Map(modes.map((mode) => [mode, [] as Sample[]]));
const versions = new Map<OverlayMode | undefined, string>();
const chromeSamples: Sample[] = [];
let chromeVersion: string | undefined;
try {
  for (let run = 1; run <= runs; run++) {
    for (const mode of modes) {
      const sample = await measure(run, mode);
      if (tabWorkload) {
        const tabs = await measureTabs(`tabs-${run}${mode ? `-${mode}` : ""}`, mode);
        Object.assign(sample, tabs.sample);
        versions.set(mode, tabs.version);
        console.log(`tabs run ${run} ${mode ?? "jaal"} (${tabs.version}): ${JSON.stringify(tabs.sample)}`);
      }
      results.get(mode)!.push(sample);
    }
    if (chrome) {
      const tabs = await measureTabs(`chrome-tabs-${run}`, undefined, resolve(chrome));
      chromeVersion = tabs.version;
      chromeSamples.push(tabs.sample);
      console.log(`tabs run ${run} Chrome (${chromeVersion}): ${JSON.stringify(tabs.sample)}`);
      for (const version of versions.values()) {
        if (version.split("/").at(-1) !== chromeVersion.split("/").at(-1)) {
          throw new Error(`compare matching browser versions: jaal ${version}, Chrome ${chromeVersion}`);
        }
      }
    }
  }
} finally {
  tabServer?.stop(true);
}
for (const [mode, samples] of results) report(samples, mode, versions.get(mode));
if (chrome) report(chromeSamples, "chrome", chromeVersion);
