// `bun engine/scripts/check-onboarding.ts`: jaal's setup window on a first
// run (docs/design/proposals/2026-12-04-onboarding-a.html).
//
// A fresh profile shows the setup window and no browser window. Each step
// moves on by posted keys and clicks; the import runs with progress; the
// password file a browser exports turns up in a watched Downloads folder, is
// imported and goes to the Recycle Bin; the look applies to the first space;
// finishing opens the browser window with the imported spaces. A second
// start opens the browser directly.
//
// The import runs on the UI's fake importer (the design's browsers) until the
// engine's import lands; JAAL_IMPORT_ROOTS already points at fixtures under
// target/ so the real one will never read this laptop's browsers.
//
// Needs a built engine and the UI library (JAAL_ENGINE_OUT for a mirror). It
// never moves the pointer, takes the foreground or makes a sound: the window
// opens behind the others, clicks and keys are posted, and the UI plays
// nothing under --jaal-background.

import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  SKIP_SETUP,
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

const profile = profileDir("engine-onboarding", "check");
const root = join(profile, "..");
const log = join(root, "check-ui.log");
const shots = join(root, "shots");
const downloads = join(root, "Downloads");
const fixtures = join(root, "import-roots");
const layoutFile = join(profile, "Default", "jaal-sidebar.json");
rmSync(shots, { recursive: true, force: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(shots, { recursive: true });
mkdirSync(downloads, { recursive: true });
mkdirSync(join(fixtures, "Local"), { recursive: true });
mkdirSync(join(fixtures, "Roaming"), { recursive: true });

function start() {
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground().filter((flag) => flag !== SKIP_SETUP)], {
    env: {
      ...process.env,
      JAAL_UI_LOG: log,
      JAAL_UI_FAKE_IMPORT: "1",
      JAAL_UI_FAKE_IMPORT_MS: "2500",
      JAAL_UI_DOWNLOADS: downloads,
      JAAL_UI_SETUP_SHUFFLE: "0",
      // The design's screenshots are light; the look step then picks dark.
      JAAL_UI_THEME: "light",
      JAAL_IMPORT_ROOTS: fixtures,
    },
    stdout: "ignore",
    stderr: "ignore",
  });
  return { browser, foreground: watchForeground(browser.pid, "onboarding") };
}

const logHas = (text: string | RegExp) => {
  const body = readLog(log);
  return typeof text === "string" ? body.includes(text) : text.test(body);
};
const waitLog = (what: string, text: string | RegExp, ms = 10_000) => waitFor(what, ms, () => logHas(text)).catch(() => false);
const setupWindow = (pid: number) => topLevel(pid).find((w) => w.className === "Zed::Window" && w.owner === "0");
const browserWindow = (pid: number) => topLevel(pid).find((w) => w.className.startsWith("Chrome_WidgetWin") && w.owner === "0");

let run = start();
try {
  const opened = await waitLog("the setup window", "ui: setup opened (FirstRun)", 40_000);
  const setup = await waitFor("setup's window", 10_000, () => setupWindow(run.browser.pid));
  await sleep(2500);
  const scale = (setup.rect.right - setup.rect.left) / 520;
  const px = (v: number) => Math.round(v * scale);
  const shot = (name: string) => ps("print", setup.hwnd, join(shots, `${name}.png`));
  const key = (name: string) => ps("postkey", setup.hwnd, name);
  const click = (x: number, y: number) => ps("postclick", setup.hwnd, px(x), px(y));
  record(
    "onboarding: a first start shows the setup window first, and no browser window",
    opened === true && !browserWindow(run.browser.pid),
    `setup ${setup.hwnd} ${setup.rect.right - setup.rect.left}x${setup.rect.bottom - setup.rect.top}, browser window: ${browserWindow(run.browser.pid)?.hwnd ?? "none"}`,
  );
  record("onboarding: no sound under --jaal-background", logHas("ui: setup sound is off"), "the UI opened no audio output");
  shot("A1-welcome");

  key("enter");
  const bring = await waitLog("the import step", "ui: setup screen Import");
  await sleep(600);
  shot("A2-bring");
  // Arc's card, under Chrome's (with its two profiles).
  click(260, 306);
  await sleep(500);
  shot("A2-bring-arc");
  record("onboarding: Enter on the welcome moves to bring your things", bring === true, "");

  key("enter");
  const coming = await waitLog("coming over", "ui: setup screen Coming");
  await sleep(900);
  shot("A4-coming");
  const imported = await waitLog("the import", "ui: setup import done", 20_000);
  shot("A4-coming-done");
  const done = readLog(log).match(/setup import done: (\d+) bookmarks, (\d+) history, (\d+) spaces/);
  record(
    "onboarding: the import runs with progress and brings Chrome's and Arc's things",
    coming === true && imported === true && !!done && Number(done[1]) > 0 && Number(done[3]) === 4,
    done ? done[0] : "no import line",
  );

  key("enter");
  const passwords = await waitLog("the password step", "ui: setup screen Passwords");
  await sleep(600);
  shot("A5-passwords");
  key("enter");
  const watching = await waitLog("the Downloads watch", "ui: setup watches");
  await sleep(500);
  shot("A5-watching");
  const csv = join(downloads, "Chrome Passwords.csv");
  writeFileSync(
    csv,
    "name,url,username,password,note\r\nexample.com,https://example.com/,maya,hunter2,\r\nlinear.app,https://linear.app/,maya,correct horse,\r\nfigma.com,https://www.figma.com/,maya@lokha.app,s3cret,\r\n",
  );
  const found = await waitLog("the password file", "setup found", 10_000);
  await sleep(400);
  shot("A5-found");
  key("enter");
  const csvDone = await waitLog("the password import", "ui: setup imported 3 passwords", 10_000);
  await sleep(500);
  shot("A5-done");
  record(
    "onboarding: the exported password file is picked up from Downloads, imported and put in the Recycle Bin",
    passwords === true && watching === true && found === true && csvDone === true && !existsSync(csv),
    `file still there: ${existsSync(csv)}`,
  );

  key("enter");
  const look = await waitLog("the look step", "ui: setup screen Look");
  await sleep(600);
  shot("A6-look");
  // Dark, then Moss.
  click(260, 300);
  await sleep(400);
  click(340, 428);
  await sleep(600);
  shot("A6-look-dark-moss");
  record(
    "onboarding: the look step picks a theme and a color",
    look === true && logHas("ui: setup theme Dark") && logHas("ui: setup color Moss"),
    "",
  );

  key("enter");
  const search = await waitLog("the search step", "ui: setup screen Search");
  await sleep(600);
  shot("A7-search");
  // The keyboard: an arrow moves to Google, another to Bing, Enter picks it.
  key("down");
  await sleep(150);
  key("down");
  await sleep(150);
  shot("A7-search-keyboard");
  key("enter");
  const picked = await waitLog("Bing by keyboard", "ui: setup search engine bing", 3_000);
  record("onboarding: arrow keys move between choices and Enter picks one", picked === true, "");
  key("enter");
  const def = await waitLog("the default browser step", "ui: setup screen Default");
  await sleep(600);
  shot("A8-default");
  key("enter");
  await waitLog("Windows Settings", "ui: setup would open ms-settings:defaultapps", 5_000);
  await sleep(300);
  shot("A8-default-opened");
  key("enter");
  const tour = await waitLog("the tour", "ui: setup screen Tour");
  for (const tip of [1, 2, 3, 4]) {
    await sleep(600);
    shot(`A9-tour-${tip}`);
    if (tip < 4) {
      key("enter");
      await waitLog(`tip ${tip + 1}`, `ui: setup tip ${tip + 1}`, 3_000);
    }
  }
  record("onboarding: search, default browser and the tour step on by Enter", search === true && def === true && tour === true, "");

  key("enter");
  const finished = await waitLog("the hand-off", "ui: setup finished", 5_000);
  const main = await waitFor("the browser window", 30_000, () => browserWindow(run.browser.pid)).catch(() => undefined);
  const applied = await waitLog("setup applied", "ui: setup applied", 10_000);
  await sleep(2500);
  if (main) ps("print", main.hwnd, join(shots, "A10-browser.png"));
  record(
    "onboarding: finishing opens the browser window and the setup window goes",
    finished === true && !!main && applied === true && !setupWindow(run.browser.pid),
    `browser ${main?.hwnd ?? "none"}, setup window left: ${setupWindow(run.browser.pid)?.hwnd ?? "none"}`,
  );
  const layout = existsSync(layoutFile) ? JSON.parse(readFileSync(layoutFile, "utf8")) : null;
  const names: string[] = layout?.spaces?.map((space: { name: string }) => space.name) ?? [];
  const first = layout?.spaces?.[0]?.look;
  const hue = first ? first.colors[0][0] * 360 : -1;
  record(
    "onboarding: the look applies to the first space",
    !!first && Math.abs(hue - 135) < 2 && first.mode === "dark",
    first ? `first space hue ${hue.toFixed(0)}, mode ${first.mode}` : "no sidebar file",
  );
  record(
    "onboarding: Arc's spaces and Chrome's second profile become jaal spaces",
    ["Work", "Studio", "Side projects", "Reading", "Home"].every((name) => names.includes(name)),
    names.join(", "),
  );
  record(
    "onboarding: setup is marked done in the profile",
    existsSync(join(profile, "Default", "jaal-setup-done")),
    "",
  );
} catch (error) {
  record("onboarding", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(run.browser.pid);
}
run.foreground();

// A second start opens the browser window directly.
run = start();
try {
  const main = await waitFor("the browser window", 40_000, () => browserWindow(run.browser.pid)).catch(() => undefined);
  await sleep(2500);
  record(
    "onboarding: a second start opens the browser, not setup",
    !!main && !logHas("ui: setup opened") && !setupWindow(run.browser.pid),
    `browser ${main?.hwnd ?? "none"}`,
  );
} catch (error) {
  record("onboarding: second start", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(run.browser.pid);
}
run.foreground();
console.log(`screenshots in ${shots}`);
process.exit(finish());
