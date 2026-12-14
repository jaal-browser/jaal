// `bun engine/scripts/check-address-bar.ts`: the address bar, option B (one
// ranked list), in the real browser.
//
// A local site has three pages. The browser opens on "Garden notes", then:
//   - Ctrl+K and "notes" in one burst: the session's first query lists the
//     garden page from history.
//   - Ctrl+L lifts the tab's address into the centered bar, selected; typing
//     its address and Enter loads it again, and then typing the other
//     page's address and Enter loads that in the same tab.
//   - Ctrl+T, then the start of the garden page's address: the top hit is
//     that page, completed inline in the field; Enter opens it in a new tab.
//   - `>` lists commands; "pin" and Enter pins the tab.
//   - With the other tab closed, Ctrl+T with nothing typed shows the pinned
//     page as a tile and the closed one under Continue. Esc closes the bar.
//   - An address first opened with Ctrl+T completes inline on the next Ctrl+T.
//   - `>` and "toggle sid", Enter: the sidebar hides.
// Screenshots: mid-typing, the command list, the empty bar.
//
// Ctrl+L and Ctrl+T go to the page as keys (DevTools sends them with a
// native key code, so they take the browser's key path, as in
// check-find.ts); text and Enter are posted to the bar's window. Needs a
// built engine and the UI library in out/Release (or JAAL_ENGINE_OUT). It
// never moves the pointer or takes the foreground.

import { Database } from "bun:sqlite";
import { dlopen } from "bun:ffi";
import { rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  devToolsFlag,
  devToolsHttp,
  devToolsPort,
  children,
  sharedOverlayRequested,
  sharedRegion,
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
  barWindowWidth,
  barFit,
  escapeBar,
} from "./accept";
import { CTRL, FOCUS, keyPress, pages as pagesOf, send, type Target } from "./devtools";

const profile = profileDir("engine-address-bar", "check");
const log = join(profile, "..", "check-ui.log");
const shots = {
  typing: join(profile, "..", "address-bar-typing.png"),
  commands: join(profile, "..", "address-bar-commands.png"),
  empty: join(profile, "..", "address-bar-empty.png"),
  thisTab: join(profile, "..", "address-bar-this-tab.png"),
};
rmSync(log, { force: true });

const pages: Record<string, string> = {
  "/garden-notes": "Garden notes",
  "/other-page": "Other page",
  "/": "Unvisited start page",
};
let servedAnswer = false;
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    const url = new URL(request.url);
    const path = url.pathname;
    if (path.startsWith("/complete/")) {
      const q = url.searchParams.get("q");
      if (q === "7*6") servedAnswer = true;
      return Response.json(q === "7*6"
        ? [q, ["= 42"], [], [], { "google:suggesttype": ["CALCULATOR"] }]
        : [q, []]);
    }
    const title = pages[path] ?? "Not here";
    return new Response(`<!doctype html><title>${title}</title><p style='font:20px sans-serif'>${title}</p>`, {
      headers: { "content-type": "text/html" },
    });
  },
});
const HOST = `127.0.0.1:${server.port}`;
const GARDEN = `http://${HOST}/garden-notes`;
const OTHER = `http://${HOST}/other-page`;
// Chrome can inline a host-only URL after one typed visit. A URL with a path
// needs two, so use a different host at the root for this first-visit case.
const UNVISITED = `http://localhost:${server.port}/`;

const targets = () => pagesOf(profile);

const ctrlKey = (url: string, code: number) =>
  send(targets().find((t) => t.url.startsWith(url)), [FOCUS, ...keyPress(code, CTRL)]);

const VK_K = 0x4b;
const VK_L = 0x4c;
const VK_T = 0x54;

function postMessages(hwnd: string, what: string, messages: [number, number, number][]) {
  const user32 = dlopen("user32.dll", {
    PostMessageW: { args: ["u64", "u32", "u64", "i64"], returns: "i32" },
  });
  try {
    for (const [message, wParam, lParam] of messages) {
      if (!user32.symbols.PostMessageW(BigInt(hwnd), message, BigInt(wParam), BigInt(lParam))) throw Error(`could not post ${what}`);
    }
  } finally {
    user32.close();
  }
}

// WM_SYSKEYDOWN's context bit says Alt was down when Enter was pressed.
// Posting to the bar leaves the developer's keyboard and foreground alone.
const altEnter = (hwnd: string) =>
  postMessages(hwnd, "Alt+Enter", [[0x104, 13, 0x201c0001], [0x105, 13, 0xe01c0001]]);

// postchars spaces its WM_CHARs 15 ms apart; these all queue at once, as a
// paste or a fast typist's text does.
const postBurst = (hwnd: string, text: string) =>
  postMessages(hwnd, text, Array.from({ length: text.length }, (_, index) => [0x102, text.charCodeAt(index), 1]));

let mark = 0;
/// What the UI logged since the last `since()`.
const fresh = () => readLog(log).slice(mark);
const since = () => {
  mark = readLog(log).length;
};

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), `--google-base-url=http://${HOST}/`,
  "--host-resolver-rules=MAP example.com 127.0.0.1, MAP unrelated.example 127.0.0.1", "--no-proxy-server", ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: GARDEN, JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});

const foreground = watchForeground(browser.pid, "address bar");
try {
  await waitFor("this browser's debugging port", 30_000, () => devToolsPort(profile));
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the page", 20_000, () => targets().find((t) => t.url === GARDEN));
  // History writes the visit a moment after the page loads.
  await sleep(3000);

  const shared = sharedOverlayRequested();
  const openBar = (what: string) =>
    waitFor(what, 5_000, () =>
      shared ? sharedRegion(main.hwnd, log, "command-bar") : children(main.hwnd).find(
        (c) => c.visible && c.className === "Zed::Window" && Math.abs(c.rect.right - c.rect.left - barWindowWidth(log, scale)) < 4,
      ),
    );
  const closed = (hwnd: string) =>
    waitFor("the bar to close", 5_000, () => shared
      ? !sharedRegion(main.hwnd, log, "command-bar")
      : !children(main.hwnd).some((c) => c.hwnd === hwnd && c.visible)).catch(
      () => false,
    );
  /// Waits until Chrome has answered for `text` and the bar has shown it.
  const answered = (text: string) =>
    waitFor(`Chrome's suggestions for ${text}`, 15_000, () =>
      fresh().match(new RegExp(`ui: bar top hit [^\\n]*completion "[^"\\n]*"`)) &&
      fresh().includes(`ui: suggestions for "${text}"`)
        ? fresh()
        : undefined,
    );

  // The session's first query, arriving in one burst so Chrome is asked
  // only once. "notes" is inside the visited page's address and title, not
  // at its start, so only Chrome's history index finds it, and that index
  // must be loaded before the first query rather than by it.
  since();
  await ctrlKey(GARDEN, VK_K);
  const first = await openBar("the bar for the session's first query");
  postBurst(first.hwnd, "notes");
  const firstAnswer = await waitFor("Chrome's suggestions for notes", 15_000, () =>
    fresh().match(/ui: suggestions for "notes": (.*)/)?.[1],
  ).catch(() => undefined);
  // A query for a prefix would start the index load and hide the bug.
  const firstAsked = readLog(log).match(/ui: asked Chrome for "([^"]*)"/)?.[1];
  record(
    "address bar: the session's first query lists a visited page from history",
    firstAsked === "notes" && firstAnswer?.split(", ").includes(`history ${GARDEN}`) === true,
    firstAsked === "notes"
      ? firstAnswer ?? "Chrome never answered"
      : `the burst reached Chrome in pieces: it was asked "${firstAsked}" first`,
  );
  await escapeBar(first.hwnd, log);
  await closed(first.hwnd);
  await sleep(500);

  // Ctrl+L: this tab's address, selected, in the centered bar.
  since();
  const garden = targets().find((t) => t.url === GARDEN)!;
  await ctrlKey(GARDEN, VK_L);
  const lifted = await openBar("the bar with this tab's address");
  const selected = await waitFor("the address selected", 3_000, () =>
    fresh().match(/ui: bar field "([^"]*)" selected (\d+)\.\.(\d+)/),
  ).catch(() => null);
  await sleep(400);
  ps("print", main.hwnd, shots.thisTab);
  record(
    "address bar: Ctrl+L lifts this tab's address into the centered bar, selected",
    fresh().includes("ui: command bar opened (ThisTab)") &&
      selected !== null &&
      selected[1] === GARDEN &&
      Number(selected[2]) === 0 &&
      Number(selected[3]) === GARDEN.length,
    selected ? `field "${selected[1]}" selected ${selected[2]}..${selected[3]}; ${shots.thisTab}` : "no field logged",
  );
  ps("postchars", lifted.hwnd, `${HOST}/garden-notes`);
  await answered(`${HOST}/garden-notes`).catch(() => undefined);
  ps("postkey", lifted.hwnd, "enter");
  const reloaded = await waitFor("the garden page loaded again", 5_000, () =>
    fresh().includes(`ui: bar picked Go("${GARDEN}")`),
  ).catch(() => false);
  record(
    "address bar: Enter on this tab's own address loads it again",
    reloaded === true,
    reloaded ? `picked ${GARDEN}` : "the bar picked nothing: Enter did not reach it",
  );
  await closed(lifted.hwnd);
  await sleep(1500);
  since();
  await ctrlKey(GARDEN, VK_L);
  const again = await openBar("the bar with this tab's address again");
  ps("postchars", again.hwnd, `${HOST}/other-page`);
  await answered(`${HOST}/other-page`).catch(() => undefined);
  ps("postkey", again.hwnd, "enter");
  const sameTab = await waitFor("the other page in the same tab", 10_000, () =>
    targets().find((t) => t.id === garden.id && t.url === OTHER),
  ).catch(() => undefined);
  record(
    "address bar: Enter on a new address loads it in the same tab",
    sameTab !== undefined && targets().length === 1,
    `tab ${garden.id} shows ${targets().find((t) => t.id === garden.id)?.url}; ${targets().length} tabs; picked ${fresh().match(/ui: bar picked (.*)/)?.[1]}`,
  );
  await closed(again.hwnd);
  await sleep(1500);

  // Ctrl+T and the start of the garden page's address: it is the top hit,
  // completed inline.
  since();
  await ctrlKey(OTHER, VK_T);
  const bar = await openBar("the bar for a new tab");
  const typed = `${HOST}/gar`;
  ps("postchars", bar.hwnd, typed);
  const shown = await answered(typed).catch(() => undefined);
  const top = shown?.match(/ui: bar top hit (\S+) "([^"]*)" \(([^\n]*)\), completion "([^"]*)"/g)?.pop();
  const completion = fresh().match(/ui: bar field "([^"]*)" selected (\d+)\.\.(\d+)/g)?.pop();
  await sleep(500);
  ps("print", main.hwnd, shots.typing);
  record(
    "address bar: typing shows the garden page as the top hit",
    top !== undefined && top.includes("garden-notes"),
    `${top ?? "no top hit logged"}; ${shots.typing}`,
  );
  record(
    "address bar: and completes it inline, selected after the typed text",
    completion !== undefined && completion.includes("garden-notes") && completion.includes(`selected ${typed.length}..`),
    completion ?? "no completion shown",
  );
  ps("postkey", bar.hwnd, "enter");
  const opened = await waitFor("the garden page in a new tab", 10_000, () =>
    targets().length === 2 && targets().find((t) => t.url === GARDEN),
  ).catch(() => undefined);
  record(
    "address bar: Enter opens the top hit in a new tab",
    opened !== undefined && targets().some((t) => t.url === OTHER),
    `${targets().length} tabs: ${targets().map((t) => t.url).join(", ")}`,
  );
  await closed(bar.hwnd);
  await sleep(1000);

  // `>`: the command list. "pin", Enter: the garden tab is pinned.
  since();
  await ctrlKey(GARDEN, VK_T);
  const commandBar = await openBar("the bar for commands");
  ps("postchars", commandBar.hwnd, ">");
  const listed = await waitFor("the command list", 5_000, () => fresh().match(/ui: bar commands: ([^\n]*)/)).catch(
    () => null,
  );
  await sleep(500);
  ps("print", main.hwnd, shots.commands);
  record(
    "address bar: > lists commands",
    listed !== null && listed[1].includes("Hide sidebar") && listed[1].includes("Open history"),
    `${listed?.[1] ?? "none logged"}; ${shots.commands}`,
  );
  // However many there are, the list scrolls past eight rows: the field
  // and the footer, the list's edge and padding, and eight rows, 87 + 9 +
  // 320 DIPs. The bar's window adds its shadow's margin on each side.
  const tall = shared
    ? sharedRegion(main.hwnd, log, "command-bar")
    : children(main.hwnd).find((c) => c.hwnd === commandBar.hwnd);
  const barHeight = tall ? Math.round((tall.rect.bottom - tall.rect.top) / scale) - (shared ? 0 : 2 * (barFit(log)?.margin ?? Number.NaN)) : -1;
  record("address bar: the command list scrolls instead of growing past eight rows", barHeight > 0 && barHeight <= 426, `bar ${barHeight} DIPs tall`);
  record("address bar: command mode prompts for a command", fresh().includes("ui: bar placeholder Type a command"), shots.commands);
  ps("postchars", commandBar.hwnd, "pin");
  await waitFor("the pin command", 5_000, () => fresh().match(/ui: bar commands: Pin this tab\r?\n/)).catch(() => null);
  ps("postkey", commandBar.hwnd, "enter");
  const pinned = await waitFor("the tab pinned", 5_000, () => fresh().includes("ui: bar runs Menu(PinTab")).catch(() => false);
  record("address bar: Enter on a command runs it (Pin this tab)", pinned === true, pinned ? "pinned" : "not run");
  await closed(commandBar.hwnd);

  // The other tab closes; the empty bar leaves out the tab you are on and
  // shows the closed one under Closed.
  const other = targets().find((t) => t.url === OTHER);
  if (other) devToolsHttp(profile, `/json/close/${other.id}`);
  await waitFor("the other tab to close", 5_000, () => targets().length === 1).catch(() => undefined);
  await sleep(1000);
  since();
  await ctrlKey(GARDEN, VK_T);
  const empty = await openBar("the empty bar");
  const lists = await waitFor("the empty bar's list", 5_000, () => fresh().match(/ui: bar empty: recent \[([^\]]*)\], closed \[([^\]]*)\]/)).catch(
    () => null,
  );
  await sleep(500);
  ps("print", main.hwnd, shots.empty);
  record(
    "address bar: with nothing typed, the closed tab is under Closed and the current tab is not listed",
    lists !== null && !lists[1].includes("Garden notes") && lists[2].includes("Other page"),
    `recent [${lists?.[1]}], closed [${lists?.[2]}]; ${shots.empty}`,
  );
  ps("postkey", empty.hwnd, "esc");
  const escaped = await closed(empty.hwnd);
  record("address bar: Esc closes the bar", escaped === true, escaped ? "closed" : "still open");

  since();
  await ctrlKey(GARDEN, VK_T);
  const newBar = await openBar("the bar for the unvisited page");
  ps("postchars", newBar.hwnd, UNVISITED);
  await answered(UNVISITED).catch(() => undefined);
  ps("postkey", newBar.hwnd, "enter");
  await closed(newBar.hwnd);
  const visited = await waitFor("the newly typed page", 15_000, () => targets().find((tab) => tab.url === UNVISITED));
  // Once the page has loaded, close it so its next appearance comes from history.
  await waitFor("the unvisited page to load", 15_000, () => fresh().includes('title: "Unvisited start page", loading: false'));
  devToolsHttp(profile, `/json/close/${visited.id}`);
  await waitFor("the newly typed tab to close", 5_000, () => !targets().some((tab) => tab.id === visited.id));

  since();
  await ctrlKey(GARDEN, VK_T);
  const repeat = await openBar("the bar for the new tab's prefix");
  const prefix = "http://localh";
  ps("postchars", repeat.hwnd, prefix);
  await answered(prefix).catch(() => undefined);
  const inline = await waitFor("the new page's inline completion", 10_000, () => fresh().split(/\r?\n/).find(
    (line) => [UNVISITED, UNVISITED.slice(0, -1)].some((url) =>
      line.includes(`ui: bar field "${url}" selected ${prefix.length}..`),
    ),
  )).catch(() => undefined);
  record("address bar: a page first opened in a new tab completes inline", !!inline, inline ?? "no completion shown");
  if (inline) {
    ps("postkey", repeat.hwnd, "tab");
    await waitFor("Ask to receive only the prefix", 5_000, () =>
      fresh().includes('ui: composer Ask, bytes=' + prefix.length + ', attached=false'));
    since();
    ps("postkey", repeat.hwnd, "tab");
    await answered(prefix);
    record("composer: Tab drops the suggested suffix and preserves the typed address",
      fresh().includes('ui: asked Chrome for "' + prefix + '"'), prefix);
  }
  await escapeBar(repeat.hwnd, log);
  await closed(repeat.hwnd);

  // `>`, "toggle sid", Enter: the sidebar hides.
  since();
  await ctrlKey(GARDEN, VK_T);
  const toggle = await openBar("the bar for the sidebar command");
  ps("postchars", toggle.hwnd, ">toggle sid");
  await waitFor("the sidebar command", 5_000, () => fresh().match(/ui: bar commands: Hide sidebar\r?\n/)).catch(() => null);
  ps("postkey", toggle.hwnd, "enter");
  const hidden = await waitFor("the sidebar to hide", 5_000, () => fresh().includes("ui: sidebar hidden")).catch(() => false);
  record("address bar: Enter on Hide sidebar hides it", hidden === true, hidden ? "hidden" : "still shown");

  for (const [shortcut, key, input, expected] of [
    ["Ctrl+L", VK_L, `${HOST}/new-address`, `http://${HOST}/new-address`],
    ["Ctrl+K", VK_K, `${HOST}/gar`, GARDEN],
  ] as const) {
    const before = targets();
    const active = shortcut === "Ctrl+L" ? GARDEN : `http://${HOST}/new-address`;
    since();
    await ctrlKey(active, key);
    const bar = await openBar(shortcut);
    ps("postchars", bar.hwnd, input);
    await answered(input);
    altEnter(bar.hwnd);
    const tab = await waitFor("another tab", 8000, () =>
      targets().find(t => t.url === expected && !before.some(old => old.id === t.id)),
    ).catch(() => undefined);
    record(`address bar: Alt+Enter from ${shortcut} opens a new tab`,
      !!tab && before.every(old => targets().some(t => t.id === old.id && t.url === old.url)), expected);
    await closed(bar.hwnd);
  }

  since();
  await ctrlKey(GARDEN, VK_T);
  const calculator = await openBar("the calculator");
  ps("postchars", calculator.hwnd, "7*6");
  const answer = await waitFor("the calculator answer card", 12000, () =>
    fresh().includes("ui: bar answer card 7*6 = 42"),
  ).catch(() => false);
  const shot = join(profile, "..", "address-bar-answer.png");
  ps("print", main.hwnd, shot);
  record("address bar: Chromium's calculator answer appears in a card", servedAnswer && answer === true, shot);
  await escapeBar(calculator.hwnd, log);
  await closed(calculator.hwnd);

  const compose = async (text: string, page = GARDEN) => {
    since();
    await ctrlKey(page, VK_T);
    const bar = await openBar(`the composer for ${text}`);
    ps("postchars", bar.hwnd, text);
    return bar;
  };

  const siteSearch = await compose("yt lofi");
  const youtube = await waitFor("the local YouTube search", 5_000, () =>
    fresh().includes('ui: composer local Search "lofi" Search YouTube'),
  ).catch(() => false);
  record("composer: yt lofi puts YouTube search first", youtube === true, "Search YouTube · lofi");
  await escapeBar(siteSearch.hwnd, log);
  await closed(siteSearch.hwnd);

  const bang = await compose("lofi !yt");
  const bangSearch = await waitFor("the trailing YouTube bang", 5_000, () =>
    fresh().includes('ui: composer local Search "lofi" Search YouTube'),
  ).catch(() => false);
  record("composer: a trailing !yt resolves to YouTube search", bangSearch === true, "lofi !yt");
  await escapeBar(bang.hwnd, log);
  await closed(bang.hwnd);

  const question = await compose("what is a tab group");
  const query = "what is a tab group";
  await waitFor("a question to stay in Browser", 5_000, () =>
    fresh().includes('ui: composer local Search "' + query + '"'));
  ps("postkey", question.hwnd, "tab");
  await waitFor("Tab to preserve the question without attaching this page", 5_000, () =>
    fresh().includes('ui: composer Ask, bytes=' + query.length + ', attached=false'));
  since();
  ps("postchars", question.hwnd, "?");
  await waitFor("editing in Ask", 5_000, () =>
    fresh().includes('ui: composer Ask, bytes=' + (query.length + 1) + ', attached=false'));
  await sleep(150);
  record("composer: Ask keeps edits out of browser suggestions", !fresh().includes("ui: asked Chrome"), fresh());
  ps("postkey", question.hwnd, "tab");
  await answered(query + "?");
  record("composer: Tab returns the edited question to Browser", fresh().includes('ui: asked Chrome for "' + query + '?"'), fresh());
  await escapeBar(question.hwnd, log);
  await closed(question.hwnd);

  const fixtures = ["example.com/garden-notes", "example.com/other-page", "unrelated.example/"].map((address) =>
    `http://${address.replace("/", `:${server.port}/`)}`,
  );
  const fixtureTabs: Target[] = [];
  for (const url of fixtures) {
    devToolsHttp(profile, `/json/new?${encodeURIComponent(url)}`, "PUT");
    fixtureTabs.push(await waitFor(`the tab at ${url}`, 10_000, () => targets().find((tab) => tab.url === url)));
  }
  const lastTarget = fixtureTabs[2];
  const close = await compose("close tabs from example.com", lastTarget.url);
  const count = await waitFor("the close count", 5_000, () =>
    fresh().includes('ui: composer local Command "Close 2 tabs from example.com" Press Enter to close'),
  );
  const beforeClose = targets();
  ps("postkey", close.hwnd, "enter");
  const remaining = await waitFor("only the two matching tabs to close", 10_000, () => {
    const tabs = targets();
    return tabs.length === beforeClose.length - 2 &&
      beforeClose.every(({ id }) => tabs.some((tab) => tab.id === id) === !fixtureTabs.slice(0, 2).some((tab) => tab.id === id));
  }).catch(() => false);
  record("composer: close tabs from example.com previews and closes exactly two tabs", count && remaining === true,
    targets().map((tab) => tab.url).join(", "));
  await closed(close.hwnd);

  // Chrome keeps DevTools running after the last window closes. Ask it to
  // quit so it flushes history and releases its exclusive database lock.
  const { webSocketDebuggerUrl } = JSON.parse(devToolsHttp(profile, "/json/version")) as { webSocketDebuggerUrl: string };
  const devtools = new WebSocket(webSocketDebuggerUrl);
  try {
    await waitFor("the browser DevTools connection", 5_000, () => devtools.readyState === WebSocket.OPEN);
    devtools.send(JSON.stringify({ id: 1, method: "Browser.close" }));
    await waitFor("the browser to close", 15_000, () => browser.exitCode !== null);
  } finally {
    devtools.close();
  }
} catch (error) {
  record("address bar", false, String(error instanceof Error ? error.message : error));
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  server.stop(true);
}
foreground();
try {
  // Chrome holds the history database exclusively while its profile is open.
  const history = new Database(join(profile, "Default", "History"), { readonly: true });
  try {
    const row = history.query("SELECT typed_count FROM urls WHERE url = ?").get(UNVISITED) as { typed_count: number } | null;
    record("address bar: opening a new tab records a typed visit", row?.typed_count === 1, `typed_count ${row?.typed_count ?? "missing"}`);
  } finally {
    history.close();
  }
} catch (error) {
  record("address bar: opening a new tab records a typed visit", false, String(error));
}
process.exit(finish());
