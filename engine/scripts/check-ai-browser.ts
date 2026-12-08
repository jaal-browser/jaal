// Drive a browser run in each theme with the fake provider and a loopback page.
import { Database } from "bun:sqlite";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, finish, inBackground, profileDir, ps, readLog, record,
  sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground,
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
const featureSource = join(REPO, "crates", "jaal-ui", "src", "shell", "thread_browser.rs");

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
  const profile = profileDir(`ai-browser-${theme}`, "check");
  const artifacts = join(profile, "..");
  const log = join(artifacts, `browser-${theme}.log`);
  const screenshot = join(artifacts, `browser-approval-${theme}.png`);
  const barShot = join(artifacts, `browser-bar-${theme}.png`);
  const cardShot = join(artifacts, `browser-card-${theme}.png`);
  const store = join(profile, "Default", "jaal-ai", "jaal-ai.sqlite");
  rmSync(log, { force: true });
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
    const sidebar = await waitFor("sidebar", 10_000, () => shared
      ? sharedRegion(main.hwnd, log, "sidebar") :
      views().find((item) => item.rect.right - item.rect.left < 300 * scale));
    const click = (hwnd: string, x: number, y: number) =>
      ps("postclick", hwnd, Math.round(x * scale), Math.round(y * scale));
    const target = async (name: string) => {
      const matches = () => [...readLog(log).matchAll(new RegExp(
        `^ui: browser fixture ${name} ([\\d.]+) ([\\d.]+)`, "gm",
      ))].at(-1);
      const found = await waitFor(name, 15_000, matches);
      return [Number(found[1]), Number(found[2])] as const;
    };
    click(sidebar.hwnd, 68, 156);
    const bar = await waitFor("command bar", 8_000, () => shared
      ? sharedRegion(main.hwnd, log, "command-bar") :
      views().find((view) => Math.abs(view.rect.right - view.rect.left - 876 * scale) < 4));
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
    // The agent bar docks in the strip above the driven page: its own child
    // window by default, a body of the shared overlay otherwise.
    const agentBar = await waitFor("agent bar", 8_000, () => shared
      ? sharedRegion(main.hwnd, log, "agent-bar") :
      views().find((view) => Math.abs(view.rect.bottom - view.rect.top - 32 * scale) < 3 &&
        view.rect.right - view.rect.left > 300 * scale));
    await target("take-over");
    ps("print", main.hwnd, barShot);
    const [left, top, right, bottom] = ps("client", main.hwnd).split(/\s+/).map(Number);
    ps("postclick", main.hwnd, Math.floor((right - left) * 0.65), Math.floor((bottom - top) * 0.65));
    click(agentBar.hwnd, ...await target("give-back"));
    // The held submit opens the approval card over the page by itself.
    await target("card-approve");
    await sleep(300);
    ps("print", main.hwnd, cardShot);
    click(sidebar.hwnd, ...await target("thread"));
    const approval = await target("approve");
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
      `${barShot}, ${cardShot}, ${screenshot}`);
  } finally {
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  const gate = /^const ENABLED: bool = (true|false);$/m.exec(readFileSync(featureSource, "utf8"));
  if (!gate) throw new Error("Could not determine the expected browser tools gate");
  const enabled = gate[1] === "true";
  const path = process.env.JAAL_AI_EXECUTABLE ?? join(REPO, "target", "release", "jaal-ai.exe");
  if (!existsSync(path)) {
    const build = Bun.spawn([process.execPath, "run", "build:ai"], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  await journey("light", path, enabled);
  await journey("dark", path, enabled);
} catch (error) {
  record("AI browser", false, String(error));
} finally {
  fixture.stop(true);
}
process.exit(finish());
