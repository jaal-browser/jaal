// Typing into the sidebar's own text fields after reading a page: Clean up's
// "Add a rule" and the space editor's name.
//
// The window is made its thread's active window first, as after the person
// last clicked it. Keys are then posted to whichever window Windows says has
// keyboard focus, which is where the person's typing goes. Posting them
// straight to the sidebar's window, as other checks do, would pass even when
// the page still has the keyboard.
//
// An active window comes to the front once the desktop has been idle a
// while, so this runs only where that takes no one's foreground: on the
// desktop checks.ts gives each check, which never takes input, or on a CI
// runner, where no one sits and the foreground watch is left out.
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, devToolsFlag, finish, inBackground, profileDir, ps, readLog, record,
  sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { CTRL, FOCUS, keyPress, pages, send } from "./devtools";

const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () => new Response("<!doctype html><title>Fixture notes</title><style>html{background:lime}</style><main>Fixture notes</main>", {
    headers: { "content-type": "text/html" },
  }),
});
const startPage = new URL("notes", fixture.url).href;
const root = profileDir("engine-sidebar-typing", "check");
const profile = join(root, "profile");
const log = join(root, "ui.log");
const layoutFile = join(profile, "Default", "jaal-sidebar.json");
// The space's name above Pinned, in DIPs, with no favorites.
const SPACE_LABEL = { x: 100, y: 101 };

function seed() {
  rmSync(profile, { recursive: true, force: true });
  // AI off: a rule matches the words in it, with no model to ask.
  mkdirSync(join(profile, "jaal-ai"), { recursive: true });
  writeFileSync(join(profile, "jaal-ai", "settings.json"), '{"enabled":false}');
  mkdirSync(join(profile, "Default"), { recursive: true });
  writeFileSync(layoutFile, JSON.stringify({
    version: 1, next_id: 3, active_space: 1, tabs: [], favorites: [],
    spaces: [
      { id: 1, name: "Personal", icon: "user", pinned: [] },
      { id: 2, name: "Dev", icon: "code", pinned: [] },
    ],
  }));
}

const spaceNames = () => {
  try {
    return (JSON.parse(readFileSync(layoutFile, "utf8")) as { spaces: { name: string }[] }).spaces.map((s) => s.name);
  } catch {
    return [];
  }
};

const runner = process.env.GITHUB_ACTIONS === "true";
if (!runner && ps("inputdesktop").trim() === "1") {
  record("sidebar typing: runs on a desktop no one uses", false,
    "this desktop takes the person's input; run bun engine/scripts/checks.ts --only sidebar-typing");
  process.exit(finish());
}

seed();
rmSync(log, { force: true });
const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: { ...process.env, JAAL_UI_CHECK_CLEANUP: "1", JAAL_UI_URL: startPage, JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});
const foreground = runner ? () => {} : watchForeground(browser.pid, "sidebar typing");
const current = () => readLog(log);
const line = (prefix: string, after = 0) =>
  waitFor(prefix, 8_000, () => current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(prefix)));

try {
  const scale = Number((await waitFor("browser scale", 30_000, () => current().match(/scale: ([\d.]+)/)))[1]);
  const px = (dip: number) => Math.round(dip * scale);
  const main = await waitFor("browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("fixture title", 15_000, () => current().includes('title: "Fixture notes"'));
  await sleep(1000);
  const shared = sharedOverlayRequested();
  const sidebar = await waitFor("sidebar", 8_000, () => shared
    ? sharedRegion(main.hwnd, log, "sidebar")
    : children(main.hwnd).find((view) => view.visible && view.className === "Zed::Window"
      && view.rect.right - view.rect.left < 300 * scale));
  const offset = "x" in sidebar && "y" in sidebar ? { x: Number(sidebar.x), y: Number(sidebar.y) } : { x: 0, y: 0 };
  const click = (x: number, y: number) => ps("postclick", sidebar.hwnd, Math.round(x + offset.x), Math.round(y + offset.y));
  const cleanup = async (label: string, after = 0) => {
    const [x, y] = (await line(`ui: cleanup control [${label}] `, after)).split(" ").slice(-2).map(Number);
    click(x * scale, y * scale);
  };
  const keyboard = () => ps("keyboardfocus", main.hwnd).trim();
  // What the person types: Windows delivers it to the focused window.
  const type = (text: string) => {
    const focused = keyboard();
    if (focused !== "0") ps("postchars", focused, text);
    return focused;
  };
  const readPage = () => {
    // A click on the page, where the person was reading, gives it the
    // keyboard.
    const [left, top, right, bottom] = ps("client", main.hwnd).trim().split(/\s+/).map(Number);
    ps("postclick", main.hwnd, Math.round((right - left) * 0.7), Math.round((bottom - top) / 2));
  };

  const pageHasKeyboard = async (name: string) => {
    const focused = await waitFor("the page to have the keyboard", 5_000, () => {
      const focused = keyboard();
      return focused !== "0" && focused !== sidebar.hwnd && focused;
    }).catch(() => keyboard());
    record(`sidebar typing: ${name}`, focused !== "0" && focused !== sidebar.hwnd,
      `focus ${focused}, sidebar ${sidebar.hwnd}`);
  };

  ps("activatebehind", main.hwnd);
  readPage();
  await pageHasKeyboard("a click on the page gives the page the keyboard");

  let before = current().length;
  await cleanup("Clean up options");
  await line("ui: cleanup menu toggled", before);
  await cleanup("Add a rule", before);
  const edit = current().length;
  await line("ui: cleanup control [Dev] ", before);
  await sleep(300);
  const ruleFocus = type("Fixture");
  record("sidebar typing: Add a rule gives the sidebar the keyboard",
    ruleFocus === sidebar.hwnd, `keys go to ${ruleFocus}, sidebar ${sidebar.hwnd}`);
  await cleanup("Dev", before);
  await cleanup("Next", edit);
  await cleanup("Save rule", edit);
  if (ruleFocus === sidebar.hwnd) await pageHasKeyboard("saving the rule gives the page the keyboard back");
  const reopen = current().length;
  // Controls log their place as they paint, and the sidebar may not paint again
  // after Save rule. Clean up has not moved since the editor opened.
  await cleanup("Clean up", edit);
  const applied = await line("ui: cleanup applied", reopen).catch(() => "no cleanup applied");
  record("sidebar typing: the typed rule moves the fixture tab to Dev",
    applied === "ui: cleanup applied 1 moves, archived 0", applied);
  ps("print", main.hwnd, join(root, "cleanup.png"));

  readPage();
  await pageHasKeyboard("a second click on the page gives the page the keyboard");
  ps("postdoubleclick", sidebar.hwnd, px(SPACE_LABEL.x) + offset.x, px(SPACE_LABEL.y) + offset.y);
  // The editor logs nothing as it opens; its name field takes the keyboard.
  await waitFor("the space editor's name to take the keyboard", 3_000, () => keyboard() === sidebar.hwnd)
    .catch(() => undefined);
  ps("print", main.hwnd, join(root, "space-editor-open.png"));
  const nameFocus = type("Reading");
  record("sidebar typing: the space editor gives the sidebar the keyboard",
    nameFocus === sidebar.hwnd, `keys go to ${nameFocus}, sidebar ${sidebar.hwnd}`);
  const renamed = await waitFor("the new name saved", 5_000, () => spaceNames().includes("Reading")).catch(() => false);
  record("sidebar typing: the typed name renames the space", renamed === true, JSON.stringify(spaceNames()));
  ps("print", main.hwnd, join(root, "space-editor.png"));

  if (!shared) {
    ps("postkey", sidebar.hwnd, "esc");
    const layers = () => children(main.hwnd).filter((view) => view.visible && view.className === "Zed::Window");
    await waitFor("the editor to close", 5_000, () => layers().some((view) =>
      view.hwnd === sidebar.hwnd && view.rect.right - view.rect.left < px(300)));
    await send(pages(profile).find((page) => page.url === startPage), [FOCUS, ...keyPress(0xbc, CTRL)]);
    await line("ui: settings opened");
    await waitFor("Settings above the page", 5_000, () => layers().length === 2);
    ps("postdoubleclick", sidebar.hwnd, px(SPACE_LABEL.x), px(SPACE_LABEL.y));
    await waitFor("the editor over Settings", 5_000, () => layers().some((view) =>
      view.hwnd === sidebar.hwnd && view.rect.right - view.rect.left > px(300)));
    await sleep(300);
    // Child windows are returned front to back. The editor crosses into
    // Settings, so checking the keyboard alone misses a clipped editor.
    const [front, back] = layers();
    record("the space editor extends over Settings", front?.hwnd === sidebar.hwnd
      && !!back && front.rect.right > back.rect.left,
      `front ${front?.hwnd}, sidebar ${sidebar.hwnd}, Settings starts at ${back?.rect.left}`);
    const shot = join(root, "space-editor-over-settings.png");
    ps("print", main.hwnd, shot);
    if (front?.hwnd === sidebar.hwnd && back) {
      // Windows can cut out the whole sidebar rectangle, exposing the
      // fixture through the empty margin between the editor and Settings.
      const [left, top] = ps("rect", main.hwnd).trim().split(/\s+/).map(Number);
      const x = front.rect.right - left - px(6);
      const y = Math.round((back.rect.top + back.rect.bottom) / 2) - top;
      const [r, g, b] = ps("pngpixel", shot, x, y).trim().split(/\s+/).map(Number);
      record("Settings covers the web page beside the editor", g - Math.max(r, b) < 100, `margin ${r} ${g} ${b}`);
    }
  }
} catch (error) {
  record("sidebar typing", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
  await browser.exited;
  fixture.stop(true);
}
foreground();
process.exit(finish());
