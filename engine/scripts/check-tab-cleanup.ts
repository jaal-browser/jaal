import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground,
  profileDir, ps, readLog, record, sharedOverlayRequested, sharedRegion, stopTree, topLevel,
  sleep, waitFor, watchForeground,
} from "./accept";
import { DevTools } from "./daily-devtools";
import { REPO } from "./lib";

type Place = { kind: string; id: number };
type Node = { id: number; title: string; children?: Node[] };
type Layout = { tabs: Place[]; spaces: { id: number; pinned: Node[] }[]; favorites: Node[] };

const root = profileDir("engine-tab-cleanup", "check");
const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(root, "jaal-ai.exe");
// /t/<title> serves a page with that title; other paths are "Fixture <n>".
const pageTitle = (path: string) =>
  path.startsWith("/t/") ? decodeURIComponent(path.slice(3)) : `Fixture ${Number(path.slice(1))}`;
const fixture = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  fetch: (request) => new Response(
    `<!doctype html><title>${pageTitle(new URL(request.url).pathname)}</title>
    <main><p>Project notes for the fixture tab.</p><form><textarea>Private fixture value</textarea></form></main>`,
    { headers: { "Content-Type": "text/html; charset=utf-8" } },
  ),
});

// Windows caps a window near its screen's height. The Depot runner opens
// every window at 780x532, its work area less Chrome's 10 px margins, so a
// 900 px window never fit there. The tall case asks for what the screen
// holds; the 900 px layout is covered only on screens that can show it.
function tallHeight(): number {
  const work = Number(ps("workheight"));
  if (!Number.isFinite(work) || work < 400) throw new Error(`Unexpected work area height: ${work}`);
  return Math.min(900, work);
}

// One space and no matching rules: only the default cleanup can act. Two
// sites, both mapped to the fixture by --host-resolver-rules, and one copy.
const DEFAULT_PAGES = [
  ["notes.test", "Plan · Notes"], ["notes.test", "Ideas · Notes"],
  ["docs.test", "Guide · Docs"], ["docs.test", "Setup · Docs"], ["notes.test", "Plan · Notes"],
] as const;
const defaultUrl = ([host, title]: readonly [string, string]) =>
  `http://${host}:${fixture.port}/t/${encodeURIComponent(title)}`;

// Enough for the model's answer, the tabs' way to their folders and the result.
const SWEEP_FRAMES = 50;

type DefaultRun = {
  log: string;
  layout: () => Layout | undefined;
  before: Layout;
  click: (label: string) => Promise<void>;
  shown: (label: string) => Promise<number[]>;
  image: (name: string) => Promise<void>;
  clickFrames: (label: string, name: string) => Promise<void>;
};

/** A click on Clean up with nothing for rules or the model to move: the
 * sites' tabs go into two folders, the copy into the Library, Put back
 * returns one tab and Undo the rest. Then a second run in frames, and the
 * options, rules and editor, for their screenshots. */
async function defaultCleanup({ log, layout, before, click, shown, image, clickFrames }: DefaultRun) {
  const folder = (saved: Layout | undefined, title: string) =>
    saved?.spaces[0]?.pinned.find((node) => node.title === title);
  await click("Clean up");
  await waitFor("the broom at work", 5_000, () => readLog(log).includes("ui: cleanup started"));
  await image("working");
  await waitFor("default cleanup planned", 20_000, () => readLog(log).includes("ui: cleanup default 5 moves"));
  await waitFor("default cleanup applied", 5_000, () => readLog(log).includes("ui: cleanup applied 5 moves, archived 1"));
  const tidied = await waitFor("two folders and no Today tabs", 10_000, () => {
    const saved = layout();
    const notes = folder(saved, "Notes");
    const docs = folder(saved, "Docs");
    return saved && notes?.children?.length === 2 && docs?.children?.length === 2
      && saved.tabs.length === 4 && saved.tabs.every((tab) => tab.kind === "pinned") ? saved : undefined;
  });
  if (tidied.spaces[0]?.pinned[0]?.id !== 4) throw new Error("Clean up moved the protected pin");
  await image("settling");
  await shown("See what moved");
  await image("result");
  await click("See what moved");
  await waitFor("details open", 5_000, () => readLog(log).includes("ui: cleanup details 5 moves"));
  await image("details");
  await click("Put back Guide · Docs");
  await waitFor("one tab back in Today and the rest filed", 10_000, () => {
    const saved = layout();
    return saved && folder(saved, "Docs")?.children?.length === 1 && folder(saved, "Notes")?.children?.length === 2
      && saved.tabs.filter((tab) => tab.kind === "today").length === 1;
  });
  await image("put-back");
  await click("Undo");
  const undone = () => waitFor("undo puts the other tabs back in Today", 10_000, () => {
    const saved = layout();
    return saved && !folder(saved, "Notes") && !folder(saved, "Docs")
      && saved.tabs.length === before.tabs.length && saved.tabs.every((tab) => tab.kind === "today" && tab.id === 1);
  });
  await undone();
  await clickFrames("Clean up", "sweep");
  await shown("See what moved");
  await click("Undo");
  await undone();
  await click("Clean up options");
  await waitFor("cleanup menu opens", 5_000, () => readLog(log).includes("ui: cleanup menu toggled"));
  await image("options");
  await click("Rules");
  await image("rules");
  await click("Keep GitHub in Personal");
  await image("rule-review");
  await click("Close");
  await click("Clean up options");
  await click("Add a rule");
  await click("Personal");
  await image("rule-new");
  await click("Close");
}

async function exercise(theme: "light" | "dark", size?: "narrow" | "short" | "many" | "default"): Promise<number | undefined> {
  const narrow = size === "narrow";
  const short = size === "short";
  const tidy = size === "default";
  const tabCount = size === "many" ? 40 : tidy ? DEFAULT_PAGES.length : 20;
  const windowHeight = short ? 532 : size === "many" ? tallHeight() : undefined;
  const variant = tidy ? `default-${theme}` : size ?? theme;
  const profile = join(root, variant);
  const log = join(root, `${variant}.log`);
  const file = join(profile, "Default", "jaal-sidebar.json");
  rmSync(log, { force: true });
  mkdirSync(join(profile, "Default"), { recursive: true });
  writeFileSync(file, JSON.stringify({
    version: 1, next_id: 5, active_space: 1, tabs: [], compact: false, sidebar_width: narrow ? 200 : 236,
    favorites: [{ id: 3, title: "Protected favorite", url: new URL("90", fixture.url).href }],
    spaces: [
      { id: 1, name: "Personal", icon: "user", pinned: [
        { kind: "item", id: 4, title: "Protected pin", url: new URL("91", fixture.url).href },
      ] },
      ...tidy ? [] : [{ id: 2, name: "Dev", icon: "code", pinned: [] }],
    ],
  }));
  if (tidy) {
    writeFileSync(join(profile, "Default", "tab-cleanup.json"), JSON.stringify({
      rules: [{ words: "Keep GitHub in Personal", space: 1, folder: null, ask_first: false, instruction: false, domain: "github.com", keyword: null }],
      schedule: "Off", explained: true, show_first: false, instructions: { 1: "Tabs about Personal." }, last_evening: null,
    }));
  }
  const layout = (): Layout | undefined => {
    try { return JSON.parse(readFileSync(file, "utf8")); }
    catch { return undefined; }
  };
  const moved = () => {
    const saved = layout();
    const dev = saved?.spaces.find((space) => space.id === 2);
    const folder = dev?.pinned.find((node) => node.title === "Fixture notes");
    if (!saved || !folder || folder.children?.length !== 3) return false;
    const items = new Set(folder.children.map((item) => item.id));
    return saved.tabs.length === tabCount
      && saved.tabs.filter((tab) => tab.kind === "today" && tab.id === 2).length === tabCount - 3
      && saved.tabs.filter((tab) => tab.kind === "pinned" && items.has(tab.id)).length === 3
      && saved.favorites[0]?.id === 3 && saved.spaces[0]?.pinned[0]?.id === 4;
  };
  const browser = Bun.spawn([
    EXE, `--user-data-dir=${profile}`, devToolsFlag(profile),
    // Chrome reads the last --window-size, so this one wins over inBackground()'s.
    ...inBackground(), ...(windowHeight ? [`--window-size=780,${windowHeight}`] : []),
    ...tidy ? ["--host-resolver-rules=MAP notes.test 127.0.0.1, MAP docs.test 127.0.0.1", "--no-proxy-server"] : [],
  ], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_CHECK_CLEANUP: "1", ...(narrow && { JAAL_UI_CHECK_CLEANUP_NARROW: "1" }),
      ...(tidy && { JAAL_AI_FAKE_CLEANUP_DELAY_MS: "1500" }), JAAL_UI_URL: "about:blank", JAAL_UI_THEME: theme, JAAL_UI_LOG: log,
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `tab cleanup (${theme})`);
  let cdp: DevTools | undefined;
  try {
    const ws = await waitFor("DevTools endpoint", 20_000, () => {
      try { return JSON.parse(devToolsHttp(profile, "/json/version")).webSocketDebuggerUrl as string; }
      catch { return undefined; }
    });
    cdp = await DevTools.connect(ws);
    const blank = (await cdp.pages()).find((page) => page.url === "about:blank");
    if (!blank) throw new Error("Missing launch tab");
    const urls = tidy ? DEFAULT_PAGES.map(defaultUrl)
      : Array.from({ length: tabCount }, (_, index) => new URL(String(index + 1), fixture.url).href);
    for (const url of urls) await cdp.send("Target.createTarget", { url, background: true });
    await cdp.send("Target.closeTarget", { targetId: blank.targetId });
    await waitFor("all fixture titles", 25_000, () => {
      const content = readLog(log);
      return urls.every((url) => content.includes(`title: "${pageTitle(new URL(url).pathname)}"`));
    });
    const before = await waitFor(`${tabCount} tabs in Today`, 10_000, () => {
      const saved = layout();
      return saved?.tabs.length === tabCount && saved.tabs.every((tab) => tab.kind === "today" && tab.id === 1) ? saved : undefined;
    });
    const windowScale = await waitFor("window scale", 15_000, () => readLog(log).match(/scale: ([\d.]+)/));
    const main = await waitFor("browser window", 10_000, () => topLevel(browser.pid).find((window) => window.owner === "0"));
    const scale = Number(windowScale[1]);
    if (windowHeight && Math.abs((main.rect.bottom - main.rect.top) / scale - windowHeight) > 20) {
      throw new Error(`The check did not open a ${windowHeight} pixel window`);
    }
    const sidebar = await waitFor("sidebar", 10_000, () => sharedOverlayRequested()
      ? sharedRegion(main.hwnd, log, "sidebar")
      : children(main.hwnd).find((view) => view.visible && view.className === "Zed::Window"
        && view.rect.right - view.rect.left < 300 * scale));
    if (narrow && Math.abs((sidebar.rect.right - sidebar.rect.left) / scale - 200) > 1) {
      throw new Error("The narrow check did not open a 200 pixel sidebar");
    }
    const order = (event: "before" | "after undo") => {
      const marker = `ui: cleanup Today ${event} `;
      const line = readLog(log).split(/\r?\n/).findLast((line) => line.includes(marker));
      return line?.slice(line.indexOf(marker) + marker.length);
    };
    let logStart = 0;
    const shown = (label: string) => waitFor(`control ${label}`, 5_000, () => {
      const control = readLog(log).slice(logStart).split(/\r?\n/).findLast(
        (line) => line.includes(`ui: cleanup control [${label}] `),
      );
      return control?.split(" ").slice(-2).map(Number);
    });
    async function click(label: string) {
      const [x, y] = await shown(label);
      logStart = readLog(log).length;
      ps("postclick", sidebar.hwnd, Math.round(x * scale), Math.round(y * scale));
    }
    /** The animation a click starts, as `<variant>-<name>-0.png` and on. */
    async function clickFrames(label: string, name: string) {
      const [x, y] = await shown(label);
      logStart = readLog(log).length;
      const times = ps("postclickseries", main.hwnd, sidebar.hwnd, Math.round(x * scale), Math.round(y * scale),
        join(root, `${variant}-${name}`), SWEEP_FRAMES);
      console.log(`${variant}-${name} frames at ${times} ms`);
    }
    async function image(name: string) {
      await sleep(220);
      const path = join(root, `${variant}-${name}.png`);
      ps("print", main.hwnd, path);
      console.log(path);
    }
    if (tidy) {
      await defaultCleanup({ log, layout, before, click, shown, image, clickFrames });
      await closeDevToolsBrowser(profile);
      const exited = await Promise.race([browser.exited.then(() => true), sleep(15_000).then(() => false)]);
      if (!exited) throw new Error("Browser did not shut down");
      return undefined;
    }
    await click("Clean up options");
    await waitFor("cleanup menu opens", 5_000, () => readLog(log).includes("ui: cleanup menu toggled"));
    await image("menu");
    await click("Clean up options");
    await click("Clean up");
    await waitFor(`${tabCount} moves applied by default`, 20_000, () => readLog(log).includes(`ui: cleanup applied ${tabCount} moves`));
    await waitFor("tabs moved to Dev", 5_000, moved);
    const originalOrder = order("before");
    if (!originalOrder || new Set(JSON.parse(originalOrder)).size !== tabCount) throw new Error(`Expected ${tabCount} distinct Today titles`);
    if (readLog(log).includes("ui: cleanup preview")) throw new Error("Default cleanup requested approval");
    await image("first-use");
    await click("See what moved");
    await waitFor(`${tabCount} moves listed`, 5_000, () => readLog(log).includes(`ui: cleanup details ${tabCount} moves`));
    await waitFor("expanded details control rendered", 5_000, () =>
      readLog(log).slice(logStart).includes("ui: cleanup control [Hide moves] "));
    await image("details");
    await click("Undo");
    await waitFor("undo restores complete sidebar layout and Today order", 5_000, () =>
      JSON.stringify(layout()) === JSON.stringify(before) && order("after undo") === originalOrder);

    if (variant === "light" && process.env.JAAL_CLEANUP_BENCH === "1") {
      const timings: number[] = [];
      for (let run = 0; run < 5; run++) {
        const start = performance.now();
        await click("Clean up");
        await waitFor("benchmark run moved all tabs", 20_000, moved);
        timings.push(performance.now() - start);
        await click("Undo");
        await waitFor("benchmark fixture restored", 5_000, () =>
          JSON.stringify(layout()) === JSON.stringify(before) && order("after undo") === originalOrder);
      }
      const ordered = timings.toSorted((a, b) => a - b);
      console.log(JSON.stringify({ scenario: "20 tabs, warm fake provider", runsMs: timings,
        medianMs: ordered[2], rangeMs: [ordered[0], ordered[4]], failedRuns: 0 }));
    }

    await click("Clean up options");
    await click("Ask first");
    await waitFor("Ask first enabled", 5_000, () => readLog(log).includes("ui: cleanup ask first changed"));
    await click("Clean up");
    await waitFor(`preview has ${tabCount} proposed moves`, 20_000, () => readLog(log).includes(`ui: cleanup preview ${tabCount} moves`));
    if (JSON.stringify(layout()) !== JSON.stringify(before)) throw new Error("Preview changed the sidebar");
    await image("preview");
    await click("Clean up");
    await waitFor("preview applied", 5_000, moved);
    await waitFor("preview moves reached Dev", 5_000, moved);
    await click("Undo");
    await waitFor("preview undo restores complete sidebar layout and Today order", 5_000, () =>
      JSON.stringify(layout()) === JSON.stringify(before) && order("after undo") === originalOrder);
    await closeDevToolsBrowser(profile);
    const exited = await Promise.race([browser.exited.then(() => true), sleep(15_000).then(() => false)]);
    if (!exited) throw new Error("Browser did not shut down");
    return windowHeight;
  } finally {
    cdp?.close();
    if (browser.exitCode === null) stopTree(browser.pid);
    foreground();
  }
}

try {
  if (!process.env.JAAL_AI_EXECUTABLE) {
    const build = Bun.spawn([process.execPath, "run", "build:ai", sidecar], {
      cwd: REPO, stdout: "inherit", stderr: "inherit",
    });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  for (const theme of ["light", "dark"] as const) {
    await exercise(theme);
    record(`tab cleanup (${theme})`, true, "20 moves, exact undo, and Ask first waits for a go");
  }
  for (const theme of ["light", "dark"] as const) {
    await exercise(theme, "default");
    record(`tab cleanup default (${theme})`, true,
      "one space, no matching rule: Clean up made 2 folders and archived the copy, Put back returned one tab and Undo the rest");
  }
  await exercise("dark", "narrow");
  record("tab cleanup (200 px)", true, "the menu, the line and its list fit the narrow sidebar");
  await exercise("light", "short");
  record("tab cleanup (short window)", true, "Undo and Clean up stay reachable at 532 px");
  const tall = await exercise("light", "many");
  record("tab cleanup (40 moves)", true, `Undo restores the exact order at ${tall} px`);
} catch (error) {
  record("tab cleanup", false, String(error));
} finally {
  fixture.stop(true);
}
process.exit(finish());
