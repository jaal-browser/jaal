// `bun engine/scripts/check-onboarding.ts`: jaal's setup window on a first
// run. The setup flow is option A in docs/plan.md.
//
// A fresh profile shows the setup window and no browser window. Each step
// moves on by posted keys and clicks; the import runs with progress; the
// password file a browser exports turns up in a watched Downloads folder, is
// imported and goes to the Recycle Bin; the look applies to the first space;
// finishing opens the browser window with the imported spaces. A second
// start opens the browser directly.
//
// Chrome and Arc live under JAAL_IMPORT_ROOTS, so setup exercises the real
// import without reading the laptop's browser profiles. A second run brings
// a Zen profile's spaces and its two saved logins (made with the installed
// Zen or Firefox's own nss3.dll), which come over without the CSV step.
//
// Needs a built engine and the UI library (JAAL_ENGINE_OUT for a mirror). It
// never moves the pointer, takes the foreground or makes a sound: the window
// opens behind the others, clicks and keys are posted, and the UI plays
// nothing under --jaal-background.

import { Database } from "bun:sqlite";
import { existsSync, mkdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { nssDir, writeFirefoxLogins, writeZenSession, zenToday } from "./import-fixtures";
import {
  EXE,
  SKIP_SETUP,
  children,
  devToolsFlag,
  devToolsHttp,
  sharedOverlayRequested,
  sharedRegion,
  finish,
  freshDir,
  height,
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
  escapeBar,
} from "./accept";

const profile = profileDir("engine-onboarding", "check");
const root = join(profile, "..");
const log = join(root, "check-ui.log");
const shots = join(root, "shots");
const downloads = join(root, "Downloads");
const fixtures = freshDir(join(root, "import-roots"));
const layoutFile = join(profile, "Default", "jaal-sidebar.json");
const bookmarkUrl = "https://orchard.example/ledger";
const historyUrl = "https://aviary.example/census";
rmSync(shots, { recursive: true, force: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(shots, { recursive: true });
mkdirSync(downloads, { recursive: true });
mkdirSync(join(fixtures, "Local"), { recursive: true });
mkdirSync(join(fixtures, "Roaming"), { recursive: true });

function writeJson(path: string, value: unknown) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, JSON.stringify(value));
}

const now = Date.now();
const chromiumTime = String(BigInt(now) * 1000n + 11_644_473_600_000_000n);
const chrome = join(fixtures, "Local", "Google", "Chrome", "User Data");
const arc = join(fixtures, "Local", "Packages", "TheBrowserCompany.Arc_ttt1ap7aakyb4", "LocalCache", "Local", "Arc");
const arcData = join(arc, "User Data");
writeFileSync(join(fixtures, "UserChoice.txt"), "ChromeHTML");
writeJson(join(chrome, "Local State"), { profile: { last_used: "Default", info_cache: {
  Default: { name: "Personal", active_time: now / 1000 },
  "Profile 1": { name: "Work", active_time: now / 1000 - 60 },
} } });
writeJson(join(arcData, "Local State"), { profile: { last_used: "Default", info_cache: {
  Default: { name: "Arc", active_time: now / 1000 - 60 },
} } });

function chromiumProfile(dir: string, title: string, bookmark: string, history?: [string, string]) {
  writeJson(join(dir, "Bookmarks"), { roots: { bookmark_bar: { type: "folder", children: [
    { type: "url", name: title, url: bookmark, date_added: chromiumTime },
  ] } } });
  writeJson(join(dir, "Preferences"), { default_search_provider_data: { template_url_data: {
    short_name: "Google", keyword: "google.com", url: "https://www.google.com/search?q={searchTerms}",
  } } });
  const path = join(dir, "History");
  const db = new Database(path, { create: true });
  db.run("CREATE TABLE urls (url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER)");
  if (history) db.run("INSERT INTO urls VALUES (?, ?, 5, 3, ?, 0)", [...history, chromiumTime]);
  db.close();
  utimesSync(path, new Date(now - 120_000), new Date(now - 120_000));
}

chromiumProfile(join(chrome, "Default"), "Orchard ledger", bookmarkUrl, [historyUrl, "Aviary census"]);
chromiumProfile(join(chrome, "Profile 1"), "Work calendar", "https://work.example/calendar");
chromiumProfile(join(arcData, "Default"), "Arc notes", "https://arc-notes.example/", ["https://studio.example/visits", "Studio visits"]);
const logins = new Database(join(chrome, "Default", "Login Data"), { create: true });
logins.run("CREATE TABLE logins (password_value BLOB, blacklisted_by_user INTEGER)");
logins.run("INSERT INTO logins VALUES (?, 0)", [Buffer.from("v20fixture")]);
logins.close();

const spaceNames = ["Studio", "Side projects", "Reading", "Home"];
writeJson(join(arc, "StorableSidebar.json"), { sidebar: { containers: [{ global: {} }, {
  spaces: spaceNames.flatMap((title, i) => [`s${i}`, {
    id: `s${i}`, title, profile: { default: {} }, containerIDs: ["pinned", `p${i}`],
    ...(i === 0 ? { customInfo: { iconType: { emoji_v2: "🎨" } } } : {}),
  }]),
  items: [
    "p0", { id: "p0", childrenIds: ["pin"], data: { itemContainer: {} } },
    "pin", { id: "pin", parentID: "p0", childrenIds: [], data: { tab: {
      savedURL: "https://studio.example/pinned", savedTitle: "Studio board",
    } } },
  ],
}] } });

function start(debug = false, runProfile = profile, importRoots = fixtures) {
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${runProfile}`, ...(debug ? [devToolsFlag(runProfile)] : []), ...inBackground().filter((flag) => flag !== SKIP_SETUP)], {
    env: {
      ...process.env,
      JAAL_UI_LOG: log,
      JAAL_UI_URL: "about:blank",
      JAAL_UI_DOWNLOADS: downloads,
      JAAL_UI_SETUP_SHUFFLE: "0",
      // The design's screenshots are light; the look step then picks dark.
      JAAL_UI_THEME: "light",
      JAAL_IMPORT_ROOTS: importRoots,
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

async function openCommandBar() {
  const target = await waitFor("a browser page", 15_000, () => {
    const targets = devToolsHttp(profile, "/json");
    if (!targets) return;
    return (JSON.parse(targets) as { type: string; webSocketDebuggerUrl: string }[])
      .find((tab) => tab.type === "page");
  });
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise<void>((resolve, reject) => {
    socket.onopen = () => resolve();
    socket.onerror = () => reject(new Error("could not connect to the first-run tab"));
  });
  try {
    let id = 0;
    const send = (method: string, params: object) => new Promise<void>((resolve, reject) => {
      id++;
      const timeout = setTimeout(() => reject(new Error(`no reply to ${method}`)), 5_000);
      socket.onmessage = (message) => {
        const reply = JSON.parse(String(message.data));
        if (reply.id === id) {
          clearTimeout(timeout);
          if (reply.error) reject(new Error(reply.error.message));
          else resolve();
        }
      };
      socket.send(JSON.stringify({ id, method, params }));
    });
    await send("Emulation.setFocusEmulationEnabled", { enabled: true });
    for (const type of ["rawKeyDown", "keyUp"]) {
      await send("Input.dispatchKeyEvent", { type, windowsVirtualKeyCode: 0x4b, nativeVirtualKeyCode: 0x4b, modifiers: 2 });
    }
  } finally {
    socket.close();
  }
}

let run = start(true);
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
  const scanned = await waitLog("the fixture sources", "ui: setup found 2 browser sources", 20_000);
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
    scanned === true && coming === true && imported === true && !!done && done.slice(1).join(",") === "3,2,4",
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
  // The controls are centered in the panel. Shorter Windows work areas
  // shrink the setup window, shifting both rows by half the height change.
  const lookOffset = (height(setup.rect) / scale - 680) / 2;
  click(260, 286 + lookOffset); // Dark
  await sleep(400);
  click(340, 427 + lookOffset); // Moss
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
  for (let index = 0; index < 3; index++) {
    key("down");
    await sleep(150);
  }
  key("enter");
  const pickedDuckDuckGo = await waitLog("DuckDuckGo by keyboard", "ui: setup search engine ddg", 3_000);
  record("onboarding: DuckDuckGo can be selected", pickedDuckDuckGo === true, "");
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
  const studio = layout?.spaces?.find((space: { name: string }) => space.name === "Studio");
  const first = layout?.spaces?.[0]?.look;
  const hue = first ? first.colors[0][0] * 360 : -1;
  record(
    "onboarding: the look applies to the first space",
    !!first && Math.abs(hue - 135) < 2 && first.mode === "dark",
    first ? `first space hue ${hue.toFixed(0)}, mode ${first.mode}` : "no sidebar file",
  );
  record(
    "onboarding: Arc's spaces and Chrome's second profile become jaal spaces",
    ["Work", ...spaceNames].every((name) => names.includes(name)) &&
      studio?.icon === "emoji:🎨" && studio.pinned?.[0]?.url === "https://studio.example/pinned",
    names.join(", "),
  );
  record(
    "onboarding: setup is marked done in the profile",
    existsSync(join(profile, "Default", "jaal-setup-done")),
    "",
  );
  if (main) {
    const scale = Number((await waitFor("the browser's scale", 10_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
    const shared = sharedOverlayRequested();
    const commandBar = () => shared ? sharedRegion(main.hwnd, log, "command-bar")
      : children(main.hwnd).find((child) =>
        child.visible && child.className === "Zed::Window" && Math.abs(child.rect.right - child.rect.left - barWindowWidth(log, scale)) < 4,
      );
    for (const [text, kind, url] of [["orchard", "bookmark", bookmarkUrl], ["aviary", "history", historyUrl]]) {
      await openCommandBar();
      const bar = await waitFor("the command bar", 5_000, commandBar);
      ps("postchars", bar.hwnd, text);
      const suggestion = await waitFor(`the ${kind} suggestion`, 15_000, () =>
        readLog(log).split(/\r?\n/).find((line) => line.includes(`ui: suggestions for "${text}"`) && line.includes(`${kind} ${url}`)),
      ).catch(() => undefined);
      record(`onboarding: the browser suggests the imported ${kind}`, !!suggestion, suggestion ?? `missing ${url}`);
      ps("print", main.hwnd, join(shots, `A10-${kind}.png`));
      await escapeBar(bar.hwnd, log);
      await waitFor("the command bar to close", 5_000, () => shared
        ? !commandBar()
        : !children(main.hwnd).some((child) => child.hwnd === bar.hwnd && child.visible));
    }
    await openCommandBar();
    const searchBar = await waitFor("the command bar for search", 5_000, commandBar);
    const query = "jaal onboarding search verification";
    ps("postchars", searchBar.hwnd, query);
    const suggestion = await waitLog("DuckDuckGo suggestions", /suggestions for "jaal onboarding search verification"[^\n]*https:\/\/duckduckgo\.com\//, 10_000);
    ps("postkey", searchBar.hwnd, "enter");
    const destination = await waitFor("the DuckDuckGo search URL", 15_000, () => {
      const destinations = readLog(log).matchAll(/url: "(https:\/\/duckduckgo\.com\/[^"]*)"/g);
      return [...destinations].map(([, url]) => new URL(url)).find((url) => url.searchParams.get("q") === query);
    }).catch(() => undefined);
    record(
      "onboarding: the chosen default sends typed searches to DuckDuckGo",
      logHas("ui: setup set default search engine ddg") && suggestion === true && !!destination,
      `engine applied: ${logHas("ui: setup set default search engine ddg")}, suggested: ${suggestion}, opened: ${destination?.href ?? "none"}`,
    );
    ps("close", main.hwnd);
    await waitFor("the first browser to close", 15_000, () => run.browser.exitCode !== null).catch(() => false);
  }
} catch (error) {
  record("onboarding", false, String(error instanceof Error ? error.message : error));
} finally {
  if (run.browser.exitCode === null) stopTree(run.browser.pid);
  await run.browser.exited;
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
    `browser ${main?.hwnd ?? "none"}, exit code ${run.browser.exitCode ?? "still running"}`,
  );
} catch (error) {
  record("onboarding: second start", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(run.browser.pid);
  await run.browser.exited;
}
run.foreground();

// A fresh Zen user brings the sidebar over through the regular setup.
const zenTarget = profileDir("engine-onboarding", "zen-check");
const zenRoots = freshDir(join(root, "zen-import-roots"));
const roaming = join(zenRoots, "Roaming");
const session = writeZenSession(roaming);
writeFileSync(join(roaming, "zen", "profiles.ini"),
  "[Profile0]\nName=Default (release)\nIsRelative=1\nPath=Profiles/zen1.Default (release)\nDefault=1\n");
const places = new Database(join(dirname(session), "places.sqlite"), { create: true });
places.run("CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, hidden INTEGER, typed INTEGER)");
places.run("CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, place_id INTEGER, visit_date INTEGER, visit_type INTEGER)");
places.run("CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, position INTEGER, title TEXT, dateAdded INTEGER, guid TEXT)");
places.close();
writeFirefoxLogins(dirname(session), nssDir(), [
  { origin: "https://mail.zen.example", username: "maya", password: "zen-onboarding-1" },
  { origin: "https://notes.zen.example", username: "maya@lokha.app", password: "zen-onboarding-2" },
]);
run = start(false, zenTarget, zenRoots);
try {
  const setup = await waitFor("Zen setup's window", 40_000, () => setupWindow(run.browser.pid));
  await waitFor("the Zen source", 20_000, () => logHas("ui: setup found 1 browser sources"));
  const enter = () => ps("postkey", setup.hwnd, "enter");
  const advance = async (screen: string) => {
    enter();
    await waitFor(screen, 10_000, () => logHas(`ui: setup screen ${screen}`));
  };
  await advance("Import");
  await advance("Coming");
  const zenDone = await waitFor("two Zen spaces and two passwords in setup's results", 20_000, () =>
    logHas("ui: setup import done: 0 bookmarks, 0 history, 2 spaces, 2 passwords"),
  ).catch(() => false);
  await sleep(600);
  ps("print", setup.hwnd, join(shots, "A4-zen.png"));
  record(
    "onboarding: Zen's two saved passwords come straight over, shown as 2 passwords from Zen",
    zenDone === true,
    readLog(log).match(/ui: setup import done: .*/)?.[0] ?? "no import line",
  );
  await advance("Look");
  record(
    "onboarding: a browser whose passwords came over directly skips the CSV step",
    !logHas("ui: setup screen Passwords"),
    logHas("ui: setup screen Passwords") ? "the password step showed" : "Coming went straight to Look",
  );
  await advance("Search");
  await advance("Default");
  enter();
  await waitFor("Windows Settings action", 10_000, () => logHas("ui: setup would open ms-settings:defaultapps"));
  await advance("Tour");
  for (const tip of [2, 3, 4]) {
    enter();
    await waitFor(`tip ${tip}`, 5_000, () => logHas(`ui: setup tip ${tip}`));
  }
  enter();
  const main = await waitFor("the browser with the imported Zen sidebar", 30_000, () => browserWindow(run.browser.pid));
  const zenLayoutFile = join(zenTarget, "Default", "jaal-sidebar.json");
  const layout = await waitFor("Zen's Today tab in the persisted layout", 10_000, () => {
    if (!existsSync(zenLayoutFile)) return;
    type Item = { title: string; url: string };
    type Layout = {
      spaces: { id: string; name: string; icon: string; pinned: Item[] }[];
      tabs: { kind: string; id: string }[];
      favorites: Item[];
    };
    const layout: Layout = JSON.parse(readFileSync(zenLayoutFile, "utf8"));
    const personal = layout.spaces.find((space) => space.name === "Zen Personal");
    if (personal && layout.tabs.some((place) => place.kind === "today" && place.id === personal.id)) return layout;
  });
  const research = layout.spaces.find((space) => space.name === "Zen Research");
  record("onboarding: Zen's space, renamed pin and Essential are saved in the sidebar",
    research?.icon === "emoji:🔬" &&
      research.pinned.length === 1 &&
      research.pinned[0].title === "Renamed pin" &&
      research.pinned[0].url === "https://zen-pin.example/" &&
      layout.favorites.some((item) => item.title === "Inbox" && item.url === "https://essential.example/"),
    JSON.stringify({ research, favorites: layout.favorites }));
  const openTab = readLog(log).split(/\r?\n/).find((line) =>
    line.includes("TabInserted(") && line.includes(zenToday) && line.includes("Reading today"));
  record("onboarding: Zen's open page starts in the background",
    !!openTab?.includes("active: false") && !!openTab?.includes("loading: false"), openTab ?? "no tab inserted");
  ps("print", main.hwnd, join(shots, "A10-zen.png"));
  ps("close", main.hwnd);
  await waitFor("the Zen browser to close", 15_000, () => run.browser.exitCode !== null).catch(() => false);
} catch (error) {
  record("onboarding: Zen sidebar", false, String(error instanceof Error ? error.message : error));
} finally {
  if (run.browser.exitCode === null) stopTree(run.browser.pid);
  await run.browser.exited;
}
run.foreground();
{
  // Read after the browser closed, so the password store is written out.
  const copy = join(root, "zen-login-data-copy");
  let saved: string[] = [];
  if (existsSync(join(zenTarget, "Default", "Login Data"))) {
    writeFileSync(copy, readFileSync(join(zenTarget, "Default", "Login Data")));
    const db = new Database(copy, { readonly: true });
    saved = db.query<{ origin_url: string; username_value: string }, []>("SELECT origin_url, username_value FROM logins ORDER BY origin_url").all().map((r) => `${r.origin_url} ${r.username_value}`);
    db.close();
  }
  record(
    "onboarding: Zen's passwords are in jaal's password store",
    JSON.stringify(saved) === JSON.stringify(["https://mail.zen.example/ maya", "https://notes.zen.example/ maya@lokha.app"]),
    saved.join(", ") || "no logins",
  );
}
console.log(`screenshots in ${shots}`);
process.exit(finish());
