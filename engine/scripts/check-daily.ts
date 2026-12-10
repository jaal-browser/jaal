// bun engine/scripts/check-daily.ts
// Windows, internet, a built engine and jaal_ui.dll, and about 35 minutes.
// Each run uses its own profile and leaves its timeline under target/daily.

import assert from "node:assert/strict";
import { dlopen, FFIType, ptr } from "bun:ffi";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { freemem, getPriority, setPriority } from "node:os";
import { basename, join } from "node:path";
import {
  EXE, UI_LIBRARY, barWindowWidth, children, devToolsFlag, escapeBar, finish, inBackground, ps, readDevToolsPortFile,
  readLog, record, sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground, width,
} from "./accept";
import { DevTools, Page, type Target } from "./daily-devtools";
import { DailyReport, type Sample } from "./daily-report";
import { REPO } from "./lib";

const WIKIPEDIA = "https://www.wikipedia.org/";
const RFC = "https://www.rfc-editor.org/rfc/rfc1149.txt";
const RFC_HTML = "https://www.rfc-editor.org/rfc/rfc1149.html";
const RFC_SHA256 = "a8660fa4f47bd5e3db1cd5d5baad983d8b6f3f1e8a1a04b8552f3c2ce8f33c18";
const VIDEO = "https://media.w3.org/2010/05/sintel/trailer.webm";
const EXTENSION = "eimadpbcbfnmbkopoojfekhnkhdbieeh"; // Dark Reader
const STORE = `https://chromewebstore.google.com/detail/dark-reader/${EXTENSION}`;
const MIB = 1024 ** 2;
const SOAK_MINUTES = 30;

type Site = { name: string; url: string; redirects?: string[] };
const spaces: Site[][] = [
  [
    { name: "Wikipedia", url: WIKIPEDIA, redirects: ["en.wikipedia.org"] },
    { name: "Google", url: "https://www.google.com/" },
    { name: "YouTube", url: "https://www.youtube.com/", redirects: ["consent.youtube.com"] },
    { name: "Sintel trailer", url: VIDEO },
    { name: "Gmail sign-in", url: "https://accounts.google.com/ServiceLogin?service=mail" },
    { name: "Proton Mail sign-in", url: "https://account.proton.me/mail" },
    { name: "GOV.UK", url: "https://www.gov.uk/" },
    { name: "Target", url: "https://www.target.com/" },
    { name: "The Guardian", url: "https://www.theguardian.com/us" },
    { name: "NPR", url: "https://www.npr.org/" },
    { name: "OpenStreetMap", url: "https://www.openstreetmap.org/" },
    { name: "NASA", url: "https://www.nasa.gov/" },
    { name: "Internet Archive", url: "https://archive.org/" },
  ],
  [
    { name: "GitHub", url: "https://github.com/" },
    { name: "MDN", url: "https://developer.mozilla.org/en-US/" },
    { name: "Google Docs", url: "https://workspace.google.com/products/docs/" },
    { name: "Excalidraw", url: "https://excalidraw.com/" },
    { name: "web.dev", url: "https://web.dev/" },
    { name: "W3C", url: "https://www.w3.org/" },
    { name: "RFC Editor", url: RFC },
    { name: "Python docs", url: "https://docs.python.org/3/" },
    { name: "Rust docs", url: "https://doc.rust-lang.org/book/" },
    { name: "PyPI", url: "https://pypi.org/" },
    { name: "Hacker News", url: "https://news.ycombinator.com/" },
    { name: "Chrome Web Store", url: STORE },
  ],
];

const runs = join(REPO, "target", "daily");
const profiles = join(REPO, "target", "profiles", "engine-daily");
mkdirSync(runs, { recursive: true });
mkdirSync(profiles, { recursive: true });
const report = new DailyReport(mkdtempSync(join(runs, "run-")));
const profile = join(profiles, basename(report.directory));
const downloads = join(profile, "downloads");
const tabs = new Map<string, string>();

function result(name: string, ok: boolean, detail: string) {
  report.log(name, ok ? "PASS" : "FAIL", detail);
  record(name, ok, detail);
}

async function check(name: string, run: () => Promise<string>, browser?: Browser) {
  if (browser) requireBrowser(browser);
  try {
    const detail = await run();
    if (browser) requireBrowser(browser);
    result(name, true, detail);
  } catch (error) {
    if (browser) requireBrowser(browser, name);
    result(name, false, error instanceof Error ? error.message : String(error));
  }
}

class WaitTimeout extends Error {}
class TemporarySiteError extends Error {}

async function until<T>(what: string, duration: number, probe: () => Promise<T | false | undefined>): Promise<T> {
  const deadline = performance.now() + duration;
  do {
    const value = await probe();
    if (value) return value;
    await sleep(200);
  } while (performance.now() < deadline);
  throw new WaitTimeout(`timed out waiting for ${what}`);
}

async function memory(pid: number, minute: number): Promise<Sample> {
  // WorkingSetPrivate is the same counter as bench.ts. Summing it avoids
  // counting the same shared Chromium pages once for each renderer.
  const command = `
    $ErrorActionPreference = 'Stop'
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    $queue = [System.Collections.Generic.Queue[int]]::new()
    $queue.Enqueue(${pid})
    while ($queue.Count) {
      $parent = $queue.Dequeue()
      if ($ids.Add($parent)) {
        foreach ($child in $all) {
          if ($child.ParentProcessId -eq $parent) { $queue.Enqueue($child.ProcessId) }
        }
      }
    }
    $counters = Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids.Contains([int]$_.IDProcess) }
    $root = $counters | Where-Object IDProcess -eq ${pid}
    if (!$root -or $root.WorkingSetPrivate -le 0) { throw 'browser private working set is missing' }
    @{
      browserMiB = $root.WorkingSetPrivate / 1MB
      treeMiB = ($counters | Measure-Object -Property WorkingSetPrivate -Sum).Sum / 1MB
    } | ConvertTo-Json -Compress
  `;
  const proc = Bun.spawn(["powershell", "-NoProfile", "-Command", command], {
    stdout: "pipe", stderr: "pipe", timeout: 15_000,
  });
  const [code, out, err] = await Promise.all([proc.exited, proc.stdout.text(), proc.stderr.text()]);
  assert.equal(code, 0, `reading private working set: ${err.trim()}`);
  const sample: Sample = { minute, ...JSON.parse(out) };
  assert.ok(sample.treeMiB >= sample.browserMiB && sample.browserMiB > 0, `invalid memory sample: ${out.trim()}`);
  return sample;
}

type Browser = Awaited<ReturnType<typeof start>>;

function requireBrowser(browser: Browser, check?: string) {
  if (browser.running.exitCode === null && browser.cdp.connected) return;
  const stopped = browser.running.exitCode === null ? "DevTools disconnected" : `browser exited with code ${browser.running.exitCode}`;
  const fatal = readLog(browser.engineLog).split(/\r?\n/).find((line) => line.includes(":FATAL:"));
  throw new Error(`${stopped}${check ? ` during ${check}` : ""}${fatal ? `\n${fatal}` : ""}`);
}

async function start(label: string, initial: boolean) {
  const log = join(report.directory, `${label}-ui.log`);
  const engineLog = join(report.directory, `${label}-engine.log`);
  rmSync(log, { force: true });
  const running = Bun.spawn([
    EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), "--lang=en-US", ...inBackground(),
  ], {
    env: { ...process.env, JAAL_UI_URL: initial ? "about:blank" : "", JAAL_UI_LOG: log },
    stdout: "ignore", stderr: Bun.file(engineLog),
  });
  const foreground = watchForeground(running.pid, label, result);
  let cdp: DevTools | undefined;
  const crashed: string[] = [];
  const targetUrls = new Map<string, string>();
  try {
    setPriority(running.pid, 19);
    assert.equal(getPriority(running.pid), 19, "browser process must run at Idle priority");
    const [port, path] = await waitFor("the browser's DevTools endpoint", 45_000, () => {
      assert.equal(running.exitCode, null, `browser exited. See ${engineLog}`);
      const lines = readDevToolsPortFile(profile).trim().split(/\r?\n/);
      return lines.length === 2 && lines[1].startsWith("/devtools/browser/") ? lines : undefined;
    });
    cdp = await DevTools.connect(`ws://127.0.0.1:${port}${path}`);
    cdp.listen(({ method, params }) => {
      if (method === "Target.targetCreated" || method === "Target.targetInfoChanged") {
        const target = params.targetInfo as Target;
        targetUrls.set(target.targetId, target.url);
      }
      if (method !== "Target.targetCrashed") return;
      const id = String(params.targetId);
      const crash = `${targetUrls.get(id) || id}: ${params.status}, exit ${params.errorCode}`;
      crashed.push(crash);
      result(`${label}: renderer crash`, false, crash);
    });
    await cdp.send("Target.setDiscoverTargets", { discover: true });
    const version = await cdp.send<{ product: string }>("Browser.getVersion");
    report.log(label, "INFO", `${version.product}, PID ${running.pid}, Idle priority, ${EXE}`);
    const main = await waitFor("the browser window", 30_000, () => topLevel(running.pid).find((w) => w.owner === "0"));
    const size = await waitFor("the sidebar's scale and height", 10_000, () => {
      const text = readLog(log);
      const scale = text.match(/scale: ([\d.]+)/);
      const height = text.match(/client_height: (\d+)/);
      return scale && height && { scale: Number(scale[1]), height: Number(height[1]) };
    });
    return { running, foreground, cdp, main, log, engineLog, crashed, ...size };
  } catch (error) {
    cdp?.close();
    if (running.exitCode === null) stopTree(running.pid);
    await running.exited;
    foreground();
    throw error;
  }
}

function sidebar(browser: Browser) {
  const window = children(browser.main.hwnd)
    .filter((c) => c.visible && c.className === "Zed::Window")
    .sort((a, b) => (b.rect.bottom - b.rect.top) - (a.rect.bottom - a.rect.top))[0];
  assert.ok(window, "no sidebar window");
  return window.hwnd;
}

const latestSpace = (browser: Browser) => [...readLog(browser.log).matchAll(/^ui: space (\d+)$/gm)].at(-1)?.[1];
const lastActive = (text: string) => text.split(/\r?\n/)
  .filter((line) => line.startsWith("TabState") && line.includes("active: true"))
  .at(-1)?.match(/url: ("(?:[^"\\]|\\.)*")/)?.[1];

async function newSpace(browser: Browser) {
  const px = (dip: number) => Math.round(dip * browser.scale);
  const hwnd = sidebar(browser);
  // The sidebar's footer has the + button at the right, as in check-space-swipe.
  ps("postclick", hwnd, px(208), px(browser.height - 21));
  await waitFor("the second space", 5_000, () => latestSpace(browser) === "2");
  ps("postkey", hwnd, "enter");
}

async function newPage(browser: Browser) {
  const { targetId } = await browser.cdp.send<{ targetId: string }>("Target.createTarget", { url: "about:blank" });
  return browser.cdp.page(targetId);
}

type DocumentState = {
  href: string;
  title: string;
  timeOrigin: number;
  complete: boolean;
  status: number;
  hasContent: boolean;
};
const documentState = (page: Page) => page.evaluate<DocumentState>(`(() => {
  // Sites built with web components can render a page with an empty body.innerText.
  function hasShadowContent(root) {
    return [...root.querySelectorAll("*")].some((element) => {
      const content = root instanceof ShadowRoot && (element.innerText?.trim() || element.matches("video, canvas"));
      return (content && element.checkVisibility({ checkVisibilityCSS: true })) ||
        (element.shadowRoot && hasShadowContent(element.shadowRoot));
    });
  }
  const nav = performance.getEntriesByType("navigation")[0];
  return {
    href: location.href, title: document.title, status: nav?.responseStatus, timeOrigin: performance.timeOrigin,
    complete: document.readyState === "complete" && nav?.loadEventEnd > 0,
    hasContent: Boolean(document.body?.innerText.trim() || document.querySelector("video, canvas") ||
      (document.body && hasShadowContent(document.body))),
  };
})()`).catch((error: Error) => {
  // A site can replace the execution context between Page.navigate and the
  // first observation. Wait for the final document, with the same deadline.
  if (/execution context was destroyed|inspected target navigated or closed|cannot find context/i.test(error.message)) return undefined;
  throw error;
});

async function visit(page: Page, site: Site) {
  const previousDocument = (await documentState(page))?.timeOrigin;
  const { errorText } = await page.send<{ errorText?: string }>("Page.navigate", { url: site.url });
  assert.equal(errorText, undefined, `${site.url}: ${errorText}`);
  const hosts = [new URL(site.url).hostname, ...(site.redirects ?? [])];
  const loaded = await until(`the load event and page content on ${site.url}`, 45_000, async () => {
    const state = await documentState(page);
    if (!state || state.timeOrigin === previousDocument) return false;
    assert.ok(!state.href.startsWith("chrome-error:"), `Chromium error page for ${site.url}`);
    if (!state.complete || state.href === "about:blank") return false;
    assert.ok(hosts.includes(new URL(state.href).hostname), `unexpected redirect: ${state.href}`);
    if (state.status === 429 || state.status >= 500) {
      throw new TemporarySiteError(`HTTP ${state.status} at ${state.href}`);
    }
    assert.ok(state.status >= 200 && state.status < 300, `HTTP ${state.status} at ${state.href}`);
    assert.ok(!/^(just a moment|attention required|access denied|request blocked|aw, snap|site can't be reached)/i.test(state.title),
      `blocked or error page at ${state.href} (${state.title})`);
    if (!state.hasContent) return false;
    return state;
  });
  assert.equal(new URL(loaded.href).protocol, "https:", loaded.href);
  return loaded;
}

async function visitWithRetry(page: Page, site: Site) {
  try {
    return await visit(page, site);
  } catch (error) {
    if (!(error instanceof WaitTimeout || error instanceof TemporarySiteError)) throw error;
    report.log(`load ${site.name}`, "INFO", `${error.message}. Retrying once.`);
    console.log(`Retrying ${site.name}: ${error.message}`);
    await sleep(10_000);
    return visit(page, site);
  }
}

async function screenshot(page: Page, name: string) {
  const { data } = await page.send<{ data: string }>("Page.captureScreenshot", { format: "png", fromSurface: true });
  assert.ok(Buffer.from(data, "base64").subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])));
  report.screenshot(name, data);
}

function tabId(name: string) {
  const id = tabs.get(name);
  assert.ok(id, `${name} has no tab`);
  return id;
}

// An attached debugger can keep a tab from being discarded. Keep page
// sessions only while driving them. The browser still reports crashes.
async function withPage<T>(browser: Browser, id: string, run: (page: Page) => Promise<T>) {
  const page = await browser.cdp.page(id);
  try {
    return await run(page);
  } finally {
    await page.detach();
  }
}

function withTab<T>(browser: Browser, name: string, run: (page: Page) => Promise<T>) {
  return withPage(browser, tabId(name), run);
}

async function activate(browser: Browser, page: Page) {
  const target = (await browser.cdp.pages()).find((info) => info.targetId === page.id);
  assert.ok(target, `no target for ${page.id}`);
  await page.send("Page.bringToFront");
  await waitFor(`the active tab at ${target.url}`, 5_000, () => lastActive(readLog(browser.log)) === JSON.stringify(target.url));
  return target;
}

type Overlay = "find-bar" | "command-bar";

async function closeOverlay(browser: Browser, hwnd: string, overlay: Overlay) {
  await (overlay === "command-bar" ? escapeBar(hwnd, browser.log) : ps("postkey", hwnd, "esc"));
  await waitFor("the overlay to close", 5_000, () =>
    sharedOverlayRequested()
      ? !sharedRegion(browser.main.hwnd, browser.log, overlay)
      : !children(browser.main.hwnd).some((c) => c.hwnd === hwnd && c.visible),
  );
}

async function openOverlay(browser: Browser, page: Page, key: "f" | "k", dip: () => number) {
  const overlay = key === "f" ? "find-bar" : "command-bar";
  await activate(browser, page);
  await page.key(key, key.toUpperCase().charCodeAt(0), 2);
  return waitFor(`Ctrl+${key.toUpperCase()} overlay`, 5_000, () =>
    sharedOverlayRequested()
      ? sharedRegion(browser.main.hwnd, browser.log, overlay)
      : children(browser.main.hwnd).find((c) => c.visible && c.className === "Zed::Window"
        && Math.abs(width(c.rect) - dip() * browser.scale) < 4),
  );
}

async function searchAndHistory(browser: Browser, page: Page) {
  const startPage = await activate(browser, page);
  assert.equal(startPage.url, WIKIPEDIA);
  const query = "history of sourdough bread";
  const point = await page.evaluate<{ x: number; y: number } | null>(`(() => {
    const box = document.querySelector("#searchInput");
    if (!box) return null;
    const rect = box.getBoundingClientRect();
    // The donation panel can cover the right side of the search box.
    const x = rect.x + Math.min(24, rect.width / 2);
    const y = rect.y + rect.height / 2;
    return document.elementFromPoint(x, y) === box ? { x, y } : null;
  })()`);
  assert.ok(point, "Wikipedia's search field is missing");
  await page.click(point.x, point.y);
  const renderer = children(browser.main.hwnd).find((c) => c.visible && c.className === "Chrome_RenderWidgetHostHWND");
  assert.ok(renderer, "no visible Chromium page HWND for posted keys");
  ps("postchars", renderer.hwnd, query);
  await until("the exact posted search text", 5_000, () => page.evaluate<boolean>(
    `document.activeElement?.id === "searchInput" && document.activeElement.value === ${JSON.stringify(query)}`,
  ));
  ps("postkey", renderer.hwnd, "enter");
  let lastUrl = "";
  let stableSince = performance.now();
  const results = await until("Wikipedia's search results", 20_000, async () => {
    const state = await documentState(page);
    if (!state?.complete || state.href === WIKIPEDIA) return false;
    const url = new URL(state.href);
    assert.equal(url.hostname, "en.wikipedia.org");
    assert.equal(url.searchParams.get("search"), query);
    assert.equal(state.status, 200);
    // Wikipedia can add its default filters to the URL after its first load.
    if (lastUrl !== state.href) {
      lastUrl = state.href;
      stableSince = performance.now();
    }
    if (performance.now() - stableSince < 1_000) return false;
    return await page.evaluate<boolean>('!!document.querySelector(".mw-search-results .mw-search-result")') && state.href;
  });
  await screenshot(page, "wikipedia-results");
  result("search with posted keys", true, results);

  const { currentIndex, entries } = await page.send<{ currentIndex: number; entries: { url: string }[] }>("Page.getNavigationHistory");
  const startIndex = entries.slice(0, currentIndex).findLastIndex(({ url }) => url === startPage.url);
  assert.equal(entries[currentIndex]?.url, results);
  assert.ok(startIndex >= 0 && currentIndex - startIndex <= 4, "the search results should follow the Wikipedia home page in history");
  for (const [key, code, step, end] of [["ArrowLeft", 0x25, -1, startIndex], ["ArrowRight", 0x27, 1, currentIndex]] as const) {
    for (let index = step === -1 ? currentIndex : startIndex; index !== end;) {
      index += step;
      const { url } = entries[index];
      await page.key(key, code, 1);
      await until(`history navigation to ${url}`, 15_000, async () => {
        const state = await documentState(page);
        if (!state?.complete || state.href !== url) return false;
        const history = await page.send<{ currentIndex: number }>("Page.getNavigationHistory");
        return history.currentIndex === index;
      });
    }
  }
  return `back to ${startPage.url}, forward to ${results}`;
}

async function playVideo(browser: Browser, page: Page) {
  await activate(browser, page);
  const time = () => page.evaluate<number | null>('document.querySelector("video")?.currentTime ?? null');
  await page.evaluate(
    `(async () => {
      const video = document.querySelector("video");
      if (!video) throw new Error("no video element");
      video.pause();
      video.currentTime = 0;
      await video.play();
    })()`, true,
  );
  const start = await time();
  assert.ok(start !== null && start < 2, `video failed to start near zero: ${start}`);
  const started = performance.now();
  try {
    await sleep(5_000);
    await screenshot(page, "sintel-trailer");
    await sleep(Math.max(0, 30_000 - (performance.now() - started)));
    const end = await time();
    assert.ok(end !== null && end - start >= 27, `video advanced from ${start} to ${end} during 30 s of playback`);
    assert.ok(await page.evaluate<boolean>('!document.querySelector("video").paused && !document.querySelector("video").error'));
    // A globally muted tab is never audible to Chrome (see check-media.ts).
    const states = readLog(browser.log).split(/\r?\n/).filter((line) => line.startsWith("TabState") && line.includes(VIDEO));
    assert.ok(states.some((line) => line.includes("audible: false")), "no muted state observed for the video tab");
    assert.ok(!states.some((line) => line.includes("audible: true")), "the video tab was audible despite --mute-audio");
    return `currentTime advanced ${(end - start).toFixed(1)} s in 30 s with --mute-audio`;
  } finally {
    await page.evaluate('document.querySelector("video")?.pause()');
  }
}

async function downloadRfc(browser: Browser, page: Page) {
  await activate(browser, page);
  // Save the real document through an HTML download link. Chrome still
  // handles the request and jaal still receives the normal download events.
  await page.evaluate(`(() => {
    const link = document.createElement("a");
    link.href = ${JSON.stringify(RFC)};
    link.download = "rfc1149.txt";
    document.body.append(link);
    link.click();
    link.remove();
  })()`, true);
  const file = join(downloads, "rfc1149.txt");
  await waitFor("RFC 1149 to finish downloading", 30_000, () =>
    existsSync(file) && /rfc1149\.txt Complete/.test(readLog(browser.log)),
  );
  const body = readFileSync(file);
  assert.equal(new Bun.CryptoHasher("sha256").update(body).digest("hex"), RFC_SHA256, "downloaded RFC 1149 bytes");
  return `rfc1149.txt saved in the test profile, ${body.length} bytes, SHA-256 matched`;
}

async function findInPage(browser: Browser, page: Page) {
  const bar = await openOverlay(browser, page, "f", () => 348);
  const match = "avian carriers";
  const mark = readLog(browser.log).length;
  try {
    ps("postchars", bar.hwnd, match);
    // RFC 1149 is immutable. This phrase occurs five times in the text.
    await waitFor("the first of five matches in RFC 1149", 5_000, () => /ui: found 1 of 5\b/.test(readLog(browser.log).slice(mark)));
    ps("postkey", bar.hwnd, "enter");
    await waitFor("the second of five matches in RFC 1149", 5_000, () => /ui: found 2 of 5\b/.test(readLog(browser.log).slice(mark)));
  } finally {
    await closeOverlay(browser, bar.hwnd, "find-bar");
  }
  const selected = await page.evaluate<string>("window.getSelection().toString()");
  assert.equal(selected.toLowerCase(), match);
  return `"${selected}" selected, match 2 of 5`;
}

async function suggestions(browser: Browser, page: Page) {
  // Leave the text version in history so this exercises history suggestions
  // even when Chromium would rank an open-tab suggestion higher.
  await visit(page, { name: "RFC 1149 (HTML)", url: RFC_HTML });
  const bar = await openOverlay(browser, page, "k", () => barWindowWidth(browser.log, 1));
  const mark = readLog(browser.log).length;
  try {
    ps("postchars", bar.hwnd, "rfc1149.txt");
    return await waitFor("the visited RFC 1149 URL among the command bar suggestions", 15_000, () => {
      const rows = readLog(browser.log).slice(mark).split(/\r?\n/);
      return rows.find((line) => line.startsWith('ui: suggestions for "rfc1149.txt":') && line.includes(`history ${RFC}`));
    });
  } finally {
    await closeOverlay(browser, bar.hwnd, "command-bar");
  }
}

async function installExtension(browser: Browser, page: Page) {
  await activate(browser, page);
  await until("the Web Store's enabled Add to Chrome button", 45_000, () => page.evaluate<boolean>(`(() => {
    const button = [...document.querySelectorAll("button")].find((b) => /add to chrome/i.test(b.textContent));
    if (!button || button.disabled) return false;
    button.click();
    return true;
  })()`, true));
  const dialog = await waitFor("Chrome's extension install dialog", 15_000, () =>
    topLevel(browser.running.pid).find((w) => w.owner === browser.main.hwnd),
  );
  // The install dialog deliberately ignores the first moments of input.
  await sleep(1_500);
  const [x, y] = ps("buttonpoint", dialog.hwnd, "Add extension").split(/\s+/).map(Number);
  assert.ok(Number.isFinite(x) && Number.isFinite(y), "no client coordinates for Add extension");
  ps("postclick", dialog.hwnd, x, y);
  await waitFor("Dark Reader's installed files", 30_000, () => existsSync(join(profile, "Default", "Extensions", EXTENSION)));
  const settings = await newPage(browser);
  try {
    await settings.send("Page.navigate", { url: "chrome://extensions/" });
    await until("Dark Reader's checked enable switch in chrome://extensions", 15_000, () => settings.evaluate<boolean>(`(() => {
      const manager = document.querySelector("extensions-manager")?.shadowRoot;
      const list = manager?.querySelector("extensions-item-list")?.shadowRoot;
      const item = [...(list?.querySelectorAll("extensions-item") ?? [])].find((item) => item.id === "${EXTENSION}");
      return item?.shadowRoot?.querySelector("#enableToggle")?.checked === true;
    })()`));
  } finally {
    await browser.cdp.send("Target.closeTarget", { targetId: settings.id });
  }
  assert.equal(ps("enabled", browser.main.hwnd), "1", "browser window is disabled after install");
  return `Dark Reader (${EXTENSION}) is enabled in the extensions manager`;
}

async function consentBanner(browser: Browser, page: Page) {
  await activate(browser, page);
  await until("the GOV.UK cookie banner", 12_000, () => page.evaluate<boolean>(`(() => {
    const banner = document.querySelector('#global-cookie-message[aria-label="Cookies on GOV.UK"]');
    const button = banner?.querySelector("button[data-accept-cookies]");
    return button?.textContent.trim() === "Accept additional cookies"
      && button.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  })()`));
  await screenshot(page, "govuk-cookie-banner");
  return 'GOV.UK shows the cookie banner and "Accept additional cookies" button';
}

// WM_NULL answers only when the native window's UI thread processes the
// message. The watchdog runs during CDP calls and the minute-long waits.
function watchResponsiveness(browser: Browser) {
  const user32 = dlopen("user32.dll", {
    SendMessageTimeoutW: {
      args: [FFIType.ptr, FFIType.u32, FFIType.u64, FFIType.i64, FFIType.u32, FFIType.u32, FFIType.ptr],
      returns: FFIType.u64,
    },
  });
  const reply = new BigUint64Array(1);
  const hwnd = Number(browser.main.hwnd);
  const start = performance.now();
  let failure: string | undefined;
  function ping() {
    if (failure) return;
    const now = performance.now();
    const ok = user32.symbols.SendMessageTimeoutW(hwnd, 0, 0n, 0n, 0x1, 5_000, ptr(reply)); // SMTO_BLOCK
    if (!ok) {
      failure = browser.running.exitCode === null
        ? `UI window failed its 5 s message probe at ${((now - start) / 1000).toFixed(1)} s`
        : `browser exited during the soak (${browser.running.exitCode})`;
      result("soak: UI thread responds", false, failure);
    }
  }
  ping();
  const timer = setInterval(ping, 1_000);
  return {
    verify() { assert.equal(failure, undefined, failure); },
    stop() { clearInterval(timer); user32.close(); },
  };
}

const median = (values: number[]) => values.sort((a, b) => a - b)[Math.floor(values.length / 2)];

async function soak(browser: Browser) {
  const watchdog = watchResponsiveness(browser);
  const started = performance.now();
  const pages = [...tabs.values()];
  try {
    for (let minute = 0; minute <= SOAK_MINUTES; minute++) {
      while (performance.now() < started + minute * 60_000) {
        watchdog.verify();
        await sleep(Math.min(1_000, started + minute * 60_000 - performance.now()));
      }
      watchdog.verify();
      const sample = await memory(browser.running.pid, minute);
      report.samples.push(sample);
      const detail = `browser ${sample.browserMiB.toFixed(1)} MiB, total ${sample.treeMiB.toFixed(1)} MiB`;
      report.log(`soak minute ${minute}`, "SAMPLE", detail);
      console.log(`soak minute ${minute}/${SOAK_MINUTES}: ${detail}`);
      if (minute < SOAK_MINUTES) {
        await check(`soak minute ${minute}: switch tab and scroll`, async () => {
          return withPage(browser, pages[minute % pages.length], async (page) => {
            const target = await activate(browser, page);
            if (target.url !== VIDEO) {
              await page.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: 300, y: 250, deltaY: minute % 2 ? 160 : -160, deltaX: 0 });
            }
            return target.url;
          });
        }, browser);
      }
    }
    watchdog.verify();
    result("soak: UI thread responds", true, "native window answered throughout the 30-minute soak");
  } finally {
    watchdog.stop();
  }

  // Compare the median of minutes 3–7 with 26–30. That gives initial
  // caches time to settle and ignores isolated renderer spikes. A whole
  // extra heavy tab can cost hundreds of MiB. Allow 512 MiB in the tree
  // and 128 MiB in the long-lived browser process, or 25% if higher.
  for (const [field, floor] of [["browserMiB", 128], ["treeMiB", 512]] as const) {
    const baseline = median(report.samples.slice(3, 8).map((s) => s[field]));
    const end = median(report.samples.slice(-5).map((s) => s[field]));
    const growth = end - baseline;
    const limit = Math.max(floor, baseline * 0.25);
    result(`soak memory: ${field === "browserMiB" ? "browser process" : "browser and children"}`, growth <= limit,
      `median ${baseline.toFixed(1)} to ${end.toFixed(1)} MiB, change ${growth.toFixed(1)} MiB, limit +${limit.toFixed(1)} MiB`);
  }
  return "31 memory samples over 30 minutes";
}

async function releaseBrowser(browser: Browser) {
  const { running, cdp, foreground } = browser;
  cdp.close();
  if (running.exitCode === null) stopTree(running.pid);
  const exit = await running.exited;
  foreground();
  const uiCrashes = readLog(browser.log).split(/\r?\n/).filter((line) => /^ui: tab crash (?!None\b)/.test(line));
  const detail = `${browser.crashed.length} DevTools crash events, ${uiCrashes.length} crash events in the UI log`;
  if (exit !== 0 && !browser.crashed.length && !uiCrashes.length) {
    report.log("renderer crash monitoring", "INFO", `${detail} before browser exit`);
  } else {
    result("renderer crash monitoring", browser.crashed.length === 0 && uiCrashes.length === 0, detail);
  }
}

async function quit(browser: Browser) {
  const { running, cdp, main } = browser;
  try {
    assert.equal(running.exitCode, null, "browser exited before a normal quit");
    ps("close", main.hwnd);
    await waitFor("the window to close", 20_000, () => !topLevel(running.pid).some((w) => w.hwnd === main.hwnd));
    // With remote debugging enabled, Chromium can keep running after the
    // last window is closed. The close above is what saves the session.
    if (running.exitCode === null) await cdp.send("Browser.close").catch(() => {});
    await waitFor("Chrome to exit", 15_000, () => running.exitCode !== null);
    assert.equal(running.exitCode, 0, "browser exit code");
    return "window closed and browser exited normally";
  } finally {
    await releaseBrowser(browser);
  }
}

async function removeExtensionWelcomeTab(browser: Browser) {
  const siteIds = new Set(tabs.values());
  const welcomeTabs = (await browser.cdp.pages()).filter(
    ({ url, targetId }) => url.startsWith("https://darkreader.org/help/") && !siteIds.has(targetId),
  );
  if (welcomeTabs.length === 0) return;
  const closingIds = new Set(welcomeTabs.map(({ targetId }) => targetId));
  for (const targetId of closingIds) {
    await browser.cdp.send("Target.closeTarget", { targetId });
  }
  // Chromium acknowledges the close request before the target disappears.
  await until("Dark Reader's welcome tab to close", 5_000, async () =>
    !(await browser.cdp.pages()).some(({ targetId }) => closingIds.has(targetId)));
}

type SpaceTabs = [string[], string[]];
async function expectedRestore(browser: Browser): Promise<SpaceTabs> {
  const targets = await browser.cdp.pages();
  const [personal, second] = spaces.map((group) => group.map(({ name }) => {
    const target = targets.find(({ targetId }) => targetId === tabId(name));
    assert.ok(target, `missing ${name} before restart`);
    return target.url;
  }));
  assert.equal(new Set([...personal, ...second]).size, personal.length + second.length, "site tabs have distinct URLs before restart");
  assert.deepEqual(targets.map(({ url }) => url).sort(), [...personal, ...second].sort(), "all expected tabs before restart");
  return [personal, second];
}

function currentUrl(browser: Browser, requireLoaded = false) {
  const text = readLog(browser.log);
  const state = text.split(/\r?\n/).filter((line) => line.startsWith("TabState") && line.includes("active: true")).at(-1);
  if (requireLoaded && !state?.includes("loading: false")) return undefined;
  const url = lastActive(state ?? "");
  return url && String(JSON.parse(url));
}

function switchSpace(browser: Browser, id: 1 | 2) {
  // The sidebar maps the mouse's back/forward buttons to space switching.
  ps("postxbutton", sidebar(browser), Math.round(120 * browser.scale), Math.round(400 * browser.scale), id);
  return waitFor(`space ${id}`, 5_000, () => latestSpace(browser) === String(id));
}

async function activeTarget(browser: Browser, url: string): Promise<Target> {
  return until(`the restored target at ${url}`, 5_000, async () => (await browser.cdp.pages()).find((target) => target.url === url));
}

async function walkRestoredSpace(browser: Browser, id: 1 | 2, expected: string[]) {
  const first = await waitFor(`the active tab in space ${id}`, 5_000, () => {
    const url = currentUrl(browser);
    return url && expected.includes(url) ? url : undefined;
  });
  let current = first;
  const seen = [first];
  // Ctrl+Tab walks the sidebar's tab order within the active space.
  for (let i = 0; i < expected.length; i++) {
    await waitFor(`the restored page at ${current} to finish loading`, 25_000, () => currentUrl(browser, true) === current);
    const { targetId } = await activeTarget(browser, current);
    await withPage(browser, targetId, (page) => page.key("Tab", 0x09, 2));
    const previous = current;
    current = await waitFor(`Ctrl+Tab to leave ${previous}`, 5_000, () => {
      const url = currentUrl(browser);
      return url && url !== previous ? url : undefined;
    });
    if (i === expected.length - 1) assert.equal(current, first, `space ${id} should wrap to its first tab`);
    else seen.push(current);
  }
  assert.deepEqual(seen.sort(), [...expected].sort(), `exact tab URLs in space ${id}`);
  return `space ${id} contains all ${expected.length} expected tabs`;
}

async function loadSites(browser: Browser) {
  const target = await until("the starting tab", 10_000, async () => (await browser.cdp.pages()).find((page) => page.url === "about:blank"));
  for (const [index, group] of spaces.entries()) {
    if (index === 1) {
      await check("create the second space", async () => {
        await newSpace(browser);
        return "created space 2 through the sidebar";
      }, browser);
    }
    for (const site of group) {
      await check(`load ${site.name}`, async () => {
        const page = site.url === WIKIPEDIA ? await browser.cdp.page(target.targetId) : await newPage(browser);
        tabs.set(site.name, page.id);
        try {
          const loaded = await visitWithRetry(page, site);
          if (site.name === "Wikipedia" || site.name === "GitHub") await screenshot(page, site.name.toLowerCase());
          return `HTTP ${loaded.status}, ${loaded.href}`;
        } finally {
          await page.detach();
        }
      }, browser);
    }
  }
}

async function run() {
  assert.equal(process.platform, "win32", "the daily check needs Windows");
  assert.ok(existsSync(EXE) && existsSync(UI_LIBRARY), `no complete engine and UI library at ${EXE}`);
  setPriority(19); // Idle priority also applies to the helper processes.
  assert.equal(getPriority(), 19, "the check must run at Idle priority");
  const min = 3 * 1024 * MIB;
  console.log("Waiting for at least 3 GiB of available RAM");
  const available = await waitFor("3 GiB of available RAM", 5 * 60_000, () => {
    const bytes = freemem();
    return bytes >= min ? bytes : undefined;
  });
  report.log("launch", "INFO", `${(available / MIB).toFixed(0)} MiB available; isolated profile ${profile}`);
  mkdirSync(downloads, { recursive: true });
  mkdirSync(join(profile, "Default"), { recursive: true });
  writeFileSync(join(profile, "Default", "Preferences"), JSON.stringify({
    download: { default_directory: downloads, prompt_for_download: false, directory_upgrade: true },
  }));

  let first: Browser | undefined;
  let restored: Browser | undefined;
  try {
    first = await start("initial", true);
    const browser = first;
    await loadSites(browser);
    await check("Excalidraw editor", () => withTab(browser, "Excalidraw", async (page) => {
      await activate(browser, page);
      await until("Excalidraw's live drawing canvas", 15_000, () => page.evaluate<boolean>(
        '!!document.querySelector(".excalidraw canvas") && !document.querySelector("canvas").hidden',
      ));
      await screenshot(page, "excalidraw-editor");
      return "public drawing canvas loaded";
    }), browser);
    await check("cookie banner", () => withTab(browser, "GOV.UK", (page) => consentBanner(browser, page)), browser);
    await check("real video playback", () => withTab(browser, "Sintel trailer", (page) => playVideo(browser, page)), browser);
    await check("posted search and back/forward", () => withTab(browser, "Wikipedia", (page) => searchAndHistory(browser, page)), browser);
    await check("real download", () => withTab(browser, "RFC Editor", (page) => downloadRfc(browser, page)), browser);
    await check("find in page", () => withTab(browser, "RFC Editor", (page) => findInPage(browser, page)), browser);
    await check("visited-site suggestions", () => withTab(browser, "RFC Editor", (page) => suggestions(browser, page)), browser);
    await check("install and enable Dark Reader", () => withTab(browser, "Chrome Web Store", (page) => installExtension(browser, page)), browser);
    await check("30-minute session", () => soak(browser), browser);

    await removeExtensionWelcomeTab(browser);
    const expected = await expectedRestore(browser);
    // Put the window in space 2 before quitting. After restarting, ask
    // the sidebar to switch back to space 1, then forward again.
    await withTab(browser, spaces[1][0].name, (page) => activate(browser, page));
    await sleep(3_000); // Chromium batches writes to its session file.
    first = undefined;
    await check("normal quit before restart", () => quit(browser));
    restored = await start("restart", false);
    const reopened = restored;
    await waitFor("the restored session event", 30_000, () => /ui: session restored, \d+ tabs/.test(readLog(reopened.log)));
    await check("restart restores the exact tab URLs", async () => {
      const want = expected.flat().sort();
      await until("all restored tab URLs", 20_000, async () => {
        const urls = (await reopened.cdp.pages()).map(({ url }) => url).sort();
        return JSON.stringify(urls) === JSON.stringify(want);
      });
      return `all ${want.length} tabs restored`;
    }, reopened);
    for (const id of [1, 2] as const) {
      await check(`restart restores space ${id} and its tabs`, async () => {
        await switchSpace(reopened, id);
        return walkRestoredSpace(reopened, id, expected[id - 1]);
      }, reopened);
    }
  } finally {
    for (const browser of [first, restored]) {
      if (!browser) continue;
      if (browser.running.exitCode === null && browser.cdp.connected) await check("browser cleanup", () => quit(browser));
      else await releaseBrowser(browser);
    }
  }
}

try {
  await run();
} catch (error) {
  result("daily check", false, error instanceof Error ? error.message : String(error));
}
console.log(`report: ${report.write()}`);
process.exit(finish());
