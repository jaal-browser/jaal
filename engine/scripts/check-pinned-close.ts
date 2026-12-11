// Checks pinned rows in the real browser without moving the system pointer
// or taking the foreground. Captures the hover state in both themes.
import { readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, devToolsFlag, devToolsHttp, finish, inBackground, openLibraryFromPeek, profileDir,
  ps, readLog, record, sharedOverlayRequested, sharedRegion, sleep, stopTree,
  topLevel, waitFor, watchForeground,
} from "./accept";
import { DevTools } from "./daily-devtools";

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: (request) => new Response(
    new URL(request.url).pathname === "/pinned" ? "<title>Pinned page</title>" : "<title>Other page</title>",
    { headers: { "Content-Type": "text/html" } },
  ),
});
const pinnedUrl = new URL("/pinned", server.url).href;
const otherUrl = new URL("/other", server.url).href;
const root = profileDir("engine-pinned-close", "check");

// Sidebar coordinates in DIPs, with two Today tabs and no favorites.
const TODAY_FIRST = 192;
const TODAY_SECOND = TODAY_FIRST + 36;
const SPACE_LABEL = 101;
const PINNED_ROW = 130;
const CLOSE_X = 210;

type Layout = { spaces: { pinned: { id: number; url: string }[] }[]; tabs: { kind: string }[] };
type Task = { how: string; title: string; pages: { url: string }[] };
type Target = { type: string; title: string; url: string; webSocketDebuggerUrl: string };

function read<T>(path: string, fallback: T): T {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch {
    return fallback;
  }
}

async function check(theme: "light" | "dark") {
  const profile = join(root, theme);
  const log = join(root, `${theme}-ui.log`);
  rmSync(log, { force: true });
  const layout = () => read<Layout | undefined>(join(profile, "Default", "jaal-sidebar.json"), undefined);
  const pins = () => layout()?.spaces[0].pinned ?? [];
  const closed = () => read<{ tasks: Task[] }>(join(profile, "Default", "jaal-library.json"), { tasks: [] })
    .tasks.filter((task) => task.how === "closed" && task.pages.some((page) => page.url === pinnedUrl));
  const target = (url: string): Target | undefined => {
    try {
      return (JSON.parse(devToolsHttp(profile, "/json")) as Target[]).find((tab) => tab.type === "page" && tab.url === url);
    } catch {
      return undefined;
    }
  };
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
    env: { ...process.env, JAAL_UI_THEME: theme, JAAL_UI_URL: [otherUrl, pinnedUrl].join("|"), JAAL_UI_LOG: log },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `pinned close (${theme})`);
  try {
    const size = await waitFor("sidebar size", 30_000, () => readLog(log).match(/client_height: (\d+), scale: ([\d.]+)/));
    const px = (dip: number) => Math.round(dip * Number(size[2]));
    const main = await waitFor("browser window", 10_000, () => topLevel(browser.pid).find((window) => window.owner === "0"));
    const views = () => children(main.hwnd).filter((view) => view.visible && view.className === "Zed::Window");
    const shared = sharedOverlayRequested();
    const side = await waitFor("sidebar window", 10_000, () =>
      shared ? sharedRegion(main.hwnd, log, "sidebar") : views()[0],
    );
    const x = (dip: number) => px(dip) + ("x" in side ? Number(side.x) : 0);
    const y = (dip: number) => px(dip) + ("y" in side ? Number(side.y) : 0);
    const click = (left: number, top: number) => ps("postclick", side.hwnd, x(left), y(top));
    const pin = async (row: number) => {
      ps("postdrag", side.hwnd, x(100), y(row), x(100), y(SPACE_LABEL));
      return waitFor("the fixture page pinned", 5_000, () => pins().find((pin) => pin.url === pinnedUrl));
    };
    // Commit the fixture pages once the browser is ready. On a cold Windows
    // start Chromium can restart its network service during the first load.
    for (const [url, title] of [[otherUrl, "Other page"], [pinnedUrl, "Pinned page"]]) {
      const fixture = await waitFor(`the launch tab for ${title}`, 10_000, () => target(url));
      if (fixture.title === title) continue;
      const contents = await DevTools.connect(fixture.webSocketDebuggerUrl);
      try {
        await contents.send("Page.navigate", { url });
        await waitFor(`the committed page ${title}`, 15_000, () => target(url)?.title === title);
      } finally {
        contents.close();
      }
    }
    const other = await waitFor("both pages", 20_000, () => target(pinnedUrl)?.title === "Pinned page" && target(otherUrl));
    await pin(TODAY_SECOND);
    const shot = (state: string) => {
      const path = join(root, `pinned-${state}-${theme}.png`);
      ps("print", side.hwnd, path);
      return path;
    };
    const contrast = (path: string) => Number(ps("image-contrast", path, x(CLOSE_X), y(PINNED_ROW), px(4)));
    const checkHover = async (state: "inactive" | "unloaded") => {
      ps("postmove", side.hwnd, x(100), y(PINNED_ROW + 25));
      await sleep(300);
      const idle = contrast(shot(`${state}-idle`));
      ps("postmove", side.hwnd, x(100), y(PINNED_ROW));
      await sleep(300);
      const hover = shot(`${state}-hover`);
      const shown = contrast(hover);
      record(`pinned close (${theme}): hover reveals the close X on an ${state} pin`, idle < 10 && shown > idle + 12, hover);
    };
    await checkHover("inactive");

    click(CLOSE_X, PINNED_ROW);
    const task = await waitFor("the pin gone and the closed page in the Library", 10_000, () =>
      pins().length === 0 && layout()?.tabs.length === 1 && !target(pinnedUrl) && closed()[0],
    );
    record(`pinned close (${theme}): X removes the pin and adds the page to the Library`, task.title === "Pinned page", task.title);

    // The Library button opens the peek; its Open Library opens the Library.
    click(30, Number(size[1]) - 21);
    await openLibraryFromPeek(main.hwnd, log, Number(size[2]), shared);
    const library = await waitFor("Library pane", 5_000, () =>
      shared ? sharedRegion(main.hwnd, log, "library") : views().find((view) => view.hwnd !== side.hwnd && view.rect.left >= side.rect.right - 2),
    );
    ps("postkey", library.hwnd, "esc");
    await waitFor("the Library to close", 5_000, () => readLog(log).includes("ui: library closed"));

    // Send the reserved browser keys through the page, as check-restore does.
    const devtools = await DevTools.connect(other.webSocketDebuggerUrl);
    try {
      const key = async (code: number, modifiers: number) => {
        await devtools.send("Input.dispatchKeyEvent", {
          type: "rawKeyDown", windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers,
        });
      };
      const restoreMark = readLog(log).length;
      await key(0x54, 10);
      await waitFor("Ctrl+Shift+T to reopen the tab in Today", 10_000, () =>
        target(pinnedUrl) && pins().length === 0 && layout()?.tabs.every((tab) => tab.kind === "today"),
      );
      record(`pinned close (${theme}): Ctrl+Shift+T restores the page in Today`, true, pinnedUrl);

      // The restored tab may stay where Chrome inserted it or move with
      // the new-tabs-at-top preference. Use its settled position in Today.
      const restoredRow = await waitFor("the restored tab's Today row", 5_000, () => {
        const lines = readLog(log).slice(restoreMark).split(/\r?\n/);
        const inserted = lines.find((line) => line.startsWith("TabInserted(") && line.includes(`url: "${pinnedUrl}"`));
        const tab = inserted?.match(/tab: (Tab\(jaal_handle \{[^}]+\}\))/)?.[1];
        if (!tab || !lines.some((line) => line.startsWith("TabState(") && line.includes(`tab: ${tab},`) && line.includes("loading: false"))) return;
        const moved = lines.findLast((line) => line.startsWith(`TabMoved { tab: ${tab}, index: `));
        const index = moved?.match(/index: (\d+)/)?.[1] ?? inserted?.match(/index: Some\((\d+)\)/)?.[1];
        if (index === "0") return TODAY_FIRST;
        if (index === "1") return TODAY_SECOND;
      });
      const pinBeforeUnload = await pin(restoredRow);
      ps("postright", side.hwnd, x(100), y(PINNED_ROW));
      await sleep(500);
      // Copy link, Unpin, Add to favorites, New folder, separator, Unload.
      click(100, PINNED_ROW + 5 + 4 * 28 + 9 + 14);
      await waitFor("Unload to remove the live tab", 10_000, () => !target(pinnedUrl) && layout()?.tabs.length === 1);
      record(
        `pinned close (${theme}): the context menu's Unload keeps the pin out of the closed list`,
        /ui: menu UnloadTab/.test(readLog(log)) && pins()[0]?.id === pinBeforeUnload.id && closed().length === 1,
        pinnedUrl,
      );
      await checkHover("unloaded");

      click(100, PINNED_ROW);
      await waitFor("the pin's page to load again", 10_000, () => target(pinnedUrl) && layout()?.tabs.some((tab) => tab.kind === "pinned"));
      await key(0x57, 2);
      await waitFor("Ctrl+W to close the pin", 10_000, () => pins().length === 0 && !target(pinnedUrl) && closed().length === 2);
      record(`pinned close (${theme}): Ctrl+W closes the pinned page into the Library`, true, pinnedUrl);
    } finally {
      devtools.close();
    }
  } catch (error) {
    record(`pinned close (${theme})`, false, String(error instanceof Error ? error.message : error));
  } finally {
    stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  await check("light");
  await check("dark");
} finally {
  server.stop(true);
}
process.exit(finish());
