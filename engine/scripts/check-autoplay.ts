import assert from "node:assert/strict";
import { rmSync } from "node:fs";
import { freemem } from "node:os";
import { join } from "node:path";
import {
  EXE, children, devToolsFlag, devToolsHttp, finish, inBackground, profileDir,
  ps, readLog, record, sharedOverlay, sharedOverlayRequested, sharedRegion,
  sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { DevTools, type Page } from "./daily-devtools";

// The suite runs the local fixture. Pass --youtube for the separate live probe.
const youtube = process.argv.includes("--youtube");
const watchUrl = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";

const media = Bun.file(join(import.meta.dir, "../test/autoplay.webm"));
const fixture = Bun.file(join(import.meta.dir, "../test/autoplay.html"));
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    return new Response(new URL(request.url).pathname === "/autoplay.webm" ? media : fixture);
  },
});

const origin = "http://127.0.0.1:" + server.port;
const profile = profileDir("engine-autoplay", "check");
const log = join(profile, "..", "autoplay-ui.log");
rmSync(log, { force: true });

type Media = { paused: boolean; currentTime: number; readyState: number; error: number | null };
type Playback = { videos: Media[]; audio: string; active: boolean };

async function until<T>(
  description: string, probe: () => Promise<T | false | undefined>, timeout = 15_000,
): Promise<T> {
  const end = performance.now() + timeout;
  do {
    const value = await probe();
    if (value) return value;
    await sleep(150);
  } while (performance.now() < end);
  throw new Error("timed out waiting for " + description);
}

async function navigate(page: Page, url: string) {
  const { errorText } = await page.send<{ errorText?: string }>("Page.navigate", { url });
  assert.equal(errorText, undefined);
  await until(url, () => page.evaluate<boolean>(
    "location.href === " + JSON.stringify(url) + " && document.readyState === 'complete'",
  ).catch(() => false));
}

const sample = (page: Page) => page.evaluate<Playback>(
  "({ videos: [...document.querySelectorAll('video')].map(video => ({" +
  "paused: video.paused, currentTime: video.currentTime, readyState: video.readyState," +
  "error: video.error?.code ?? null })), audio: window.fixtureAudio?.state," +
  "active: navigator.userActivation.hasBeenActive })",
);
const stopped = (video: Media) => video.paused && video.currentTime === 0;
const playing = (video: Media) => !video.paused && video.currentTime > 0;

async function loadedFixture(page: Page) {
  await until("both fixture videos to buffer", async () => {
    const state = await sample(page);
    assert.ok(state.videos.every(video => video.error === null), JSON.stringify(state));
    return state.videos.length === 2 && state.videos.every(video => video.readyState >= 3);
  });
}

async function blocked(page: Page) {
  await loadedFixture(page);
  await sleep(1200);
  const state = await sample(page);
  assert.equal(state.active, false, JSON.stringify(state));
  assert.ok(state.videos.every(stopped), JSON.stringify(state));
  assert.equal(state.audio, "suspended", JSON.stringify(state));
  const play = await page.evaluate<string>(
    "document.querySelector('video').play().then(() => 'played', error => error.name)",
  );
  assert.equal(play, "NotAllowedError");
}

async function bothPlay(page: Page) {
  await until("muted and unmuted playback", async () => {
    const state = await sample(page);
    return state.videos.length === 2 && state.videos.every(playing) && state.audio === "running";
  });
}

async function turnOffAutoplayBlocking(page: Page, hwnd: string) {
  const baseline = children(hwnd).map(window => window.hwnd);
  const after = readLog(log).length;
  const marker = (prefix: string, offset = after) => readLog(log)
    .slice(offset).split(/\r?\n/).findLast(line => line.startsWith(prefix));
  await page.key(",", 0xbc, 2);
  await waitFor("Settings to open", 8_000, () => marker("ui: settings opened"));
  const settings = await waitFor("the Settings view", 8_000, () =>
    sharedOverlayRequested() ? sharedRegion(hwnd, log, "settings") :
      children(hwnd).find(window => window.visible && window.className === "Zed::Window" &&
        !baseline.includes(window.hwnd)),
  );
  ps("postchars", settings.hwnd, "autoplay");
  await waitFor("the Settings search result", 8_000, () => marker("ui: settings target results-Autoplay "));
  const checked = await waitFor("the checked Block autoplay switch", 8_000, () => marker("ui: settings target autoplay-true "));
  const [left, top, right, bottom] = checked.split(" ").slice(-4).map(Number);
  assert.ok(left < right && top < bottom, checked);
  const beforeToggle = readLog(log).length;
  ps("postclick", settings.hwnd, Math.floor((left + right) / 2), Math.floor((top + bottom) / 2));
  await waitFor("the unchecked Block autoplay switch", 8_000, () => marker("ui: settings target autoplay-false ", beforeToggle));
  ps("postkey", settings.hwnd, "esc");
  await waitFor("Settings to close", 8_000, () => marker("ui: settings closed", beforeToggle));
}

async function checkFixture(page: Page, pid: number) {
  await blocked(page);
  record("autoplay blocks muted video, audible video and Web Audio by default", true, "ready media remained paused");

  // Input.dispatchMouseEvent posts trusted mouse events to this document.
  await page.click(35, 20);
  await bothPlay(page);
  assert.equal((await sample(page)).active, true);
  record("autoplay permits playback after a page click", true, "both videos and Web Audio play");

  await navigate(page, origin + "/?fresh");
  await blocked(page);
  record("autoplay requires interaction again after a same-site page load", true, "the previous click did not carry over");

  const scale = Number((await waitFor("the window's scale", 10_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(pid).find(w => w.owner === "0"));
  const side = () => sharedOverlayRequested() ? sharedOverlay(main.hwnd)?.hwnd : children(main.hwnd)
    .filter(c => c.visible && c.className === "Zed::Window")
    .sort((a, b) => (b.rect.bottom - b.rect.top) - (a.rect.bottom - a.rect.top))[0]?.hwnd;
  const px = (dip: number) => Math.round(dip * scale);
  const sidebar = await waitFor("the sidebar", 10_000, side);
  ps("postclick", sidebar, px(236 - 10 - 9 + 3 - 11), px(42 + 16));
  await waitFor("the site panel", 5_000, () => readLog(log).includes("ui: site panel opened"));
  await sleep(350);
  // Below the first extension row and the Site heading in a fresh profile.
  ps("postclick", side() ?? sidebar, px(120), px(373));
  await waitFor("the autoplay exception", 5_000, () => readLog(log).includes("ui: site autoplay allowed"));
  ps("print", main.hwnd, join(profile, "..", "autoplay-site-panel.png"));

  await navigate(page, origin + "/?allowed");
  await bothPlay(page);
  assert.equal((await sample(page)).active, false);
  // The exception is scoped to this origin.
  await navigate(page, origin.replace("127.0.0.1", "localhost") + "/?other-origin");
  await blocked(page);
  record("autoplay site panel allows autoplay for one origin", true, "both videos play without a click on the allowed origin");

  await turnOffAutoplayBlocking(page, main.hwnd);
  await navigate(page, origin.replace("127.0.0.1", "localhost") + "/?chrome-default");
  await loadedFixture(page);
  await until("Chrome's muted autoplay", async () => playing((await sample(page)).videos[0]));
  const state = await sample(page);
  assert.equal(state.active, false);
  assert.ok(stopped(state.videos[1]), JSON.stringify(state));
  record("autoplay switch off restores Chrome's default", true, "only the muted video plays on a fresh origin");
}

async function checkYouTube(page: Page) {
  type Player = { url: string; video: Media | null; active: boolean; error: string | null };
  const samplePlayer = () => page.evaluate<Player>(
    `(() => {
      const video = document.querySelector("#movie_player video");
      return {
        url: location.href,
        active: navigator.userActivation.hasBeenActive,
        error: document.querySelector("#movie_player .ytp-error")?.innerText ?? null,
        video: video && {
          paused: video.paused, currentTime: video.currentTime,
          readyState: video.readyState, error: video.error?.code ?? null,
        },
      };
    })()`,
  );
  let latest: Player | undefined;
  let watchPage: Player;
  try {
    let readySince = 0;
    let url = "";
    watchPage = await until("the YouTube watch page to settle", async () => {
      latest = await samplePlayer().catch(() => undefined);
      if (!latest?.video || latest.video.readyState < 2) {
        readySince = 0;
        return false;
      }
      if (url !== latest.url || readySince === 0) {
        url = latest.url;
        readySince = performance.now();
      }
      assert.ok(stopped(latest.video), JSON.stringify(latest));
      return performance.now() - readySince >= 2_000 && latest;
    }, 30_000);
  } catch {
    throw new Error("YouTube watch page did not settle with video paused: " + JSON.stringify(latest));
  }
  record("YouTube watch-page video stays paused at zero", true, watchPage.url);
  await page.evaluate("document.querySelector('#movie_player')?.scrollIntoView({block:'nearest'})");
  const point = await until("a visible YouTube Play button", async () =>
    page.evaluate<{ x: number; y: number } | false>(`(() => {
      for (const button of document.querySelectorAll("#movie_player .ytp-large-play-button, #movie_player .ytp-play-button")) {
        const rect = button.getBoundingClientRect();
        const x = rect.x + rect.width / 2, y = rect.y + rect.height / 2;
        if (rect.width && rect.height && button.contains(document.elementFromPoint(x, y))) return { x, y };
      }
      return false;
    })()`),
  );
  await page.click(point.x, point.y);
  try {
    await until("YouTube playback after a click", async () => {
      latest = await samplePlayer().catch(() => undefined);
      return latest?.video && playing(latest.video);
    });
  } catch {
    throw new Error("YouTube did not play after clicking Play: " + JSON.stringify(latest));
  }
  record("YouTube plays after clicking Play", true, "video advanced after a trusted click");
}

let browser: ReturnType<typeof Bun.spawn> | undefined;
let cdp: DevTools | undefined;
let foreground: (() => void) | undefined;
try {
  assert.ok(freemem() >= 3 * 1024 ** 3, "at least 3 GiB of free RAM is required");
  browser = Bun.spawn([EXE, "--user-data-dir=" + profile, devToolsFlag(profile), ...inBackground()], {
    env: { ...process.env, JAAL_UI_URL: "about:blank", JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  foreground = watchForeground(browser.pid, "autoplay");
  const version = await waitFor("DevTools", 30_000, () => devToolsHttp(profile, "/json/version"));
  cdp = await DevTools.connect(JSON.parse(version).webSocketDebuggerUrl);
  const devtools = cdp;
  const target = await until("the blank launch tab", async () => (await devtools.pages()).find(
    tab => tab.url === "about:blank",
  ), 30_000);
  await waitFor("the browser shell to open", 10_000, () => readLog(log).includes("ui: layout"));
  const page = await cdp.page(target.targetId);
  // Chromium can finish a startup fixture navigation with an empty document.
  // Post the navigation after its browser shell and DevTools are both ready.
  await navigate(page, origin + "/");
  if (youtube) {
    const { errorText } = await page.send<{ errorText?: string }>("Page.navigate", { url: watchUrl });
    assert.equal(errorText, undefined);
    await checkYouTube(page);
  } else {
    await checkFixture(page, browser.pid);
  }
} catch (error) {
  record("autoplay", false, String(error instanceof Error ? error.message : error));
} finally {
  if (browser && browser.exitCode === null) {
    await cdp?.send("Browser.close").catch(() => {});
    await Promise.race([browser.exited, sleep(3000)]);
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
  }
  cdp?.close();
  foreground?.();
  server.stop(true);
}
process.exit(finish());
