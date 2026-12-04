// `bun engine/scripts/check-media.ts`: the media player above the sidebar's
// foot.
//
// A page that plays a tone shows the player; its pause button pauses the
// page's sound through Chrome's media session, and the player stays with a
// play button; play starts the sound again.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: clicks are posted to the sidebar.

import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  children,
  finish,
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

const profile = profileDir("engine-media", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });

// A media element, so Chrome's media session can pause it, playing a
// generated tone on a loop. The tone is about -60 dBFS: above the -72 dBFS
// Chrome counts as audible, and too quiet for the person at the laptop to
// hear, since this check can't use --mute-audio (a muted tab is never
// audible to Chrome).
const page = join(profile, "..", "tone.html");
writeFileSync(
  page,
  `<!doctype html><title>A quiet tone</title><audio id="a" loop></audio><script>
  const rate = 8000, seconds = 2, n = rate * seconds;
  const bytes = new Uint8Array(44 + n * 2), view = new DataView(bytes.buffer);
  const text = (at, s) => [...s].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  text(0, "RIFF"); view.setUint32(4, 36 + n * 2, true); text(8, "WAVEfmt ");
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, 1, true);
  view.setUint32(24, rate, true); view.setUint32(28, rate * 2, true); view.setUint16(32, 2, true);
  view.setUint16(34, 16, true); text(36, "data"); view.setUint32(40, n * 2, true);
  for (let i = 0; i < n; i++) view.setInt16(44 + i * 2, Math.sin(i / rate * 2 * Math.PI * 440) * 33, true);
  const a = document.getElementById("a");
  a.src = URL.createObjectURL(new Blob([bytes], { type: "audio/wav" }));
  a.play();
</script>`,
);
const url = "file:///" + page.replace(/\\/g, "/");

const browser = Bun.spawn(
  [EXE, `--user-data-dir=${profile}`, "--autoplay-policy=no-user-gesture-required",
    ...inBackground().filter((flag) => flag !== "--mute-audio"),
  ],
  {
    env: { ...process.env, JAAL_UI_URL: url, JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  },
);
const foreground = watchForeground(browser.pid, "media");

const count = (text: string) => readLog(log).split(text).length - 1;

try {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const height = Number((await waitFor("its height", 5_000, () => readLog(log).match(/client_height: (\d+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  const sidebar = () =>
    children(main.hwnd)
      .filter((c) => c.visible && c.className === "Zed::Window")
      .sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0].hwnd;
  const px = (v: number) => Math.round(v * scale);

  const shown = await waitFor("the player", 20_000, () => readLog(log).includes("ui: media shown")).catch(() => false);
  record("media: a tab playing sound shows the player above the foot", shown === true, shown ? "shown" : "no player in the log");

  // The player is the 44 DIP row above the 42 DIP foot; its pause button
  // sits left of the next button at the row's right end.
  await sleep(800);
  ps("print", main.hwnd, join(profile, "..", "media.png"));
  ps("postclick", sidebar(), px(175), px(height - 42 - 22));
  const paused = await waitFor("the pause", 5_000, () => readLog(log).includes("ui: media Pause")).catch(() => false);
  // Chrome keeps a tab audible for two seconds after its sound stops.
  await sleep(4000);
  // The engine's last word on the tab: silent now.
  const last = readLog(log)
    .split(String.fromCharCode(10))
    .filter((line) => line.startsWith("TabState") && line.includes("A quiet tone"))
    .pop();
  const silent = last?.includes("audible: false") === true;
  const stayed = count("ui: media gone") === 0;
  record(
    "media: pause stops the sound and the player stays, to play again",
    paused === true && silent && stayed,
    `paused: ${paused}; silent: ${silent}; player gone ${count("ui: media gone")} times`,
  );

  ps("postclick", sidebar(), px(175), px(height - 42 - 22));
  const played = await waitFor("the play", 5_000, () => readLog(log).includes("ui: media Play")).catch(() => false);
  record("media: play starts it again", played === true, played ? "played" : "no play in the log");
} catch (error) {
  record("media", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
}
foreground();
process.exit(finish());
