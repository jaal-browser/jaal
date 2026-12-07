// `bun engine/scripts/check-import.ts`: jaal imports from other browsers
// (ABI 1.12's import_scan, import_start, import_passwords_csv).
//
// It never reads the developer's own browsers. It builds fake ones under
// the check's artifact directory, laid out like AppData, and points jaal there with
// JAAL_IMPORT_ROOTS:
// - Chrome with two profiles: Local State, Bookmarks, a History made with
//   bun:sqlite, Secure Preferences naming Kagi, and a Login
//   Data whose passwords are app-bound ("v20"). Its Default profile has no
//   History, and the check holds its Bookmarks file shut, as a running
//   browser can, so those two imports fail with "missing" and "locked".
// - Edge, with one bookmark and one page.
// - Brave, with 450 bookmarks and 1,500 pages, to see progress move in steps.
// - The other Chromium-based sources, with one bookmark and one page each.
// - Arc, with one bookmark and a StorableSidebar.json.
// - Firefox and Zen, whose places.sqlite Chromium's own FirefoxImporter reads.
//   Zen also has two saved logins (logins.json and key4.db made with the
//   installed Zen or Firefox's own nss3.dll), and a second profile whose
//   login is locked with a Primary Password.
// - Two password CSVs, the second clashing with the first.
// The UI's test hook (JAAL_UI_IMPORT, crates/jaal-ui/src/import_hook.rs)
// scans, imports each one (Chrome and Firefox twice, to see nothing doubles),
// asks the address bar about what came over, and quits, so the profile's
// files are written out. The check then reads them: the bookmarks under
// their "Imported from" folders, the history rows and where each visit came
// from, the default search engine and the saved logins. Last, the fixtures
// must be byte for byte what they were: reading a browser never writes to it.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground.

import { Database } from "bun:sqlite";
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, join, relative } from "node:path";
import {
  mockImportStore,
  nssDir,
  storeExtension,
  writeFirefoxLogins,
  writeStoreExtensions,
  writeZenSession,
  zenProfile,
  zenSecondSpace,
  zenSpace,
  zenToday,
} from "./import-fixtures";
import {
  EXE,
  SKIP_SETUP,
  finish,
  freshDir,
  inBackground,
  profileDir,
  readLog,
  record,
  sleep,
  stopTree,
  waitFor,
  watchForeground,
} from "./accept";

const profile = profileDir("engine-import", "check");
const fixtures = freshDir(join(profile, "..", "import-fixtures"));
const roots = join(fixtures, "roots");
const local = join(roots, "Local");
const roaming = join(roots, "Roaming");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });

// Times: every browser's files are a day old and Arc was active a minute
// ago, so Arc is the browser used last while Chrome is the default.
const now = Date.now();
const dayAgo = new Date(now - 86_400_000);
const aged: string[] = [];
/// Microseconds since 1601, as Chromium stores times.
const chromiumTime = (ms: number) => String(BigInt(ms) * 1000n + 11_644_473_600_000_000n);

function write(path: string, text: string) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
}

// Chromium browsers ---------------------------------------------------------

type Node = { type: string; name: string; url?: string; children?: Node[]; date_added: string };
const folder = (name: string, children: Node[]): Node => ({ type: "folder", name, children, date_added: chromiumTime(now - 3_600_000) });
const url = (name: string, href: string): Node => ({ type: "url", name, url: href, date_added: chromiumTime(now - 3_600_000) });

type Page = [href: string, title: string, visits: number, typed: number, hidden?: number];
type ChromiumProfile = { name: string; email?: string; avatar?: number; active: number; bar?: Node[]; other?: Node[]; pages?: Page[] };

/// A Chromium browser's User Data folder with these profiles.
function chromium(dataDir: string, lastUsed: string, profiles: Record<string, ChromiumProfile>) {
  const infoCache = Object.fromEntries(
    Object.entries(profiles).map(([dir, p]) => [
      dir,
      {
        name: p.name,
        active_time: p.active / 1000,
        ...(p.email ? { user_name: p.email } : {}),
        ...(p.avatar ? { avatar_icon: `chrome://theme/IDR_PROFILE_AVATAR_${p.avatar}` } : {}),
      },
    ]),
  );
  write(join(dataDir, "Local State"), JSON.stringify({ profile: { last_used: lastUsed, info_cache: infoCache } }));
  for (const [dir, p] of Object.entries(profiles)) {
    const path = join(dataDir, dir);
    mkdirSync(path, { recursive: true });
    if (p.bar || p.other) {
      write(
        join(path, "Bookmarks"),
        JSON.stringify({
          checksum: "",
          roots: { bookmark_bar: folder("Bookmarks bar", p.bar ?? []), other: folder("Other bookmarks", p.other ?? []), synced: folder("Mobile bookmarks", []) },
          version: 1,
        }),
      );
    }
    if (p.pages) {
      const history = new Database(join(path, "History"), { create: true });
      history.run(`CREATE TABLE urls(id INTEGER PRIMARY KEY AUTOINCREMENT, url LONGVARCHAR, title LONGVARCHAR,
        visit_count INTEGER DEFAULT 0 NOT NULL, typed_count INTEGER DEFAULT 0 NOT NULL,
        last_visit_time INTEGER NOT NULL, hidden INTEGER DEFAULT 0 NOT NULL)`);
      history.run("CREATE TABLE visits(id INTEGER PRIMARY KEY, url INTEGER NOT NULL, visit_time INTEGER NOT NULL)");
      const add = history.prepare("INSERT INTO urls(url, title, visit_count, typed_count, last_visit_time, hidden) VALUES (?, ?, ?, ?, ?, ?)");
      history.transaction(() => {
        p.pages!.forEach(([href, title, visits, typed, hidden], i) =>
          add.run(href, title, visits, typed, chromiumTime(now - 600_000 - i * 1000), hidden ?? 0),
        );
      })();
      history.close();
      aged.push(join(path, "History"));
    }
  }
}

const chrome = join(local, "Google", "Chrome", "User Data");
write(join(roots, "UserChoice.txt"), "ChromeHTML\n");
chromium(chrome, "Profile 1", {
  Default: { name: "Personal", avatar: 26, active: now - 7 * 86_400_000, bar: [url("Kettle", "https://kettle.example/"), url("Teapot", "https://teapot.example/")] },
  "Profile 1": {
    name: "Work",
    email: "work@example.com",
    active: dayAgo.getTime(),
    bar: [url("Garden notes", "https://garden.example/notes"), folder("Recipes", [url("Tomato soup", "https://soup.example/tomato")])],
    other: [url("Seed catalog", "https://seeds.example/"), url("Not a page", "javascript:alert(1)")],
    pages: [
      ["https://compost.example/guide", "Compost guide", 5, 2],
      ["https://mulch.example/", "Mulch basics", 1, 0],
      ["chrome://settings/", "Settings", 3, 0],
      ["https://hidden.example/frame", "Hidden frame", 1, 0, 1],
    ],
  },
});
const work = join(chrome, "Profile 1");
write(
  join(work, "Secure Preferences"),
  JSON.stringify({
    default_search_provider_data: {
      template_url_data: {
        short_name: "Kagi",
        keyword: "kagi.com",
        url: "https://kagi.com/search?q={searchTerms}",
        suggestions_url: "",
        favicon_url: "https://kagi.com/favicon.ico",
        id: "7",
        prepopulate_id: 0,
        synced_guid: "f00d",
      },
    },
  }),
);
{
  const logins = new Database(join(work, "Login Data"), { create: true });
  logins.run(`CREATE TABLE logins(origin_url VARCHAR NOT NULL, username_value VARCHAR, password_value BLOB,
    blacklisted_by_user INTEGER NOT NULL DEFAULT 0)`);
  const login = logins.prepare("INSERT INTO logins VALUES (?, ?, ?, ?)");
  login.run("https://mail.example/", "ada", Buffer.from("v20fixture-one"), 0);
  login.run("https://news.example/", "ada", Buffer.from("v20fixture-two"), 0);
  login.run("https://notes.example/", "ada", Buffer.from("v10fixture"), 0);
  login.run("https://blocked.example/", "", Buffer.from("v20fixture-blocked"), 1);
  logins.close();
  aged.push(join(work, "Login Data"));
}

chromium(join(local, "Microsoft", "Edge", "User Data"), "Default", {
  Default: { name: "Edge", active: dayAgo.getTime(), bar: [url("Edge news", "https://edgenews.example/")], pages: [["https://edge-history.example/", "Lighthouse maps", 2, 1]] },
});

const BRAVE_BOOKMARKS = 450;
const BRAVE_PAGES = 1500;
chromium(join(local, "BraveSoftware", "Brave-Browser", "User Data"), "Default", {
  Default: {
    name: "Brave",
    active: dayAgo.getTime(),
    bar: [folder("Many", Array.from({ length: BRAVE_BOOKMARKS }, (_, i) => url(`Saved ${i}`, `https://brave.example/saved/${i}`)))],
    pages: Array.from({ length: BRAVE_PAGES }, (_, i): Page => [`https://brave.example/page/${i}`, `Brave page ${i}`, 1, 0]),
  },
});

const otherChromium = [
  ["chrome_beta", "Chrome Beta", join(local, "Google", "Chrome Beta", "User Data"), "Default"],
  ["chrome_dev", "Chrome Dev", join(local, "Google", "Chrome Dev", "User Data"), "Default"],
  ["chrome_canary", "Chrome Canary", join(local, "Google", "Chrome SxS", "User Data"), "Default"],
  ["chromium", "Chromium", join(local, "Chromium", "User Data"), "Default"],
  ["vivaldi", "Vivaldi", join(local, "Vivaldi", "User Data"), "Default"],
  ["opera", "Opera", join(roaming, "Opera Software", "Opera Stable"), "."],
  ["opera_gx", "Opera GX", join(roaming, "Opera Software", "Opera GX Stable"), "."],
  ["helium", "Helium", join(local, "imput", "Helium", "User Data"), "Default"],
  ["dia", "Dia", join(local, "Packages", "TheBrowserCompany.Dia_fixture", "LocalCache", "Local", "Dia", "User Data"), "Default"],
] as const;
const otherBookmark = (id: string) => `https://saved.example/${id}`;
const otherHistory = (id: string) => `https://visited.example/${id}`;
for (const [id, name, path, dir] of otherChromium) {
  chromium(path, dir, {
    [dir]: { name, active: dayAgo.getTime(), bar: [url(`${name} bookmark`, otherBookmark(id))], pages: [[otherHistory(id), `${name} visit`, 2, 1]] },
  });
  if (dir === ".") rmSync(join(path, "Local State"));
}

// Arc ---------------------------------------------------------------------

const arc = join(local, "Packages", "TheBrowserCompany.Arc_ttt1ap7aakyb4", "LocalCache", "Local", "Arc");
chromium(join(arc, "User Data"), "Default", { Default: { name: "Arc", active: now - 60_000, bar: [url("Arc docs", "https://arc.example/docs")] } });
const tab = (id: string, parent: string, savedURL: string, savedTitle: string, title: string | null = null) => [
  id,
  { id, title, parentID: parent, childrenIds: [], data: { tab: { savedURL, savedTitle } } },
];
const theme = {
  background: {
    single: {
      _0: {
        style: {
          color: {
            _0: {
              blendedSingleColor: {
                _0: {
                  color: { red: 1, green: 0.5333, blue: 0, alpha: 1 },
                  modifiers: { intensityFactor: 0.6, noiseFactor: 0.25, overlay: "sand" },
                },
              },
            },
          },
        },
      },
    },
  },
};
write(
  join(arc, "StorableSidebar.json"),
  JSON.stringify({
    sidebar: {
      containers: [
        { global: {} },
        {
          items: [
            ...tab("fav1", "top", "https://mail.example/", "Mail"),
            "top",
            { id: "top", childrenIds: ["fav1"], data: { itemContainer: {} } },
            "pin",
            { id: "pin", childrenIds: ["t1", "f1", "split", "js"], data: { itemContainer: {} } },
            ...tab("t1", "pin", "https://docs.example/", "Docs", "Team docs"),
            "f1",
            { id: "f1", title: "Reading", parentID: "pin", childrenIds: ["t2"], data: { list: {} } },
            ...tab("t2", "f1", "https://paper.example/", "Paper"),
            "split",
            { id: "split", title: null, parentID: "pin", childrenIds: ["t3", "t4"], data: { splitView: {} } },
            ...tab("t3", "split", "https://left.example/", "Left"),
            ...tab("t4", "split", "https://right.example/", "Right"),
            ...tab("js", "pin", "javascript:alert(1)", "Not a page"),
          ],
          spaces: [
            "s1",
            {
              id: "s1",
              title: "Garden",
              profile: { default: {} },
              containerIDs: ["unpinned", "unp", "pinned", "pin"],
              customInfo: { iconType: { emoji_v2: "🌱" }, windowTheme: theme },
            },
            "s2",
            { id: "s2", title: " ", profile: { custom: { _0: { directoryBasename: "Profile 1" } } }, containerIDs: ["pinned", "empty"] },
          ],
          topAppsContainerIDs: [{ default: {} }, "top"],
        },
      ],
    },
  }),
);

// Firefox and Zen -----------------------------------------------------------

type Mark = { title: string; href: string; in: "toolbar" | "menu" };
/// A Firefox-family data folder with one profile, whose places.sqlite has
/// the tables and columns Chromium's FirefoxImporter reads.
function firefoxLike(dataDir: string, dir: string, name: string, marks: Mark[], visits: [string, string][]) {
  write(join(dataDir, "profiles.ini"), `[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=${name}\nIsRelative=1\nPath=${dir}\nDefault=1\n`);
  write(join(dataDir, "installs.ini"), `[308046B0AF4A39CB]\nDefault=${dir}\nLocked=1\n`);
  const path = join(dataDir, ...dir.split("/"));
  mkdirSync(path, { recursive: true });
  const places = new Database(join(path, "places.sqlite"), { create: true });
  places.run(`CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR,
    visit_count INTEGER DEFAULT 0, hidden INTEGER DEFAULT 0 NOT NULL, typed INTEGER DEFAULT 0 NOT NULL, guid TEXT)`);
  places.run("CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, place_id INTEGER, visit_date INTEGER, visit_type INTEGER)");
  places.run(`CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER DEFAULT NULL, parent INTEGER,
    position INTEGER, title LONGVARCHAR, keyword_id INTEGER, dateAdded INTEGER, lastModified INTEGER, guid TEXT)`);
  places.run("CREATE TABLE moz_keywords(id INTEGER PRIMARY KEY, keyword TEXT, place_id INTEGER)");
  places.run("CREATE TABLE moz_anno_attributes(id INTEGER PRIMARY KEY, name TEXT)");
  places.run("CREATE TABLE moz_items_annos(id INTEGER PRIMARY KEY, item_id INTEGER, anno_attribute_id INTEGER)");
  const microseconds = (ms: number) => ms * 1000;
  const added = microseconds(now - 3_600_000);
  const bookmark = places.prepare("INSERT INTO moz_bookmarks VALUES (?, ?, ?, ?, ?, ?, NULL, ?, ?, ?)");
  bookmark.run(1, 2, null, 0, 0, "", added, added, "root________");
  bookmark.run(2, 2, null, 1, 0, "menu", added, added, "menu________");
  bookmark.run(3, 2, null, 1, 1, "toolbar", added, added, "toolbar_____");
  bookmark.run(5, 2, null, 1, 3, "unfiled", added, added, "unfiled_____");
  const place = places.prepare("INSERT INTO moz_places VALUES (?, ?, ?, ?, 0, 0, ?)");
  let id = 1;
  for (const [href, title] of visits) {
    place.run(id, href, title, 1, `p${id}`);
    places.prepare("INSERT INTO moz_historyvisits(place_id, visit_date, visit_type) VALUES (?, ?, 1)").run(id, microseconds(now - 300_000 * id));
    id++;
  }
  marks.forEach((mark, i) => {
    place.run(id, mark.href, mark.title, 0, `p${id}`);
    bookmark.run(10 + i, 1, id, mark.in === "toolbar" ? 3 : 2, i, mark.title, added, added, `b${i}`);
    id++;
  });
  places.close();
  aged.push(join(path, "places.sqlite"));
}

const FIREFOX_PROFILE = "Profiles/abc.default-release";
firefoxLike(
  join(roaming, "Mozilla", "Firefox"),
  FIREFOX_PROFILE,
  "default-release",
  [
    { title: "Bird feeders", href: "https://birds.example/", in: "toolbar" },
    { title: "Pond care", href: "https://pond.example/", in: "menu" },
  ],
  [
    ["https://owls.example/night", "Owl calls at night"],
    ["https://nests.example/", "Nest boxes"],
  ],
);
firefoxLike(
  join(roaming, "zen"),
  zenProfile,
  "Default (release)",
  [{ title: "Zen garden", href: "https://zengarden.example/", in: "toolbar" }],
  [["https://zen-history.example/", "Raked sand patterns"]],
);
// Zen's saved logins. The first is for the page the check opens afterwards,
// to see jaal fill it.
const NSS_DIR = nssDir();
const FILL_PORT = 9361;
const FILL_SITE = 9362;
const fillOrigin = `http://127.0.0.1:${FILL_SITE}`;
writeFirefoxLogins(join(roaming, "zen", ...zenProfile.split("/")), NSS_DIR, [
  { origin: fillOrigin, username: "ada@zen.example", password: "zen-fixture-1" },
  { origin: "https://accounts.zen.example", username: "bob", password: "zen-fixture-2" },
]);
const LOCKED_PROFILE = "Profiles/zen2.Locked";
appendFileSync(join(roaming, "zen", "profiles.ini"), `\n[Profile1]\nName=Locked\nIsRelative=1\nPath=${LOCKED_PROFILE}\n`);
writeFirefoxLogins(
  join(roaming, "zen", ...LOCKED_PROFILE.split("/")),
  NSS_DIR,
  [{ origin: "https://locked.zen.example", username: "carol", password: "zen-locked" }],
  "primary-fixture",
);
writeZenSession(roaming);
writeStoreExtensions(join(chrome, "Profile 1"));
const store = mockImportStore(join(profile, ".."));

// Password exports ---------------------------------------------------------

const passwords = join(fixtures, "Chrome Passwords.csv");
write(
  passwords,
  "name,url,username,password,note\n" +
    "garden,https://garden.example/login,ada,tulip-42,\n" +
    "seeds,https://seeds.example/,ada,sunflower-7,\n" +
    "pond,https://pond.example/,,koi-3,\n" +
    "broken,https://broken.example/,bob,,\n",
);
// The same garden login with another password, which must not replace the
// saved one.
const conflicting = join(fixtures, "Edge Passwords.csv");
write(conflicting, "name,url,username,password,note\ngarden,https://garden.example/login,ada,other-1,\n");

for (const file of aged) utimesSync(file, dayAgo, dayAgo);

/// Every fixture file with its size, time and hash, to compare after.
function snapshot(): string[] {
  const files: string[] = [];
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else {
        const hash = createHash("sha256").update(readFileSync(path)).digest("hex").slice(0, 16);
        files.push(`${relative(fixtures, path)} ${statSync(path).mtimeMs} ${hash}`);
      }
    }
  };
  walk(fixtures);
  return files.sort();
}
const before = snapshot();

// Holds Chrome's Default Bookmarks shut, as a running browser can hold its
// files: opened for reading, shared with no one.
const lockedFile = join(chrome, "Default", "Bookmarks");
const holder = Bun.spawn(
  [
    "powershell",
    "-NoProfile",
    "-Command",
    `$f = [IO.File]::Open('${lockedFile.replaceAll("'", "''")}', 'Open', 'Read', 'None'); Write-Output held; Start-Sleep -Seconds 600; $f.Close()`,
  ],
  { stdout: "pipe", stderr: "ignore" },
);
await waitFor("the file lock", 15_000, () => {
  try {
    readFileSync(lockedFile);
    return false;
  } catch {
    return true;
  }
});

// Run ---------------------------------------------------------------------

const chromeWork = { browser: "chrome", profile: "Profile 1", items: ["bookmarks", "history", "search_engine"] };
const firefoxStep = { browser: "firefox", profile: FIREFOX_PROFILE, items: ["bookmarks", "history"] };
const extensionStep = { browser: "chrome", profile: "Profile 1", items: ["extensions"] };
const steps = [
  chromeWork,
  chromeWork,
  { browser: "chrome", profile: "Default", items: ["bookmarks", "history"] },
  { browser: "edge", profile: "Default", items: ["bookmarks", "history"] },
  { browser: "brave", profile: "Default", items: ["bookmarks", "history"] },
  { browser: "arc", profile: "Default", items: ["bookmarks", "sidebar"] },
  firefoxStep,
  { browser: "zen", profile: zenProfile, items: ["bookmarks", "history", "passwords", "sidebar"] },
  // A Primary Password locks these: the engine refuses to bring them.
  { browser: "zen", profile: LOCKED_PROFILE, items: ["passwords"], expect: "Invalid" },
  firefoxStep,
  { passwords_csv: passwords },
  { passwords_csv: conflicting },
  ...otherChromium.map(([browser, , , profile]) => ({ browser, profile, items: ["bookmarks", "history"] })),
  extensionStep,
  extensionStep,
  { suggest: "compost" },
  { suggest: "tomato soup" },
  { suggest: "owl calls" },
  { suggest: "lighthouse maps" },
  { suggest: "raked sand" },
  { suggest: "zucchini" },
  { quit: true },
];

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, SKIP_SETUP, ...inBackground(), ...store.flags], {
  env: {
    ...process.env,
    JAAL_UI_URL: "about:blank",
    JAAL_UI_LOG: log,
    JAAL_IMPORT_ROOTS: roots,
    JAAL_UI_IMPORT: JSON.stringify(steps),
  },
  stdout: "ignore",
  stderr: "ignore",
});
const foreground = watchForeground(browser.pid, "import");

type ScannedProfile = {
  dir: string; name: string; email: string; avatar_index: number; last_used: boolean; bookmarks: number; history: number;
  passwords: string; problem: string; password_count: number; app_bound_password_count: number; nss_dir: string;
  webstore_extensions: unknown[]; has_sidebar: boolean; spaces: number;
};
type Scan = { default_browser: string; last_used_browser: string; browsers: { id: string; default: boolean; items: string[]; profiles: ScannedProfile[] }[] };
type ItemProgress = { item: string; state: string; done: number; total: number; skipped?: number; error?: string };
type Status = {
  state: string; browser: string; items: ItemProgress[]; search_engine?: string; extensions?: unknown[];
  sidebar?: unknown; error?: string; passwords?: { added: number; kept: number; errors: unknown[] };
};
type Suggestions = { text: string; matches: { kind: string; url: string }[] };
const lines = <T>(prefix: string): T[] =>
  [...readLog(log).matchAll(new RegExp(`^ui: import ${prefix}: (.*)$`, "gm"))].map((m) => JSON.parse(m[1]!));
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
const items = (s: Status | undefined) =>
  s?.items.map((i) => `${i.item} ${i.state} ${i.done}/${i.total}${i.skipped ? ` skipped ${i.skipped}` : ""}${i.error ? ` ${i.error}` : ""}`);

try {
  await waitFor("the import steps", 180_000, () => {
    if (readLog(log).includes("ui: import steps done")) return true;
    if (browser.exitCode !== null) throw new Error(`jaal exited during import with code ${browser.exitCode}`);
    return false;
  });
  const ended = await Promise.race([browser.exited.then(() => true), sleep(30_000).then(() => false)]);
  record("import: jaal quits after the steps", ended && browser.exitCode === 0, ended ? `exit code ${browser.exitCode}` : "still running after 30 s");
  const failures = [...readLog(log).matchAll(/^ui: import (refused|.* failed|step failed|steps unreadable).*$/gm)].map((m) => m[0]);
  record("import: every step ran", failures.length === 0, failures.join("; ") || "no failures logged");

  // Sources.
  const [sources] = lines<Scan>("sources");
  const brief = sources?.browsers.map((b) => ({
    id: b.id,
    default: b.default,
    items: b.items,
    profiles: b.profiles.map((p) => [p.dir, p.name, p.email, p.avatar_index, p.last_used, p.bookmarks, p.history, p.passwords, p.problem]),
  }));
  const chromiumItems = ["bookmarks", "history", "search_engine"];
  const firefoxItems = ["bookmarks", "history"];
  const otherSources = otherChromium.map(([id, name, , dir]) => ({
    id, default: false, items: chromiumItems, profiles: [[dir, dir === "." ? "" : name, "", -1, true, 1, 1, "none", ""]],
  }));
  const expected = [
    {
      id: "chrome",
      default: true,
      items: chromiumItems,
      profiles: [
        // Its Bookmarks file is held shut: no count, and a problem to show.
        ["Default", "Personal", "", 26, false, -1, -1, "none", "locked"],
        ["Profile 1", "Work", "work@example.com", -1, true, 3, 3, "locked", ""],
      ],
    },
    ...otherSources.slice(0, 4),
    { id: "edge", default: false, items: chromiumItems, profiles: [["Default", "Edge", "", -1, true, 1, 1, "none", ""]] },
    { id: "brave", default: false, items: chromiumItems, profiles: [["Default", "Brave", "", -1, true, BRAVE_BOOKMARKS, BRAVE_PAGES, "none", ""]] },
    ...otherSources.slice(4, 8),
    { id: "arc", default: false, items: [...chromiumItems, "sidebar"], profiles: [["Default", "Arc", "", -1, true, 1, -1, "none", ""]] },
    otherSources[8],
    { id: "firefox", default: false, items: firefoxItems, profiles: [[FIREFOX_PROFILE, "default-release", "", -1, true, 2, 2, "none", ""]] },
    {
      id: "zen",
      default: false,
      items: [...firefoxItems, "passwords", "sidebar"],
      profiles: [
        [zenProfile, "Default (release)", "", -1, true, 1, 1, "readable", ""],
        [LOCKED_PROFILE, "Locked", "", -1, false, -1, -1, "primary_password", ""],
      ],
    },
  ];
  record(
    "import: the scan lists each fake browser, its profiles, counts and problems",
    same(brief, expected) && sources.default_browser === "chrome" && sources.last_used_browser === "arc",
    `default ${sources?.default_browser}, last used ${sources?.last_used_browser}, ${JSON.stringify(brief)}`,
  );

  const [fromChrome, chromeAgain, chromeDefault, fromEdge, fromBrave, fromArc, fromFirefox, fromZen, firefoxAgain, csv, conflict, ...otherImports] =
    lines<Status>("status");
  const result = (name: string, status: Status | undefined, want: string[], extra = true) =>
    record(name, same(items(status), want) && status?.state === "done" && extra, JSON.stringify(items(status)));
  result(
    "import: Chrome's bookmarks, history and search engine come over",
    fromChrome,
    ["bookmarks done 3/3", "history done 2/2", "search_engine done 1/1"],
    fromChrome?.search_engine === "Kagi",
  );
  result("import: importing Chrome again adds nothing twice", chromeAgain, [
    "bookmarks done 3/3 skipped 3",
    "history done 2/2 skipped 2",
    "search_engine done 1/1 skipped 1",
  ]);
  result("import: a file the browser holds shut fails as locked, a missing one as missing", chromeDefault, [
    "bookmarks failed 0/-1 locked",
    "history failed 0/-1 missing",
  ]);
  result("import: Edge's bookmark and history come over", fromEdge, ["bookmarks done 1/1", "history done 1/1"]);
  result("import: Brave's 450 bookmarks and 1,500 pages come over", fromBrave, [
    `bookmarks done ${BRAVE_BOOKMARKS}/${BRAVE_BOOKMARKS}`,
    `history done ${BRAVE_PAGES}/${BRAVE_PAGES}`,
  ]);
  result("import: Arc's bookmark and sidebar come over", fromArc, ["bookmarks done 1/1", "sidebar done 2/2"]);
  result("import: Firefox's bookmarks and history come over through Chromium's importer", fromFirefox, [
    "bookmarks done 2/2",
    "history done 2/2",
  ]);
  result("import: Zen's bookmark, history and two saved passwords come over with its sidebar", fromZen, [
    "bookmarks done 1/1", "history done 1/1", "passwords done 2/2", "sidebar done 2/2",
  ]);
  const zenProfiles = sources?.browsers.find((b) => b.id === "zen")?.profiles ?? [];
  record(
    "import: the scan counts each Zen profile's logins and finds Firefox's NSS library from its compatibility.ini",
    same(zenProfiles.map((p) => [p.password_count, p.nss_dir]), [[2, NSS_DIR], [1, NSS_DIR]]),
    JSON.stringify(zenProfiles.map((p) => [p.dir, p.passwords, p.password_count, p.nss_dir])),
  );
  const rejected = [...readLog(log).matchAll(/^ui: import rejected as expected: (.*)$/gm)].map((m) => m[1]);
  record(
    "import: the engine refuses passwords from a profile a Primary Password locks",
    same(rejected, [`zen ${LOCKED_PROFILE}: Invalid`]),
    rejected.join("; ") || "no refusal logged",
  );
  result("import: importing Firefox again adds nothing twice", firefoxAgain, ["bookmarks done 2/2 skipped 2", "history done 2/2 skipped 2"]);
  for (const [i, [id, name]] of otherChromium.entries()) {
    result(`import: ${name}'s bookmark and history come over`, otherImports[i], ["bookmarks done 1/1", "history done 1/1"], otherImports[i]?.browser === id);
  }
  const chromeProfile = sources?.browsers.find((b) => b.id === "chrome")?.profiles.find((p) => p.dir === "Profile 1");
  const zenSource = sources?.browsers.find((b) => b.id === "zen")?.profiles[0];
  record(
    "import: Chrome shows two app-bound passwords out of three saved passwords",
    chromeProfile?.passwords === "locked" && chromeProfile.password_count === 3 &&
      chromeProfile.app_bound_password_count === 2,
    JSON.stringify(chromeProfile && [chromeProfile.passwords, chromeProfile.password_count, chromeProfile.app_bound_password_count]),
  );
  record(
    "import: only valid Web Store IDs are listed with their latest localized names",
    same(chromeProfile?.webstore_extensions, [storeExtension]) && same(zenSource?.webstore_extensions, []),
    JSON.stringify(chromeProfile?.webstore_extensions),
  );
  record("import: Zen's profile reports two spaces", zenSource?.has_sidebar === true && zenSource.spaces === 2, JSON.stringify(zenSource));
  const [extension, extensionAgain] = otherImports.slice(otherChromium.length);
  result(
    "import: Chrome installs exactly the selected signed fixture from the mocked Web Store",
    extension,
    ["extensions done 1/1"],
    same(extension?.extensions, [{ ...storeExtension, state: "installed" }]) &&
      existsSync(join(profile, "Default", "Extensions", storeExtension.id, "3.0_0", "manifest.json")),
  );
  result(
    "import: a second extension import recognizes the installed ID without downloading again",
    extensionAgain,
    ["extensions done 0/1 skipped 1"],
    same(extensionAgain?.extensions, [{ ...storeExtension, state: "already_installed" }]) && store.downloads() === 1,
  );

  // Progress moves in steps on a big profile, never in one jump.
  const progress = lines<ItemProgress[]>("progress");
  const stepsOf = (item: string, total: number) =>
    [...new Set(progress.flatMap((all) => all.filter((i) => i.item === item && i.total === total).map((i) => i.done)))].filter(
      (done) => done > 0 && done < total,
    );
  const bookmarkSteps = stepsOf("bookmarks", BRAVE_BOOKMARKS);
  const historySteps = stepsOf("history", BRAVE_PAGES);
  record(
    "import: progress for Brave moves in steps the app can draw",
    bookmarkSteps.length >= 3 && historySteps.length >= 5,
    `bookmarks at ${bookmarkSteps.join(", ")}; history at ${historySteps.join(", ")}`,
  );

  const sidebar = fromArc?.sidebar;
  const tabItem = (title: string, href: string, renamed = false) => ({ kind: "tab", title, url: href, renamed });
  const expectedSidebar = {
    favorites: [{ title: "Mail", url: "https://mail.example/", profile: "Default" }],
    spaces: [
      {
        id: "s1",
        title: "Garden",
        emoji: "🌱",
        profile: "Default",
        colors: ["#ff8800"],
        intensity: 0.6,
        noise: 0.25,
        overlay: "sand",
        items: [
          tabItem("Team docs", "https://docs.example/", true),
          { kind: "folder", title: "Reading", items: [tabItem("Paper", "https://paper.example/")] },
          tabItem("Left", "https://left.example/"),
          tabItem("Right", "https://right.example/"),
        ],
      },
      { id: "s2", title: "Space 2", emoji: "", profile: "Profile 1", colors: [], intensity: null, noise: null, overlay: null, items: [] },
    ],
  };
  record("import: Arc's spaces, folders, pinned tabs and favorites are returned", same(sidebar, expectedSidebar), JSON.stringify(sidebar));
  const zenSidebar = fromZen?.sidebar;
  const zenProps = { profile: "Default", colors: [], intensity: null, noise: null, overlay: null };
  record(
    "import: Zen keeps space order, pins, renamed tabs, Essentials and the current open page",
    same(zenSidebar, {
      favorites: [{ title: "Inbox", url: "https://essential.example/", profile: "Default" }],
      spaces: [
        { id: zenSpace, title: "Zen Research", emoji: "🔬", ...zenProps, items: [tabItem("Renamed pin", "https://zen-pin.example/", true)] },
        { id: zenSecondSpace, title: "Zen Personal", emoji: "", ...zenProps, items: [], today: [{ title: "Reading today", url: zenToday }] },
      ],
    }),
    JSON.stringify(zenSidebar),
  );
  record(
    "import: the password CSV adds its rows and reports the bad one",
    csv?.passwords?.added === 3 &&
      csv.passwords.kept === 0 &&
      same(csv.passwords.errors, [{ url: "https://broken.example/", username: "bob", reason: "missing_password" }]) &&
      csv.error === "",
    JSON.stringify(csv?.passwords),
  );
  record(
    "import: a CSV row with another password for a saved login keeps the saved one",
    conflict?.passwords?.added === 0 && conflict.passwords.kept === 1,
    JSON.stringify(conflict?.passwords),
  );

  // What the address bar suggests.
  const suggestions = lines<Suggestions>("suggestions");
  const matches = (text: string) => suggestions.find((s) => s.text === text)?.matches ?? [];
  const has = (text: string, kind: string, href: (u: string) => boolean) => matches(text).some((m) => m.kind === kind && href(m.url));
  const show = (text: string) =>
    matches(text)
      .map((m) => `${m.kind} ${m.url}`)
      .join(", ");
  const suggests = (name: string, text: string, kind: string, href: string) =>
    record(name, has(text, kind, (u) => u === href), show(text));
  suggests("import: Chrome's history shows in the address bar", "compost", "history", "https://compost.example/guide");
  suggests("import: Chrome's bookmarks show in the address bar", "tomato soup", "bookmark", "https://soup.example/tomato");
  suggests("import: Firefox's history shows in the address bar", "owl calls", "history", "https://owls.example/night");
  suggests("import: Edge's history shows in the address bar", "lighthouse maps", "history", "https://edge-history.example/");
  suggests("import: Zen's history shows in the address bar", "raked sand", "history", "https://zen-history.example/");
  record(
    "import: searches go to the imported search engine",
    has("zucchini", "search", (u) => u.startsWith("https://kagi.com/search?q=zucchini")),
    show("zucchini"),
  );

  // What jaal's profile holds after it quit.
  const own = join(profile, "Default");
  const bar = JSON.parse(readFileSync(join(own, "Bookmarks"), "utf8")).roots.bookmark_bar.children;
  type Node = { type: string; url: string; name: string; children: Node[] };
  type Tree = (string | Record<string, Tree | string>)[];
  const tree = (nodes: Node[]): Tree =>
    nodes.map((n) => (n.type !== "folder" ? n.url : n.name === "Many" ? { Many: `${n.children.length} bookmarks` } : { [n.name]: tree(n.children) }));
  const expectedTree = [
    {
      "Imported from Chrome": [
        "https://garden.example/notes",
        { Recipes: ["https://soup.example/tomato"] },
        { "Other bookmarks": ["https://seeds.example/"] },
      ],
    },
    { "Imported from Edge": ["https://edgenews.example/"] },
    { "Imported from Brave": [{ Many: `${BRAVE_BOOKMARKS} bookmarks` }] },
    { "Imported from Arc": ["https://arc.example/docs"] },
    { "Imported from Firefox": [{ toolbar: ["https://birds.example/"] }, "https://pond.example/"] },
    { "Imported from Zen": [{ toolbar: ["https://zengarden.example/"] }] },
    ...otherChromium.map(([id, name]) => ({ [`Imported from ${name}`]: [otherBookmark(id)] })),
  ];
  record(
    "import: bookmarks sit under one Imported from folder per browser, with nothing doubled",
    same(tree(bar), expectedTree),
    JSON.stringify(tree(bar)),
  );

  const copy = join(fixtures, "jaal-history-copy");
  copyFileSync(join(own, "History"), copy);
  const history = new Database(copy, { readonly: true });
  const urls = history
    .query<{ url: string }, []>("SELECT url FROM urls WHERE url NOT LIKE 'https://brave.example/%' ORDER BY url")
    .all()
    .map((r) => r.url);
  const bravePages = history.query<{ n: number }, []>("SELECT COUNT(*) AS n FROM urls WHERE url LIKE 'https://brave.example/page/%'").get()?.n;
  // One visit per page, marked with where it came from: 7 is Chromium's
  // SOURCE_OS_MIGRATION_IMPORTED (jaal's Chromium import), 3 its
  // SOURCE_FIREFOX_IMPORTED. Imported twice, they are still one each.
  const visitSources = history
    .query<{ source: number; n: number }, []>("SELECT source, COUNT(*) AS n FROM visit_source GROUP BY source ORDER BY source")
    .all()
    .map((r) => `${r.source}:${r.n}`);
  history.close();
  const expectedUrls = [
    "https://compost.example/guide",
    "https://edge-history.example/",
    "https://mulch.example/",
    "https://nests.example/",
    "https://owls.example/night",
    "https://zen-history.example/",
    ...otherChromium.map(([id]) => otherHistory(id)),
  ].sort();
  record(
    "import: history has the imported pages, one visit each, and no others",
    same(urls, expectedUrls) && bravePages === BRAVE_PAGES && same(visitSources, ["3:3", `7:${2 + 1 + BRAVE_PAGES + otherChromium.length}`]),
    `${urls.join(", ")}; ${bravePages} Brave pages; visits by source ${visitSources.join(", ")}`,
  );

  const prefs = JSON.parse(readFileSync(join(own, "Secure Preferences"), "utf8"));
  const engine = prefs.default_search_provider_data?.template_url_data;
  record(
    "import: the default search engine is Kagi",
    engine?.url === "https://kagi.com/search?q={searchTerms}" && engine?.short_name === "Kagi",
    JSON.stringify(engine ? { short_name: engine.short_name, url: engine.url } : null),
  );

  const loginsCopy = join(fixtures, "jaal-logins-copy");
  copyFileSync(join(own, "Login Data"), loginsCopy);
  const logins = new Database(loginsCopy, { readonly: true });
  const saved = logins
    .query<{ origin_url: string; username_value: string }, []>("SELECT origin_url, username_value FROM logins ORDER BY origin_url")
    .all()
    .map((r) => `${r.origin_url} ${r.username_value}`);
  logins.close();
  record(
    "import: the CSV's passwords and Zen's two are saved, and nothing from the locked profile",
    same(saved, [
      `${fillOrigin}/ ada@zen.example`,
      "https://accounts.zen.example/ bob",
      "https://garden.example/login ada",
      "https://pond.example/ ",
      "https://seeds.example/ ada",
    ]),
    saved.join(", "),
  );
} catch (error) {
  record("import", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
  stopTree(holder.pid);
  store.stop();
}

// Filling ---------------------------------------------------------------------
//
// jaal opens again on the same profile, at the page Zen's first login is for,
// and Chrome's password manager must fill it with the imported username and
// password. A page reads a filled password only after the user acts on it,
// so DevTools clicks an empty spot first.

type Target = { type: string; url: string; webSocketDebuggerUrl: string };
function pageAt(path: string): Target | undefined {
  const r = Bun.spawnSync(["curl", "-s", `http://127.0.0.1:${FILL_PORT}/json`], { stdout: "pipe" });
  try {
    return (JSON.parse(r.stdout.toString()) as Target[]).find((t) => t.type === "page" && t.url.endsWith(path));
  } catch {
    return undefined;
  }
}
/// Runs DevTools commands in the page at `path`, one after the other.
type Answer = { result?: { value?: string } };
async function devtools(path: string, ...commands: { method: string; params?: object }[]): Promise<Answer[]> {
  const target = pageAt(path);
  if (!target) throw new Error(`no page at ${path}`);
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  const answers: Answer[] = [];
  for (const [index, command] of commands.entries()) {
    const answer = new Promise<Answer>((resolve) => {
      socket.onmessage = (message) => {
        const data = JSON.parse(String(message.data));
        if (data.id === index + 1) resolve(data.result ?? data.error);
      };
    });
    socket.send(JSON.stringify({ id: index + 1, ...command }));
    answers.push(await answer);
  }
  socket.close();
  return answers;
}

const fillLog = join(profile, "..", "check-fill.log");
rmSync(fillLog, { force: true });
const site = Bun.serve({
  hostname: "127.0.0.1",
  port: FILL_SITE,
  fetch: () =>
    new Response(
      `<!doctype html><title>sign in</title><form action="/welcome" method="post">
        <input id=user name=username autocomplete=username>
        <input id=pass name=password type=password autocomplete=current-password>
        <button>Sign in</button></form>`,
      { headers: { "content-type": "text/html" } },
    ),
});
const filler = Bun.spawn([EXE, `--user-data-dir=${profile}`, `--remote-debugging-port=${FILL_PORT}`, ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: `${fillOrigin}/login`, JAAL_UI_LOG: fillLog },
  stdout: "ignore",
  stderr: "ignore",
});
const fillForeground = watchForeground(filler.pid, "import fill");
try {
  await waitFor("the sign-in page", 30_000, () => pageAt("/login"));
  const read = {
    method: "Runtime.evaluate",
    params: {
      expression: `JSON.stringify([user.value, pass.value, user.matches(":autofill"), pass.matches(":autofill")])`,
      returnByValue: true,
    },
  };
  let form: [string, string, boolean, boolean] = ["", "", false, false];
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    const [, , , answer] = await devtools(
      "/login",
      { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } },
      ...["mousePressed", "mouseReleased"].map((type) => ({
        method: "Input.dispatchMouseEvent",
        params: { type, x: 400, y: 300, button: "left", clickCount: 1 },
      })),
      read,
    );
    form = JSON.parse(answer?.result?.value ?? "[]");
    if (form[0] && form[1]) break;
    await sleep(500);
  }
  record(
    "import: a password brought from Zen fills its site's sign-in form",
    same(form, ["ada@zen.example", "zen-fixture-1", true, true]),
    JSON.stringify(form),
  );
} catch (error) {
  record("import: a password brought from Zen fills its site's sign-in form", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(filler.pid);
  site.stop(true);
}
await filler.exited;
fillForeground();

await holder.exited;
const after = snapshot().filter((line) => !line.startsWith("jaal-"));
record(
  "import: the other browsers' files are unchanged and nothing was added to them",
  same(before, after),
  same(before, after) ? `${before.length} files compared` : `before ${before.length}, after ${after.length}: ${after.filter((l) => !before.includes(l)).join("; ")}`,
);
foreground();
process.exit(finish());
