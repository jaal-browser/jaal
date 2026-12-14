// `bun engine/scripts/check-library.ts`: the Library.
//
// A Today tab that closes leaves a task in the Library's History file,
// named after its page. The Library button at the left of the foot opens
// the Library as its own window over the page area, beside the sidebar,
// and Esc closes it.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: clicks and keys are posted to windows.
// The tab is closed through the DevTools port, as a page or an extension
// closing it would. History leaves out pages that only pass the browser on
// (a script hop, a bot check), and history-hover.png shows a hovered row's
// title ending before its buttons.

import { Database } from "bun:sqlite";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  closeDevToolsBrowser,
  devToolsFlag,
  devToolsHttp,
  children,
  sharedOverlayRequested,
  sharedRegion,
  finish,
  inBackground,
  libraryPeek,
  openLibraryFromPeek,
  profileDir,
  ps,
  readLog,
  record,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
  type ChildWindow,
} from "./accept";
import { targets as allTargets } from "./devtools";

const profile = profileDir("engine-library", "check");
rmSync(profile, { recursive: true, force: true });
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });
const libraryFile = join(profile, "Default", "jaal-library.json");

const browser = Bun.spawn(
  [EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()],
  {
    env: { ...process.env, JAAL_UI_URL: "https://example.com/|https://example.org/|https://example.net/", JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  },
);
const foreground = watchForeground(browser.pid, "library");

// A script hop titled with its own address, as Google's sgsync is; a bot
// check; and a page whose title runs past its row's buttons.
const LONG_TITLE = "Designing a calm, fast browser sidebar that keeps every tab one keystroke away – Field Notes";
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: (request) => {
    const page = new URL(request.url).pathname;
    const html = page === "/sgsync" ? "<script>document.title = location.href</script>hop"
      : page === "/verify" ? "<title>Verifying…</title>checking"
      : `<title>${LONG_TITLE}</title>long`;
    return new Response(html, { headers: { "content-type": "text/html; charset=utf-8" } });
  },
});
const fixtureUrl = (path: string) => `http://127.0.0.1:${fixture.port}${path}`;
const hopUrl = fixtureUrl(`/sgsync?url=${encodeURIComponent(fixtureUrl("/home"))}&sig=AbC123`);

const targets = () => allTargets(profile);
const deleteUrl = "https://example.com/";
const keepUrl = "https://example.org/";
let deletedPage: string | undefined;
const tasks = (): { title: string; how: string; pages: { url: string }[] }[] => {
  if (!existsSync(libraryFile)) return [];
  try {
    return JSON.parse(readFileSync(libraryFile, "utf8")).tasks;
  } catch {
    return [];
  }
};

try {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const height = Number((await waitFor("its height", 5_000, () => readLog(log).match(/client_height: (\d+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the pages", 30_000, () => ["example.com", "example.org", "example.net"].every((host) => readLog(log).includes(host)));
  await sleep(2000);
  const views = () => children(main.hwnd).filter((c) => c.visible && c.className === "Zed::Window");
  const shared = sharedOverlayRequested();
  const sidebar = () => shared ? sharedRegion(main.hwnd, log, "sidebar")!
    : views().sort((a, b) => b.rect.bottom - b.rect.top - (a.rect.bottom - a.rect.top))[0];
  const px = (v: number) => Math.round(v * scale);
  const todayFirst = 192;
  const laterRow = 5 + 3 * 28 + 9;
  const laterPoint = { x: px(8 + 216 + 100), y: px(todayFirst + laterRow + 28 + 14) };
  const [clientLeft, clientTop] = ps("client", main.hwnd).split(/\s+/).map(Number);
  const laterHit = () => {
    const side = sidebar();
    return ps("childat", main.hwnd,
      side.rect.left - clientLeft + laterPoint.x,
      side.rect.top - clientTop + laterPoint.y).split(/\s+/)[0];
  };
  const openLaterMenu = async () => {
    ps("postright", sidebar().hwnd, px(100), px(todayFirst));
    await sleep(700);
    ps("postclick", sidebar().hwnd, px(100), px(todayFirst + laterRow + 14));
    return await waitFor("the Later submenu over the page", 5_000, () =>
      (!shared || sharedRegion(main.hwnd, log, "submenu") !== undefined)
      && laterHit() === sidebar().hwnd,
    ).catch(() => false);
  };

  // Close example.org's tab.
  const org = await waitFor("example.org's target", 10_000, () =>
    targets().find((t) => t.type === "page" && t.url.includes("example.org")),
  );
  devToolsHttp(profile, `/json/close/${org.id}`);
  const task = await waitFor("its task", 10_000, () =>
    tasks().find((t) => t.pages.some((p) => p.url.includes("example.org"))),
  ).catch(() => undefined);
  record(
    "library: a Today tab that closes leaves a task in History, named after its page",
    task !== undefined && task.how === "closed" && task.title.length > 0,
    task ? `"${task.title}", ${task.how}` : `no task in ${libraryFile}`,
  );

  // The Library's button: the foot's first, 6 DIPs in from the sidebar's
  // padding. It opens the peek over the sidebar's corner.
  const before = views().length;
  const side = sidebar();
  ps("postclick", side.hwnd, px(10 + 6 + 14), px(height - 21));
  const peeked = await waitFor("the peek", 5_000, () => readLog(log).includes("ui: library peek opened (Recent)")).catch(() => false);
  const peek = await waitFor("the peek's panel", 5_000, () => libraryPeek(main.hwnd, log, scale, shared)).catch(() => undefined);
  record(
    "library: its button opens the Library peek",
    peeked === true && peek !== undefined,
    peek ? `peek panel bottom at ${peek.bottom}` : "no peek",
  );
  await openLibraryFromPeek(main.hwnd, log, scale, shared);
  const opened = await waitFor("the library", 5_000, () => readLog(log).includes("ui: library opened")).catch(() => false);
  const library = await waitFor("the Library window beside the sidebar", 5_000, () =>
    shared ? sharedRegion(main.hwnd, log, "library") : views().find((v) => v.hwnd !== side.hwnd && v.rect.left >= side.rect.right - 2),
  ).catch(() => undefined);
  record(
    "library: the peek's Open Library opens the Library as a window over the page, beside the sidebar",
    opened === true && library !== undefined && library.rect.left >= side.rect.right - 2 &&
      views().length === before + (shared ? 0 : 1),
    library ? `over the page at ${library.rect.left},${library.rect.top}` : `${views().length} views, ${before} before`,
  );
  ps("print", main.hwnd, join(profile, "..", "library.png"));

  if (library) {
    if (!shared) {
      record("library: the tab's Later submenu sits above the Library",
        await openLaterMenu(), "checks window order at the submenu's second choice");
      ps("postkey", sidebar().hwnd, "esc");
      await waitFor("the sidebar to return to its normal width", 5_000, () =>
        sidebar().rect.right - sidebar().rect.left < laterPoint.x);
    }
    ps("postkey", library.hwnd, "esc");
    const closed = await waitFor("the close", 5_000, () => readLog(log).includes("ui: library closed")).catch(() => false);
    const hidden = await waitFor("the Library to leave the page", 5_000, () =>
      shared ? !sharedRegion(main.hwnd, log, "library") : !views().some((view) => view.hwnd === library.hwnd),
    ).catch(() => false);
    record("library: Esc closes it", closed === true && hidden === true && views().length === before, `${views().length} views`);
  }

  // Snooze example.com's tab from its menu: right-click its Today row (the
  // first, 192 DIPs down), then Later, under Copy link, Pin and Add to
  // favorites and a separator, which opens its times beside the menu; the
  // second is "In 3 hours".
  const submenuHit = await openLaterMenu();
  record("library: the Later submenu sits above the native web page",
    submenuHit, "checks window order at the submenu's second choice");
  ps("print", main.hwnd, join(profile, "..", "later-menu.png"));
  // The menu sits 8 DIPs in; its submenu 220 - 4 DIPs right of it, level
  // with the Later row.
  if (submenuHit) ps("postclick", sidebar().hwnd, laterPoint.x, laterPoint.y);
  const snoozed = await waitFor("the snooze", 10_000, () =>
    tasks().find((t) => t.how === "snoozed" && t.pages.some((p) => p.url.includes("example.com"))),
  ).catch(() => undefined);
  const later = (snoozed as { later?: { label: string } } | undefined)?.later;
  record(
    "library: Later in a tab's menu closes the tab into Later, and a toast offers Undo",
    later?.label === "In 3 hours" && readLog(log).includes("ui: snoozed until In 3 hours"),
    later ? `waiting: ${later.label}` : "nothing snoozed",
  );
  ps("print", main.hwnd, join(profile, "..", "snoozed.png"));

  // Undo, at the toast's right end above the foot.
  ps("postclick", sidebar().hwnd, px(10 + 216 - 12 - 14), px(height - 42 - 6 - 19));
  const back = await waitFor("the tab back", 10_000, () => readLog(log).includes("ui: library opened task")).catch(() => false);
  await waitFor("the reopened tab's target", 5_000, () => targets().some((t) => t.type === "page" && t.url.includes("example.com"))).catch(() => false);
  const waiting = tasks().filter((t) => (t as { later?: unknown }).later).length;
  record(
    "library: Undo brings the tab back and takes it out of Later",
    back === true && waiting === 0 && targets().some((t) => t.type === "page" && t.url.includes("example.com")),
    `reopened: ${back}; still waiting: ${waiting}`,
  );

  // Last, so no subsequent visit adds this page back to History.
  // The button opens the peek at Recent; its Open Library opens History.
  ps("postclick", sidebar().hwnd, px(10 + 6 + 14), px(height - 21));
  await openLibraryFromPeek(main.hwnd, log, scale, shared);
  const reopened = await waitFor("the Library again", 5_000, () =>
    shared ? sharedRegion(main.hwnd, log, "library") : views().find((v) => v.hwnd !== sidebar().hwnd && v.rect.left >= sidebar().rect.right - 2),
  );
  await sleep(1000);
  ps("postchars", reopened.hwnd, "example.com");
  await sleep(300);
  ps("postkey", reopened.hwnd, "down");
  await sleep(300);
  ps("postkey", reopened.hwnd, "delete");
  deletedPage = await waitFor("the delete", 5_000, () => readLog(log).match(/ui: library deleted a history page: (\S+)/)?.[1]).catch(() => undefined);
  await sleep(500);
  ps("print", main.hwnd, join(profile, "..", "history-deleted.png"));
  ps("postkey", reopened.hwnd, "esc");
  await sleep(500);

  // A page is listed when a search for it finds a row that can be deleted.
  for (const url of [hopUrl, fixtureUrl("/verify"), fixtureUrl("/long")]) devToolsHttp(profile, `/json/new?${url}`, "PUT");
  await sleep(4000);
  const deleted = () => [...readLog(log).matchAll(/ui: library deleted a history page: (\S+)/g)].map((match) => match[1]);
  type Pane = Pick<ChildWindow, "hwnd" | "rect"> & { x?: number };
  const pickAndDelete = async (library: Pane) => {
    ps("postkey", library.hwnd, "down");
    await sleep(300);
    ps("postkey", library.hwnd, "delete");
  };
  const deleteFirstMatch = async (words: string, deleteRow = pickAndDelete) => {
    ps("postclick", sidebar().hwnd, px(10 + 6 + 14), px(height - 21));
    await openLibraryFromPeek(main.hwnd, log, scale, shared);
    const library = await waitFor("the Library", 5_000, () =>
      shared ? sharedRegion(main.hwnd, log, "library") : views().find((v) => v.hwnd !== sidebar().hwnd && v.rect.left >= sidebar().rect.right - 2),
    );
    await sleep(800);
    const count = deleted().length;
    ps("postchars", library.hwnd, words);
    await sleep(500);
    await deleteRow(library);
    const gone = await waitFor("a delete", 3_000, () => deleted().length > count && deleted().at(-1)).catch(() => undefined);
    ps("postkey", library.hwnd, "esc");
    await sleep(500);
    return gone;
  };
  const hop = await deleteFirstMatch("sgsync");
  const check = await deleteFirstMatch("Verifying");
  // The first row, under the day's header. The pointer on it brings out its
  // buttons, and the last one removes it.
  const titled = await deleteFirstMatch("Designing a calm", async (library) => {
    const { x: left = 0 } = library;
    // Search wraps below the sections on narrow panels. Its logged center
    // is in window pixels, including any shared overlay offset.
    const search = [...readLog(log).matchAll(/ui: library section Search (\d+) (\d+)/g)].at(-1);
    if (!search) throw new Error("Missing Library search position");
    // Half the field, bottom padding, day heading, then half a row.
    const y = Number(search[2]) + px(16 + 8 + 36 + 18);
    ps("postmove", library.hwnd, left + px(160), y);
    await sleep(800);
    ps("print", main.hwnd, join(profile, "..", "history-hover.png"));
    ps("postclick", library.hwnd, left + library.rect.right - library.rect.left - px(26), y);
  });
  record(
    "library: History leaves out a script hop and a bot check, and a hovered row's button removes a titled page",
    hop === undefined && check === undefined && titled === fixtureUrl("/long"),
    `hop: ${hop ?? "not listed"}; "Verifying…": ${check ?? "not listed"}; titled page: ${titled ?? "not listed"}`,
  );
} catch (error) {
  record("library", false, String(error instanceof Error ? error.message : error));
} finally {
  fixture.stop(true);
  await closeDevToolsBrowser(profile);
  const exited = await Promise.race([browser.exited.then(() => true), sleep(15_000).then(() => false)]);
  if (!exited) {
    record("library: Chrome closes and flushes History", false, "Chrome stayed open");
    stopTree(browser.pid);
    await browser.exited;
  }
}
foreground();
try {
  // Chrome holds the history database exclusively while its profile is open.
  const history = new Database(join(profile, "Default", "History"), { readonly: true });
  try {
    const url = history.query("SELECT url FROM urls WHERE url = ?");
    const removed = url.get(deleteUrl) === null;
    const kept = url.get(keepUrl) !== null;
    record(
      "library: Delete on a History page takes it out of Chrome's history",
      deletedPage === deleteUrl && removed && kept,
      `deleted: ${deletedPage ?? "none"}, ${deleteUrl} gone: ${removed}, ${keepUrl} kept: ${kept}`,
    );
  } finally {
    history.close();
  }
} catch (error) {
  record("library: Delete on a History page takes it out of Chrome's history", false, String(error));
}
process.exit(finish());
