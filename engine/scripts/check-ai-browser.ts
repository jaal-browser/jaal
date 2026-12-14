// Drive a browser run in each theme with the fake provider and a loopback page.
import { Database } from "bun:sqlite";
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, barWindowWidth, children, finish, inBackground, owned, profileDir, ps, readLog, record,
  sharedOverlayRequested, sharedRegion, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const bodies: string[] = [];
let formVisits = 0;
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    const path = new URL(request.url).pathname;
    if (request.method === "POST" && path === "/submit") {
      bodies.push(await request.text());
      return new Response(null, { status: 204 });
    }
    if (path === "/form") formVisits++;
    return new Response(`<!doctype html>
      <title>Agent form fixture</title>
      <form method="post" action="/submit">
        <label>Fixture note <input name="note"></label>
        <button>Submit before takeover</button>
      </form>
      <script>
        addEventListener("pointerdown", event => {
          if (event.isTrusted) document.querySelector("button").textContent = "Submit after takeover";
        });
      </script>`, { headers: { "content-type": "text/html; charset=utf-8" } });
  },
});

const shared = sharedOverlayRequested();
const url = `http://127.0.0.1:${fixture.port}/form`;
const prompt = "Fill the note on the local fixture form and submit it after I take over and give the tab back.";

function assistantText(store: string): string {
  if (!existsSync(store)) return "";
  const db = new Database(store, { readonly: true });
  try {
    return db.query<{ text: string }, []>(
      "SELECT text FROM messages WHERE role='assistant' ORDER BY rowid DESC LIMIT 1",
    ).get()?.text ?? "";
  } catch {
    return "";
  } finally {
    db.close();
  }
}

async function journey(theme: "light" | "dark", sidecar: string, enabled: boolean) {
  const profile = profileDir(`ai-browser-${theme}`, enabled ? "check" : "disabled");
  const artifacts = join(profile, "..");
  const log = join(artifacts, `browser-${theme}-${enabled ? "on" : "off"}.log`);
  const screenshot = join(artifacts, `browser-approval-${theme}.png`);
  const store = join(profile, "Default", "jaal-ai", "jaal-ai.sqlite");
  rmSync(log, { force: true });
  mkdirSync(join(profile, "jaal-ai"), { recursive: true });
  writeFileSync(join(profile, "jaal-ai", "settings.json"), JSON.stringify({ browserUse: enabled }));
  const before = bodies.length;
  const beforeVisits = formVisits;
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_URL: "about:blank", JAAL_UI_THEME: theme, JAAL_UI_LOG: log,
      JAAL_AI_BROWSER_FIXTURE_URL: url,
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `AI browser ${theme}`);
  try {
    const size = await waitFor("browser scale", 30_000, () =>
      readLog(log).match(/scale: ([\d.]+)/));
    const scale = Number(size[1]);
    const main = await waitFor("browser window", 15_000, () =>
      topLevel(browser.pid).find((item) => item.owner === "0"));
    const views = () => children(main.hwnd).filter((item) => item.visible && item.className === "Zed::Window");
    // The sidebar lays itself out over its first frames, so a click as it
    // appears can miss. Wait for its size to hold for a second.
    let seen = "";
    let since = performance.now();
    const sidebar = await waitFor("sidebar", 10_000, () => {
      const found = shared
        ? sharedRegion(main.hwnd, log, "sidebar") :
        views().find((item) => item.rect.right - item.rect.left < 300 * scale);
      const rect = found ? JSON.stringify(found.rect) : "";
      if (rect !== seen) {
        seen = rect;
        since = performance.now();
      }
      return found && performance.now() - since >= 1_000 ? found : undefined;
    });
    const click = (hwnd: string, x: number, y: number) =>
      ps("postclick", hwnd, Math.round(x * scale), Math.round(y * scale));
    const latest = (name: string) => [...readLog(log).matchAll(new RegExp(
      `^ui: browser fixture ${name} ([\\d.]+) ([\\d.]+)`, "gm",
    ))].at(-1);
    const target = async (name: string) => {
      const found = await waitFor(name, 15_000, () => latest(name));
      return [Number(found[1]), Number(found[2])] as const;
    };
    // The approval card grows when its page preview arrives, which moves the
    // button after it first paints.
    const steadyTarget = async (name: string) => {
      let last = "";
      let since = performance.now();
      const found = await waitFor(`${name} to hold still`, 15_000, () => {
        const now = latest(name);
        const at = now ? `${now[1]} ${now[2]}` : "";
        if (at !== last) {
          last = at;
          since = performance.now();
        }
        return now && performance.now() - since >= 1_000 ? now : undefined;
      });
      return [Number(found[1]), Number(found[2])] as const;
    };
    click(sidebar.hwnd, 68, 156);
    const bar = await waitFor("command bar", 8_000, () => shared
      ? sharedRegion(main.hwnd, log, "command-bar") :
      views().find((view) => Math.abs(view.rect.right - view.rect.left - barWindowWidth(log, scale)) < 4));
    ps("postchars", bar.hwnd, prompt);
    await waitFor("the Ask result", 10_000, () => readLog(log).includes(`ui: suggestions for "${prompt}"`));
    ps("postkey", bar.hwnd, "down");
    ps("postkey", bar.hwnd, "enter");
    if (!enabled) {
      await waitFor("unavailable browser tools", 20_000, () =>
        assistantText(store).includes("Browser tools are unavailable."));
      record(`AI browser refuses access while disabled (${theme})`,
        formVisits === beforeVisits && bodies.length === before,
        "the fake provider received no browser tools and the fixture received no visits or submits");
      return;
    }
    await waitFor("the fake provider fills the form", 20_000, () =>
      assistantText(store).includes("I filled the fixture note."));
    click(sidebar.hwnd, ...await target("agent-tab"));
    const controls = await waitFor("controls above the agent tab", 8_000, () => {
      const bar = shared ? sharedRegion(main.hwnd, log, "agent-bar") :
        owned(main.hwnd).find(view => Math.abs(view.rect.bottom - view.rect.top - 44 * scale) < 3 &&
          view.rect.right - view.rect.left > 300 * scale);
      return bar && Math.abs(bar.rect.top - sidebar.rect.top) < 10 * scale ? bar : undefined;
    });
    const live = join(artifacts, `controlled-tab-${theme}.png`);
    ps("print", main.hwnd, live);
    if (!shared) ps("print", controls.hwnd, join(artifacts, `controls-${theme}.png`));
    record(`Agent controls above the page (${theme})`, controls.rect.bottom > controls.rect.top, live);
    const [left, top, right, bottom] = ps("client", main.hwnd).split(/\s+/).map(Number);
    ps("postclick", main.hwnd, Math.floor((right - left) * 0.65), Math.floor((bottom - top) * 0.65));
    click(sidebar.hwnd, ...await target("give-back"));
    click(sidebar.hwnd, ...await target("thread"));
    const approval = await steadyTarget("approve");
    if (bodies.length !== before) throw new Error("The fixture received a POST before approval");
    ps("print", main.hwnd, screenshot);
    const thread = await waitFor("thread view", 8_000, () => shared
      ? sharedRegion(main.hwnd, log, "ai-thread") :
      views().find((view) => view.hwnd !== sidebar.hwnd &&
        view.rect.right - view.rect.left > 300 * scale));
    click(thread.hwnd, ...approval);
    await waitFor("approved form sent", 10_000, () => bodies.length > before);
    await waitFor("the browser script receives approval", 10_000, () =>
      assistantText(store).includes("I sent the fixture form using run."));
    record(`AI browser takeover and approval (${theme})`,
      bodies.length === before + 1 && new URLSearchParams(bodies[before]).get("note") === "from the agent",
      screenshot);
  } finally {
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  const path = process.env.JAAL_AI_EXECUTABLE ?? join(REPO, "target", "release", "jaal-ai.exe");
  if (!existsSync(path)) {
    const build = Bun.spawn([process.execPath, "run", "build:ai"], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  for (const theme of ["light", "dark"] as const) {
    await journey(theme, path, false);
    await journey(theme, path, true);
  }
} catch (error) {
  record("AI browser", false, String(error));
} finally {
  fixture.stop(true);
}
process.exit(finish());
