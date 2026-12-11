// The browser's main shortcuts, pressed while the Library or Settings has
// the keyboard. Each is a GPUI window of its own over the page, so a key
// there reaches the shell only if that view hands it on.
import { rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, devToolsFlag, devToolsHttp, finish, inBackground, profileDir, ps, readLog,
  record, sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { CTRL, FOCUS, keyPress, pages, send } from "./devtools";

const profile = profileDir("engine-view-shortcuts", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });

const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: (request) => new Response(`<!doctype html><title>${new URL(request.url).pathname.slice(1)}</title>`, {
    headers: { "content-type": "text/html" },
  }),
});
const origin = `http://127.0.0.1:${fixture.port}`;
const first = `${origin}/first`;
const second = `${origin}/second`;

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: `${first}|${second}`, JAAL_UI_THEME: "light", JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});
const watch = watchForeground(browser.pid, "view-shortcuts");

const tabCount = () => pages(profile).filter(({ url }) => url.startsWith(origin)).length;

const current = () => readLog(log);
const logged = (text: string, after: number, timeout = 4_000) =>
  waitFor(text, timeout, () => current().slice(after).includes(text)).then(() => true, () => false);

type View = { name: string; key: number; opened: string; closed: string };
const views: View[] = [
  { name: "Library", key: 0x48, opened: "ui: library opened", closed: "ui: library closed" },
  { name: "Settings", key: 0xbc, opened: "ui: settings opened", closed: "ui: settings closed" },
];

try {
  await waitFor("both fixture tabs", 30_000, () => tabCount() === 2);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((window) => window.owner === "0"));
  const sidebar = await waitFor("the sidebar", 10_000, () =>
    children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window"));
  const page = () => pages(profile).find(({ url }) => url === first)!;
  const gpuiViews = () => children(main.hwnd)
    .filter((window) => window.visible && window.className === "Zed::Window" && window.hwnd !== sidebar.hwnd);
  const closeBar = async (viewHwnd: string) => {
    const bar = await waitFor("the command bar window", 5_000, () =>
      gpuiViews().find((window) => window.hwnd !== viewHwnd));
    const before = current().length;
    ps("postkey", bar.hwnd, "esc");
    if (!await logged("ui: command bar closed", before)) throw new Error("The command bar did not close");
    await waitFor("the command bar window to close", 5_000, () =>
      !gpuiViews().some((window) => window.hwnd === bar.hwnd));
  };

  // Ctrl+Shift+T needs a closed tab to bring back. Chromium keeps no entry
  // for a tab closed before its first page committed.
  await waitFor("the second tab to load", 15_000, () =>
    pages(profile).some(({ url, title }) => url === second && title === "second"));
  devToolsHttp(profile, `/json/close/${pages(profile).find(({ url }) => url === second)!.id}`);
  await waitFor("the second tab to close", 10_000, () => tabCount() === 1);

  const open = async (view: View) => {
    const events = current();
    if (events.lastIndexOf(view.opened) <= events.lastIndexOf(view.closed)) {
      await send(page(), [FOCUS, ...keyPress(view.key, CTRL)]);
      if (!await logged(view.opened, events.length, 8_000)) throw new Error(`${view.name} did not open`);
    }
    return waitFor(`the ${view.name} window`, 8_000, () => gpuiViews().length === 1 && gpuiViews()[0]);
  };
  const press = async (view: View, chord: string, key: string) => {
    const window = await open(view);
    await sleep(300);
    const before = current().length;
    ps("sendchord", window.hwnd, chord, key);
    return { before, viewHwnd: window.hwnd };
  };

  for (const view of views) {
    const newTab = await press(view, "ctrl", "t");
    // A bar acts on the covered tab, so it takes the view's place.
    const composer = await logged("ui: command bar opened (NewTab)", newTab.before);
    const composerReplaced = await logged(view.closed, newTab.before);
    record(`view shortcuts: Ctrl+T in ${view.name} opens the composer in its place`, composer && composerReplaced,
      `${composer ? "opened" : "nothing opened"}, view ${composerReplaced ? "closed" : "still open"}`);
    if (composer) await closeBar(newTab.viewHwnd);

    const focusAddress = await press(view, "ctrl", "l");
    const address = await logged("ui: command bar opened (ThisTab)", focusAddress.before);
    const addressReplaced = await logged(view.closed, focusAddress.before);
    record(`view shortcuts: Ctrl+L in ${view.name} opens the address bar in its place`, address && addressReplaced,
      `${address ? "opened" : "nothing opened"}, view ${addressReplaced ? "closed" : "still open"}`);
    if (address) await closeBar(focusAddress.viewHwnd);

    const restore = await press(view, "ctrl+shift", "t");
    const reopened = await waitFor("the closed tab", 4_000, () => tabCount() === 2).then(() => true, () => false);
    const revealed = await logged(view.closed, restore.before);
    record(`view shortcuts: Ctrl+Shift+T in ${view.name} reveals the reopened tab`, reopened && revealed,
      `${tabCount()} tabs, view ${revealed ? "closed" : "still open"}`);
    const back = pages(profile).find(({ url }) => url === second);
    if (back) {
      devToolsHttp(profile, `/json/close/${back.id}`);
      await waitFor("the second tab to close again", 10_000, () => tabCount() === 1);
    }

    const close = await press(view, "ctrl", "w");
    const closed = await logged(view.closed, close.before);
    await sleep(500);
    record(`view shortcuts: Ctrl+W in ${view.name} closes it and no tab`, closed && tabCount() === 1,
      `${closed ? "closed" : "still open"}, ${tabCount()} tab`);
  }
} catch (error) {
  record("view shortcuts", false, String(error instanceof Error ? error.message : error));
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  fixture.stop(true);
  watch();
}
process.exit(finish());
