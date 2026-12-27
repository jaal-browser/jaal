// An agent signs in to a loopback login page with a saved login, in each
// theme. The fake provider lists accounts and calls sign_in. First launch:
// jaal asks on the picker and the thread's card, and nothing reaches the
// site. Approving there needs Windows Hello, a person, so the second launch
// sets the login to "Always allow" and the engine fills and submits the
// form itself. The check proves the password reaches the page's form POST
// and no tool result, UI log, AI store or vault log, then saves Settings ›
// Passwords › Agent access and Agent activity with that login on them.
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, SKIP_SETUP, barWindowWidth, children, finish, inBackground, profileDir, ps, readLog, record,
  sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const SECRET = `vault-${crypto.randomUUID().slice(0, 8)}-Pw!`;
const USER = "ada@example.com";
const posts: URLSearchParams[] = [];
// Each `pageshow` on the sign-in page: true when the back/forward cache
// restored it, false for a fresh document (from the network or HTTP cache).
const signInShows: boolean[] = [];
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request): Promise<Response> {
    const path = new URL(request.url).pathname;
    if (request.method === "POST" && path === "/session") {
      posts.push(new URLSearchParams(await request.text()));
      return new Response(null, { status: 303, headers: { location: "/home" } });
    }
    if (path === "/shown") {
      signInShows.push(new URL(request.url).searchParams.get("persisted") === "true");
      return new Response(null, { status: 204 });
    }
    const page = path === "/home"
      ? `<title>Fixture home</title><h1>Signed in to the fixture</h1>
         <a href="#" onclick="history.back(); return false">Back to sign-in</a>`
      : `<title>Fixture sign-in</title>
         <script>addEventListener('pageshow', (event) =>
           fetch('/shown?persisted=' + event.persisted + '&at=' + Date.now(), { cache: 'no-store' }));</script>
         <form method="post" action="/session">
           <label>Email <input name="username" type="email" autocomplete="username"></label>
           <label>Password <input name="password" type="password" autocomplete="current-password"></label>
           <button>Sign in</button>
         </form>`;
    return new Response(`<!doctype html>${page}`, { headers: { "content-type": "text/html; charset=utf-8" } });
  },
});
const origin = `http://127.0.0.1:${fixture.port}`;

function filesUnder(root: string): string[] {
  if (!existsSync(root)) return [];
  return readdirSync(root).flatMap((name) => {
    const path = join(root, name);
    return statSync(path).isDirectory() ? filesUnder(path) : [path];
  });
}

/** Everything jaal and the sidecar wrote that an agent or log reader sees. */
function leaks(profile: string, log: string, toolLog: string): string[] {
  const jaalFiles = filesUnder(profile).filter((path) => /jaal/i.test(path.slice(profile.length)));
  return [log, toolLog, ...jaalFiles].filter((path) =>
    existsSync(path) && readFileSync(path).includes(SECRET));
}

type Phase = "ask" | "allowed";

/** One browser launch on the theme's profile, through the Ask command bar. */
async function launch(theme: "light" | "dark", sidecar: string, profile: string, phase: Phase) {
  const artifacts = join(profile, "..");
  const log = join(artifacts, `vault-${theme}-${phase}.log`);
  const toolLog = join(artifacts, `vault-tools-${theme}-${phase}.jsonl`);
  const roots = join(artifacts, "import-roots");
  const csv = join(artifacts, "fixture-passwords.csv");
  mkdirSync(roots, { recursive: true });
  rmSync(log, { force: true });
  rmSync(toolLog, { force: true });
  if (phase === "ask") writeFileSync(csv, `name,url,username,password\nfixture,${origin}/login,${USER},${SECRET}\n`);
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, SKIP_SETUP, ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_URL: "about:blank", JAAL_UI_THEME: theme, JAAL_UI_LOG: log,
      JAAL_AI_BROWSER_FIXTURE_URL: `${origin}/login`, JAAL_AI_VAULT_FIXTURE: toolLog,
      ...(phase === "ask" && { JAAL_UI_IMPORT: JSON.stringify([{ passwords_csv: csv }]), JAAL_IMPORT_ROOTS: roots }),
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `vault ${theme} ${phase}`);
  const stop = async () => {
    rmSync(csv, { force: true });
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  };
  try {
    if (phase === "ask") {
      await waitFor("the saved login import", 30_000, () => readLog(log).includes("ui: import steps done"));
      rmSync(csv, { force: true });
    }
    const scale = Number((await waitFor("browser scale", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
    const main = await waitFor("browser window", 15_000, () =>
      topLevel(browser.pid).find((item) => item.owner === "0"));
    const views = () => children(main.hwnd).filter((item) => item.visible && item.className === "Zed::Window");
    // A restored profile lays the sidebar out narrow first, so a click as it
    // appears lands outside it. Wait for its size to hold for a second.
    let seen = "";
    let since = performance.now();
    const sidebar = await waitFor("sidebar", 10_000, () => {
      const found = views().find((item) => item.rect.right - item.rect.left < 300 * scale);
      const rect = found ? JSON.stringify(found.rect) : "";
      if (rect !== seen) {
        seen = rect;
        since = performance.now();
      }
      return found && performance.now() - since >= 1_000 ? found : undefined;
    });
    const click = (hwnd: string, x: number, y: number) =>
      ps("postclick", hwnd, Math.round(x * scale), Math.round(y * scale));
    const target = async (name: string) => {
      const found = await waitFor(name, 20_000, () => [...readLog(log).matchAll(new RegExp(
        `^ui: browser fixture ${name} ([\\d.]+) ([\\d.]+)`, "gm",
      ))].at(-1));
      return [Number(found[1]), Number(found[2])] as const;
    };
    // A prompt the first launch's thread hasn't made a top hit for.
    const prompt = phase === "ask"
      ? "Sign in to the local fixture with my saved login."
      : "Sign in to the fixture again.";
    click(sidebar.hwnd, 68, 156);
    const bar = await waitFor("command bar", 8_000, () =>
      views().find((view) => Math.abs(view.rect.right - view.rect.left - barWindowWidth(log, scale)) < 4));
    ps("postchars", bar.hwnd, prompt);
    await waitFor("the Ask result", 10_000, () => readLog(log).includes(`ui: suggestions for "${prompt}"`));
    ps("postkey", bar.hwnd, "down");
    ps("postkey", bar.hwnd, "enter");
    return { artifacts, log, toolLog, browser, main, scale, views, sidebar, click, target, stop };
  } catch (error) {
    await stop();
    throw error;
  }
}

/** The card and the room its shadow takes (tab_ask.rs). */
const PICKER_WIDTH = 664;

/**
 * The agent asks: the picker over its page and the card in its thread, and
 * nothing reaches the site. Approving needs Windows Hello, which needs a
 * person, so this launch stops at the card. Returns the login's vault ID.
 */
async function ask(theme: "light" | "dark", sidecar: string, profile: string): Promise<string> {
  const before = posts.length;
  const run = await launch(theme, sidecar, profile, "ask");
  try {
    await waitFor("the sign-in request", 30_000, () =>
      readLog(run.log).includes("ui: vault: asking the user to approve a sign-in"));
    // Ask opened the thread, so show the agent's tab for its picker.
    run.click(run.sidebar.hwnd, ...await run.target("agent-tab"));
    await run.target("vault-picker-sign-in");
    const picker = await waitFor("account picker", 8_000, () =>
      [...run.views(), ...topLevel(run.browser.pid)].find((item) =>
        Math.abs(item.rect.right - item.rect.left - PICKER_WIDTH * run.scale) < 6));
    ps("print", picker.hwnd, join(run.artifacts, `vault-picker-${theme}.png`));
    ps("print", run.main.hwnd, join(run.artifacts, `vault-page-${theme}.png`));
    run.click(run.sidebar.hwnd, ...await run.target("thread"));
    await run.target("vault-card-sign-in");
    ps("print", run.main.hwnd, join(run.artifacts, `vault-card-${theme}.png`));
    const accounts = readLog(run.toolLog).split("\n").find((line) => line.includes(`"list_accounts"`)) ?? "";
    const id = accounts.match(/\\"id\\":\\"([0-9a-f]+)\\"/)?.[1];
    record(`vault asks before anything fills (${theme})`, posts.length === before && id !== undefined,
      `${join(run.artifacts, `vault-picker-${theme}.png`)}, ${join(run.artifacts, `vault-card-${theme}.png`)}`);
    if (!id) throw new Error(`list_accounts gave no account ID: ${accounts}`);
    return id;
  } finally {
    await run.stop();
  }
}

type Run = Awaited<ReturnType<typeof launch>>;

/** Opens Settings from the command bar and saves both Agent access pages. */
async function agentPages(run: Run, theme: "light" | "dark") {
  const baseline = new Set(run.views().map((view) => view.hwnd));
  const before = readLog(run.log).length;
  run.click(run.sidebar.hwnd, 68, 156);
  const bar = await waitFor("command bar", 8_000, () =>
    run.views().find((view) => Math.abs(view.rect.right - view.rect.left - barWindowWidth(run.log, run.scale)) < 4));
  ps("postchars", bar.hwnd, "jaal://settings");
  ps("postkey", bar.hwnd, "enter");
  await waitFor("Settings", 10_000, () => readLog(run.log).slice(before).includes("ui: settings opened"));
  const settings = await waitFor("the settings view", 8_000, () =>
    run.views().find((view) => !baseline.has(view.hwnd) && view.hwnd !== bar.hwnd && view.rect.right - view.rect.left > 600 * run.scale));
  // Targets are logged in the view's own pixels; click the latest frame.
  const click = async (target: string, after: number) => {
    const line = await waitFor(target, 8_000, () => readLog(run.log).slice(after).split(/\r?\n/)
      .findLast((entry) => entry.startsWith(`ui: settings target ${target} `)));
    const [x0, y0, x1, y1] = line.split(" ").slice(-4).map(Number);
    ps("postclick", settings.hwnd, Math.floor((x0 + x1) / 2), Math.floor((y0 + y1) / 2));
  };
  const shots: string[] = [];
  for (const page of ["Access", "Activity"] as const) {
    const opened = readLog(run.log).length;
    await click("section-Passwords", before);
    await click(`run-Agent${page}`, opened);
    await waitFor(`Agent ${page.toLowerCase()}`, 8_000, () =>
      readLog(run.log).slice(opened).includes(`ui: settings target vault-${page} `));
    await sleep(300);
    const file = join(run.artifacts, `vault-agent-${page.toLowerCase()}-${theme}.png`);
    ps("print", run.main.hwnd, file);
    shots.push(file);
  }
  record(`Settings shows agent access and activity (${theme})`, true, shots.join(", "));
}

/**
 * The same login set to "Always allow" in Settings › Agent access, as the
 * user would: the agent's sign_in fills and submits with no prompt.
 */
async function allowed(theme: "light" | "dark", sidecar: string, profile: string, id: string) {
  writeFileSync(join(profile, "Default", "jaal-vault.json"),
    JSON.stringify({ policies: { [id]: "always_allow" }, grants: [] }));
  const before = posts.length;
  const run = await launch(theme, sidecar, profile, "allowed");
  try {
    await waitFor("the agent's sign_in", 30_000, () => /"sign_in"/.test(readLog(run.toolLog)));
    const status = readLog(run.toolLog).match(/"sign_in".*?\\"status\\":\\"(\w+)\\"/)?.[1];
    if (status === "locked") {
      console.log(`SKIP vault fills the page itself (${theme}): Windows locked the vault first; unlock the laptop and rerun`);
    } else {
      await waitFor("the engine's form POST", 20_000, () => posts.length > before);
      const shows = signInShows.length;
      const sent = posts[before];
      record(`vault fills the page itself (${theme})`,
        sent.get("username") === USER && sent.get("password") === SECRET && status === "signed_in",
        `the fixture's form POST carried the saved login; sign_in said ${status}`);
      // The agent clicks back to the form it filled. The back/forward cache
      // would restore it with the password in the field, unsealed.
      await waitFor("the agent's click back", 30_000, () => readLog(run.toolLog).includes(`"act"`));
      const back = await waitFor("the sign-in page to show again", 10_000, () => signInShows.length > shows && signInShows.slice(shows))
        .catch((): boolean[] => []);
      const reloaded = back.length > 0 && !back.includes(true);
      record(`Back loads the filled form again instead of restoring it (${theme})`, reloaded,
        back.length ? `pageshow persisted: ${back.join(", ")}` : "the sign-in page never showed again");
    }
    await waitFor("the agent's reads", 30_000, () => readLog(run.toolLog).includes(`"screenshot"`));
    const leaked = [
      ...leaks(profile, run.log, run.toolLog),
      ...leaks(profile, run.log.replace("-allowed", "-ask"), run.toolLog.replace("-allowed", "-ask")),
    ];
    record(`no tool result or log holds the password (${theme})`, leaked.length === 0,
      leaked.length ? `found in ${[...new Set(leaked)].join(", ")}` : run.toolLog);
    await agentPages(run, theme);
  } finally {
    await run.stop();
  }
}

try {
  const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(REPO, "target", "release", "jaal-ai.exe");
  if (!existsSync(sidecar)) {
    const build = Bun.spawn([process.execPath, "run", "build:ai"], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  for (const theme of ["light", "dark"] as const) {
    const profile = profileDir(`engine-vault-${theme}`, "check");
    await allowed(theme, sidecar, profile, await ask(theme, sidecar, profile));
  }
} catch (error) {
  record("vault sign-in", false, String(error));
} finally {
  fixture.stop(true);
}
process.exit(finish());
