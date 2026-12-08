// An agent signs in to a loopback login page with a saved login, in each
// theme. The fake provider lists accounts and calls sign_in; the user
// approves on the thread's card; the engine fills the form itself. The
// check proves the password reaches the page's form POST and no tool
// result, UI log, AI store or vault log.
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, SKIP_SETUP, children, finish, inBackground, profileDir, ps, readLog, record,
  stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const SECRET = `vault-${crypto.randomUUID().slice(0, 8)}-Pw!`;
const USER = "ada@example.com";
const posts: URLSearchParams[] = [];
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request): Promise<Response> {
    const path = new URL(request.url).pathname;
    if (request.method === "POST" && path === "/session") {
      posts.push(new URLSearchParams(await request.text()));
      return new Response(null, { status: 303, headers: { location: "/home" } });
    }
    const page = path === "/home"
      ? `<title>Fixture home</title><h1>Signed in to the fixture</h1>`
      : `<title>Fixture sign-in</title>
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

async function journey(theme: "light" | "dark", sidecar: string) {
  const profile = profileDir(`vault-${theme}`, "check");
  const artifacts = join(profile, "..");
  const log = join(artifacts, `vault-${theme}.log`);
  const toolLog = join(artifacts, `vault-tools-${theme}.jsonl`);
  const roots = join(artifacts, "import-roots");
  const csv = join(artifacts, "fixture-passwords.csv");
  mkdirSync(roots, { recursive: true });
  writeFileSync(csv, `name,url,username,password\nfixture,${origin}/login,${USER},${SECRET}\n`);
  const before = posts.length;
  rmSync(log, { force: true });
  rmSync(toolLog, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, SKIP_SETUP, ...inBackground()], {
    env: {
      ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar,
      JAAL_UI_URL: "about:blank", JAAL_UI_THEME: theme, JAAL_UI_LOG: log,
      JAAL_AI_BROWSER_FIXTURE_URL: `${origin}/login`, JAAL_AI_VAULT_FIXTURE: toolLog,
      JAAL_UI_IMPORT: JSON.stringify([{ passwords_csv: csv }]), JAAL_IMPORT_ROOTS: roots,
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `vault ${theme}`);
  try {
    await waitFor("the saved login import", 30_000, () => readLog(log).includes("ui: import steps done"));
    rmSync(csv, { force: true });
    const scale = Number((await waitFor("browser scale", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
    const main = await waitFor("browser window", 15_000, () =>
      topLevel(browser.pid).find((item) => item.owner === "0"));
    const views = () => children(main.hwnd).filter((item) => item.visible && item.className === "Zed::Window");
    const sidebar = await waitFor("sidebar", 10_000, () =>
      views().find((item) => item.rect.right - item.rect.left < 300 * scale));
    const click = (hwnd: string, x: number, y: number) =>
      ps("postclick", hwnd, Math.round(x * scale), Math.round(y * scale));
    const target = async (name: string) => {
      const found = await waitFor(name, 20_000, () => [...readLog(log).matchAll(new RegExp(
        `^ui: browser fixture ${name} ([\\d.]+) ([\\d.]+)`, "gm",
      ))].at(-1));
      return [Number(found[1]), Number(found[2])] as const;
    };
    const prompt = "Sign in to the local fixture with my saved login.";
    click(sidebar.hwnd, 68, 156);
    const bar = await waitFor("command bar", 8_000, () =>
      views().find((view) => Math.abs(view.rect.right - view.rect.left - 876 * scale) < 4));
    ps("postchars", bar.hwnd, prompt);
    await waitFor("the Ask result", 10_000, () => readLog(log).includes(`ui: suggestions for "${prompt}"`));
    ps("postkey", bar.hwnd, "down");
    ps("postkey", bar.hwnd, "enter");
    await waitFor("the sign-in request", 30_000, () =>
      readLog(log).includes("ui: vault: asking the user to approve a sign-in"));

    // The picker over the page, then the same request as the thread's card.
    await target("vault-picker-sign-in");
    const picker = await waitFor("account picker", 8_000, () =>
      [...views(), ...topLevel(browser.pid)].find((item) =>
        Math.abs(item.rect.right - item.rect.left - 384 * scale) < 6));
    const pickerShot = join(artifacts, `vault-picker-${theme}.png`);
    ps("print", picker.hwnd, pickerShot);
    const pageShot = join(artifacts, `vault-page-${theme}.png`);
    ps("print", main.hwnd, pageShot);
    click(sidebar.hwnd, ...await target("thread"));
    const approve = await target("vault-card-sign-in");
    const thread = await waitFor("thread view", 8_000, () =>
      views().find((view) => view.hwnd !== sidebar.hwnd && view.rect.right - view.rect.left > 300 * scale));
    const cardShot = join(artifacts, `vault-card-${theme}.png`);
    ps("print", main.hwnd, cardShot);
    if (posts.length !== before) throw new Error("The fixture got a sign-in before the user approved");
    click(thread.hwnd, ...approve);

    await waitFor("the engine's form POST", 20_000, () => posts.length > before);
    const sent = posts[before];
    record(`vault fills the page itself (${theme})`,
      sent.get("username") === USER && sent.get("password") === SECRET,
      "the fixture's form POST carried the saved login");
    await waitFor("the agent's reads", 30_000, () => readLog(toolLog).includes(`"screenshot"`));
    const tools = readLog(toolLog);
    record(`vault reports only a status (${theme})`,
      /"sign_in".*signed_in/.test(tools) && !/"sign_in".*password/i.test(tools),
      toolLog);
    const leaked = leaks(profile, log, toolLog);
    record(`no tool result or log holds the password (${theme})`, leaked.length === 0,
      leaked.length ? `found in ${leaked.join(", ")}` : `${pickerShot}, ${cardShot}`);
  } finally {
    rmSync(csv, { force: true });
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(REPO, "target", "release", "jaal-ai.exe");
  if (!existsSync(sidecar)) {
    const build = Bun.spawn([process.execPath, "run", "build:ai"], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  await journey("light", sidecar);
  await journey("dark", sidecar);
} catch (error) {
  record("vault sign-in", false, String(error));
} finally {
  fixture.stop(true);
}
process.exit(finish());
