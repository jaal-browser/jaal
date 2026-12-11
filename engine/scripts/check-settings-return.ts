// Settings over a playing video, after the window is minimized and shown
// again: clicks on Settings must reach Settings, not the video under it.
// Chrome re-places its own child window for the page when the page shows
// again, and that once left it above Settings.
import { rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, devToolsFlag, finish, inBackground, profileDir, ps, readLog,
  record, sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { CTRL, FOCUS, evaluate, keyPress, pages, send } from "./devtools";

const profile = profileDir("engine-settings-return", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });

// A muted video from a canvas, so the check needs no media file. A click on
// the page plays or pauses it, as a click on a YouTube player does.
const page = `<!doctype html><title>Video</title>
<body style="margin:0;background:#111">
<video id="v" muted autoplay playsinline style="width:100vw;height:100vh"></video>
<canvas id="c" width="160" height="90" hidden></canvas>
<script>
const canvas = document.getElementById("c");
const video = document.getElementById("v");
const paint = canvas.getContext("2d");
let frame = 0;
setInterval(() => { paint.fillStyle = "hsl(" + (frame++ % 360) + " 70% 50%)"; paint.fillRect(0, 0, 160, 90); }, 33);
video.srcObject = canvas.captureStream(30);
window.clicks = 0;
document.addEventListener("pointerdown", () => {
  window.clicks++;
  if (video.paused) video.play(); else video.pause();
});
</script>`;
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () => new Response(page, { headers: { "content-type": "text/html" } }),
});
const startPage = `http://127.0.0.1:${fixture.port}/video`;

// This check needs the same native occlusion updates as a regular browser
// window. Keep the background launch and the isolated check desktop.
const occlusionOff = "--disable-features=CalculateNativeWinOcclusion";
const browser = Bun.spawn(
  [EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground().filter((arg) => arg !== occlusionOff)],
  {
  env: { ...process.env, JAAL_UI_URL: startPage, JAAL_UI_THEME: "light", JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
  },
);
const watch = watchForeground(browser.pid, "settings-return");

const videoTab = () => pages(profile).find((target) => target.url === startPage);
const pageClicks = async () => {
  const [answer] = await send<{ result: { value: number } }>(videoTab(), [evaluate("window.clicks")]);
  return answer.result.value;
};

try {
  await waitFor("the video tab", 30_000, videoTab);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((window) => window.owner === "0"));
  const pageInputWindow = () => children(main.hwnd)
    .find((window) => window.className === "Chrome_RenderWidgetHostHWND");
  await waitFor("the page input window", 10_000, () => pageInputWindow()?.visible);
  // jaal can block autoplay, so the check starts the video as a click would.
  // A cold runner can take longer than one DevTools answer to play it, so it
  // asks again instead of waiting inside the page.
  await send(videoTab(), [{
    method: "Runtime.evaluate",
    params: { expression: "v.play().then(() => true, () => false)", awaitPromise: true, userGesture: true, returnByValue: true },
  }]);
  const playing = async () => {
    const [answer] = await send<{ result: { value?: boolean } }>(videoTab(), [evaluate("!v.paused && v.currentTime > 0")]);
    return answer.result.value === true;
  };
  const playDeadline = Date.now() + 30_000;
  while (!await playing()) {
    if (Date.now() > playDeadline) {
      const [state] = await send<{ result: { value?: string } }>(videoTab(), [evaluate(
        "`page ${document.visibilityState}, video paused ${v.paused}, ready ${v.readyState}, at ${v.currentTime}s`")]);
      throw new Error(`The video fixture did not start playing in 30 s: ${state.result.value}`);
    }
    await sleep(250);
  }
  await waitFor("the sidebar", 10_000, () => children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window"));
  const baseline = children(main.hwnd).map((window) => window.hwnd);
  const current = () => readLog(log);
  const before = current().length;
  await send(videoTab(), [FOCUS, ...keyPress(0xbc, CTRL)]);
  await waitFor("Settings to open", 8_000, () => current().slice(before).includes("ui: settings opened"));
  const settings = await waitFor("the Settings view", 8_000, () => children(main.hwnd).find((window) =>
    window.visible && window.className === "Zed::Window" && !baseline.includes(window.hwnd)));

  // Clicks a section in the Settings list where a real click would land:
  // on whichever child window Windows finds on top at that point.
  const clickSection = async (section: string) => {
    const prefix = `ui: settings target section-${section} `;
    const line = await waitFor(prefix, 7_000, () => current().split(/\r?\n/).findLast((entry) => entry.startsWith(prefix)));
    const [x0, y0, x1, y1] = line.split(" ").slice(-4).map(Number);
    const [mainLeft, mainTop] = ps("client", main.hwnd).split(/\s+/).map(Number);
    const [settingsLeft, settingsTop] = ps("client", settings.hwnd).split(/\s+/).map(Number);
    const x = settingsLeft - mainLeft + Math.floor((x0 + x1) / 2);
    const y = settingsTop - mainTop + Math.floor((y0 + y1) / 2);
    const [hit, className] = ps("childat", main.hwnd, x, y).split(/\s+/);
    if (hit === "0") return { hit: false, className, shown: false };
    const [hitLeft, hitTop] = ps("client", hit).split(/\s+/).map(Number);
    const after = current().length;
    ps("postclick", hit, x + mainLeft - hitLeft, y + mainTop - hitTop);
    const shown = await waitFor(`the ${section} section`, 3_000, () =>
      current().slice(after).includes(`ui: settings target layout-${section}-`)).catch(() => false);
    return { hit: hit === settings.hwnd, className, shown };
  };

  const fresh = await clickSection("Appearance");
  record("settings-return: a click on Settings reaches Settings", fresh.hit && fresh.shown,
    `reached ${fresh.className}, section ${fresh.shown ? "changed" : "did not change"}`);

  ps("show", main.hwnd, "minimizeinactive");
  await waitFor("the window to minimize", 5_000, () => ps("state", main.hwnd) === "minimized");
  // A cold runner can take several seconds to notice the window is hidden.
  await waitFor("Chromium to detach the hidden page input window", 15_000, () => !pageInputWindow());
  ps("show", main.hwnd, "showinactive");
  await waitFor("the window to come back", 5_000, () => ps("state", main.hwnd) !== "minimized");
  await waitFor("Chromium to reattach the page input window", 5_000, () => pageInputWindow()?.visible);
  const clicksBefore = await pageClicks();
  const back = await clickSection("Tabs");
  const clicksAfter = await pageClicks();
  const order = children(main.hwnd).filter((window) => window.visible).map((window) => window.className).join(", ");
  record("settings-return: after the window comes back, a click on Settings reaches Settings", back.hit && back.shown,
    `reached ${back.className}, section ${back.shown ? "changed" : "did not change"}; children top first: ${order}`);
  record("settings-return: the click never reaches the video under Settings", clicksAfter === clicksBefore,
    `${clicksAfter - clicksBefore} clicks reached the page`);
} catch (error) {
  record("settings-return", false, String(error instanceof Error ? error.message : error));
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  fixture.stop(true);
  watch();
}
process.exit(finish());
