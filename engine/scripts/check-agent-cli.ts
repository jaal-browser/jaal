// The `jaal` command an outside agent runs. On an installed release
// (JAAL_ENGINE_OUT is <install>\current) it checks that a new terminal finds
// `jaal` as the install's copy of current\jaal-cli.exe, not Velopack's root
// jaal.exe. Then it pairs through the card, runs
// `jaal status`, lists and calls each MCP mode's tools through `jaal mcp`,
// the way `claude mcp add jaal -- jaal mcp` runs it, fills a page field with a
// `jaal secret` the replies never show, and takes one `jaal exec` task through
// every `jaal session` command. A second, read-only client's script waits on
// the approval card, which is saved before the check refuses it.
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { jsonLines, line, type Frame } from "../../ai/jsonl";
import {
  EXE, OUT, children, finish, fixtureCert, inBackground, profileDir, ps, readLog, record, stopTree, topLevel,
  waitFor, watchForeground,
} from "./accept";
import { REPO, run } from "./lib";

const shipped = join(OUT, "jaal-cli.exe");
const installed = existsSync(join(dirname(OUT), "Update.exe"));
const release = process.env.JAAL_CARGO_RELEASE_DIR ?? join(REPO, "target", "release");
let cli = join(release, "jaal.exe");
const sidecar = process.env.JAAL_AI_EXECUTABLE ??
  (existsSync(join(OUT, "jaal-ai.exe")) ? join(OUT, "jaal-ai.exe") : join(release, "jaal-ai.exe"));
// engine-windows.yml packs the command only once the engine batch adds
// --cli there, so a full engine build's install has none to check yet.
if (installed && !existsSync(shipped)) {
  console.log(`SKIP agent CLI: ${OUT} ships no jaal-cli.exe`);
  process.exit(0);
}
const profile = profileDir("engine-agent-cli", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });
// The fixture suffix gives this browser its own pipe, so the check never
// reaches a jaal the developer has open. The conversation ID is the one an
// agent would give, so `jaal mcp` and the commands share their sessions.
const env = { ...process.env, JAAL_A5_FIXTURE: crypto.randomUUID().slice(0, 18), JAAL_CONVERSATION: "check" };

/** The PATH a terminal opened now gets: the machine's, then the user's. */
function newTerminalPath(): string {
  const value = (key: string) => {
    const out = run(["reg", "query", key, "/v", "Path"], REPO, { allowFail: true }).out;
    return /\bPath\s+REG_(?:EXPAND_)?SZ\s+(.*)$/im.exec(out)?.[1].trim() ?? "";
  };
  const machine = value("HKLM\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment");
  const expand = (path: string) => path.replace(/%([^%]+)%/g, (whole, name: string) => process.env[name] ?? whole);
  return expand(`${machine};${value("HKCU\\Environment")}`);
}

function checkInstall() {
  if (!installed) {
    console.log(`SKIP jaal on the PATH: ${OUT} is not a Velopack install; using ${cli}`);
    return;
  }
  // Windows names it Path; a second PATH key would lose to the inherited one.
  const inherited = Object.fromEntries(Object.entries(process.env).filter(([key]) => key.toUpperCase() !== "PATH"));
  const path = newTerminalPath();
  const where = Bun.spawnSync(["where.exe", "jaal"], { env: { ...inherited, Path: path }, stdout: "pipe", stderr: "pipe" });
  const found = where.stdout.toString().split(/\r?\n/)[0]?.trim() ?? "";
  if (!found || !existsSync(shipped) || !readFileSync(found).equals(readFileSync(shipped))) {
    throw new Error(`A new terminal resolves jaal to ${found || "nothing"}, not a copy of ${shipped}. Path: ${path}`);
  }
  cli = found;
  record("jaal on the PATH", true, `a new terminal runs ${found}`);
}

async function commandIn(conversation: string, ...args: string[]) {
  const child = Bun.spawn([cli, ...args], {
    env: { ...env, JAAL_CONVERSATION: conversation }, stdout: "pipe", stderr: "pipe",
  });
  const [code, stdout, stderr] = await Promise.all([
    child.exited, new Response(child.stdout).text(), new Response(child.stderr).text(),
  ]);
  return { code, stdout, stderr };
}
const command = (...args: string[]) => commandIn("check", ...args);

async function mcp(flags: string[], check: (names: string[], call: (name: string, args: Frame) => Promise<Frame>) => Promise<string>) {
  const server = Bun.spawn([cli, "mcp", ...flags], { env, stdin: "pipe", stdout: "pipe", stderr: "inherit" });
  const pending = new Map<number, (frame: Frame) => void>();
  let id = 0;
  const drain = (async () => {
    const decode = jsonLines((response) => {
      pending.get(response.id)?.(response);
      pending.delete(response.id);
    });
    for await (const bytes of server.stdout) decode(bytes);
  })();
  const rpc = async (method: string, params?: Frame) => {
    const requestId = ++id;
    const response = new Promise<Frame>((resolve) => pending.set(requestId, resolve));
    server.stdin.write(line({ jsonrpc: "2.0", id: requestId, method, params }));
    server.stdin.flush();
    const frame = await Promise.race([response, drain.then(() => { throw new Error("jaal mcp exited"); })]);
    if (frame.error) throw new Error(JSON.stringify(frame.error));
    return frame.result;
  };
  try {
    await rpc("initialize", {
      protocolVersion: "2025-03-26", capabilities: {}, clientInfo: { name: "check-agent-cli", version: "1" },
    });
    server.stdin.write(line({ jsonrpc: "2.0", method: "notifications/initialized" }));
    const names = (await rpc("tools/list")).tools.map((tool: { name: string }) => tool.name);
    record(["jaal mcp", ...flags].join(" "), true, await check(names, (name, args) => rpc("tools/call", { name, arguments: args })));
  } finally {
    server.stdin.end();
    if (server.exitCode === null) server.kill();
    await server.exited;
  }
}

async function mcpModes() {
  await mcp(["--fixed"], async (names, call) => {
    for (const name of ["tabs", "open", "snapshot", "act", "read", "find"]) {
      if (!names.includes(name)) throw new Error(`jaal mcp --fixed lists no ${name} tool: ${names.join(", ")}`);
    }
    const result = await call("tabs", { title: "List tabs" });
    if (result.isError) throw new Error(`tabs failed: ${result.content[0].text}`);
    JSON.parse(result.content[0].text);
    return `${names.length} tools; tabs returned ${result.content[0].text.slice(0, 80)}`;
  });
  await mcp([], async (names, call) => {
    if (names.join() !== "browser_profiles,repl,exec,memory_search") throw new Error(`jaal mcp lists ${names.join(", ")}`);
    const [profile] = JSON.parse((await call("browser_profiles", {})).content[0].text);
    const sum = await call("repl", { code: "var kept = 41; kept + 1", profile_id: profile.profile_id });
    const kept = await call("repl", { code: "kept" });
    if (sum.content[0].text !== "42" || kept.content[0].text !== "41") throw new Error(`repl returned ${JSON.stringify([sum, kept])}`);
    const refused = await call("repl", { code: "1", profile_id: "Default" });
    if (!refused.isError) throw new Error("repl ran in the user's own profile");
    return `${names.length} tools; repl keeps its bindings in ${profile.name}`;
  });
  await mcp(["--memory"], async (names, call) => {
    const memory = await call("memory_search", { queries: ["mugs"] });
    const history = await call("history_search", { queries: ["mugs"] });
    if (memory.isError || !history.isError) throw new Error(`Memory said ${JSON.stringify([memory, history])}`);
    return `${names.length} tools; history is refused without its grant`;
  });
}

/** Runs `jaal` and fails unless it exits with `code`. */
async function expect(code: number, ...args: string[]) {
  const result = await command(...args);
  if (result.code !== code) {
    throw new Error(`jaal ${args.join(" ")} exited ${result.code}, not ${code}: ${result.stderr || result.stdout}`);
  }
  return result;
}

const json = async (...args: string[]) => JSON.parse((await expect(0, ...args)).stdout);

/** Another conversation on the same pairing sees none of this one's sessions. */
async function separate() {
  const [mine] = await json("session", "list");
  const other = (...args: string[]) => commandIn("another", ...args);
  const list = await other("session", "list");
  if (list.code || JSON.parse(list.stdout).length) throw new Error(`Another conversation lists ${list.stdout || list.stderr}`);
  for (const verb of ["inspect", "stop", "archive"]) {
    const refused = await other("session", verb, mine.id);
    if (refused.code !== 1 || !refused.stderr.includes("Unknown outside session")) {
      throw new Error(`Another conversation could ${verb} a session: ${refused.stdout || refused.stderr}`);
    }
  }
  if ((await json("session", "list"))[0]?.id !== mine.id) throw new Error("The first conversation lost its session");
  record("sessions per conversation", true, "another conversation can't list, inspect, stop or archive them");
}

const SECRET = `key-${crypto.randomUUID().slice(0, 8)}/&"x"`;
const typed: string[] = [];
const passwords: string[] = [];
const scriptedPasswords: string[] = [];
// The page tells its server what was typed, and shows it back in plain text
// and in two encodings. It asks with a GET, because jaal holds an agent's POST
// for the user.
function fixturePage(request: Request): Response {
  const value = request.headers.get("x-typed");
  if (value !== null) {
    const path = new URL(request.url).pathname;
    const inputs = path === "/password" ? passwords : path === "/scripted" ? scriptedPasswords : typed;
    inputs.push(atob(value));
    return new Response(null, { status: 204 });
  }
  return new Response(`<!doctype html><title>Secret fixture</title>
    <label>Key <input id="key"></label>
    <label>Password <input id="pass" type="password"></label>
    <label>Confirm password <input id="repeat" type="password"></label>
    <button id="echo">Nothing typed</button>
    <script>
    pass.oninput = () => fetch("/password", { headers: { "x-typed": btoa(pass.value) } });
    repeat.oninput = () => fetch("/scripted", { headers: { "x-typed": btoa(repeat.value) } });
    key.oninput = () => {
      fetch("/typed", { headers: { "x-typed": btoa(key.value) } });
      echo.textContent = [key.value, btoa(key.value), encodeURIComponent(key.value)].join(" ");
    };</script>`, { headers: { "content-type": "text/html; charset=utf-8" } });
}
const fixture = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: fixturePage });
// A secret fills only on an https page on the usual port whose host is the
// one it was set for, so the field the secret fills is served here, under a
// host the browser maps to this server.
const SECRET_HOST = "jaal-fixture.test";
const certDir = `${profile}-cert`;
mkdirSync(certDir, { recursive: true });
const { cert, key, fingerprint } = fixtureCert(certDir, "agent-cli", [SECRET_HOST]);
const secure = Bun.serve({ hostname: "127.0.0.1", port: 0, tls: { cert, key }, fetch: fixturePage });

/** A value set on standard input fills a field the agent can't read back. */
async function secrets() {
  const replies: string[] = [];
  const say = async (code: number, ...args: string[]) => {
    const result = await expect(code, ...args);
    replies.push(result.stdout, result.stderr);
    return result;
  };
  const set = Bun.spawn([cli, "secret", "set", "FIXTURE_KEY", "--host", SECRET_HOST], {
    env, stdin: new Blob([`${SECRET}\r\n`]), stdout: "pipe", stderr: "pipe",
  });
  if (await set.exited) throw new Error(`jaal secret set failed: ${await new Response(set.stderr).text()}`);
  const misuse = await say(1, "secret", "set", "FIXTURE_KEY", SECRET);
  if (!misuse.stderr.includes("standard input")) throw new Error(`A value as an argument got ${misuse.stderr}`);
  const listed = JSON.parse((await say(0, "secret", "list")).stdout);
  if (listed.length !== 1 || listed[0].name !== "FIXTURE_KEY") throw new Error(`secret list returned ${JSON.stringify(listed)}`);

  const opened = JSON.parse((await say(0, "open", `https://${SECRET_HOST}/`)).stdout);
  const ref = (name: string) => {
    const found = opened.nodes.find((node: Frame) => node.role === "textbox" && node.name === name);
    if (!found) throw new Error(`The fixture has no ${name} field: ${JSON.stringify(opened).slice(0, 400)}`);
    return found.ref as string;
  };
  const fill = (name: string) =>
    JSON.stringify([{ type: "fill", ref: ref(name), text: { secret: "FIXTURE_KEY" } }]);
  const acted = await say(0, "act", opened.tab, fill("Key"));
  await waitFor(`the value on the page after ${acted.stdout.slice(0, 400)}`, 5_000, () => typed.includes(SECRET));
  const after = await say(0, "snapshot", opened.tab);
  if (!`${acted.stdout}${after.stdout}`.includes("[secret FIXTURE_KEY]")) {
    throw new Error(`The page's echo is missing: ${after.stdout.slice(0, 400)}`);
  }
  const read = await say(1, "read", opened.tab);
  if (!read.stderr.includes("sealed")) throw new Error(`read on a filled tab said ${read.stderr}`);
  await say(1, "screenshot", opened.tab);
  const plain = JSON.stringify([{ type: "fill", ref: ref("Password"), text: "plain text" }]);
  const password = await say(1, "act", opened.tab, plain);
  if (!password.stderr.includes("Use sign_in") || passwords.length) {
    throw new Error(`A plain password fill said ${password.stderr}`);
  }
  await say(0, "act", opened.tab, fill("Password"));
  await waitFor("a host-bound secret in the password field", 5_000, () => passwords.includes(SECRET));
  await say(1, "read", opened.tab);
  await say(1, "screenshot", opened.tab);
  const scriptFill = (text: string) => `tab("${opened.tab}").fill({ ${ref("Confirm password")}: ${text} })`;
  const scripted = await say(1, "repl", scriptFill('"plain text"'));
  if (!scripted.stderr.includes("Use sign_in") || scriptedPasswords.length) {
    throw new Error(`A plain password fill in repl said ${scripted.stderr}`);
  }
  await say(0, "repl", scriptFill('secret("FIXTURE_KEY")'));
  await waitFor("a host-bound secret from repl in the password field", 5_000, () => scriptedPasswords.includes(SECRET));
  await say(1, "read", opened.tab);
  await say(1, "screenshot", opened.tab);
  const echoed = await say(0, "repl", `tab("${opened.tab}").snapshot()`);
  if (!echoed.stdout.includes("[secret FIXTURE_KEY]")) throw new Error(`repl hid nothing: ${echoed.stdout.slice(0, 400)}`);
  await say(1, "repl", 'String(secret("FIXTURE_KEY"))');
  const elsewhere = await say(1, "repl", 'fetch("https://api.example.com/", { headers: { A: secret("FIXTURE_KEY") } })');
  if (!elsewhere.stderr.includes("another host")) throw new Error(`fetch to another host said ${elsewhere.stderr}`);
  const free = Bun.spawn([cli, "secret", "set", "FREE_KEY"], {
    env, stdin: new Blob([`${SECRET}\r\n`]), stdout: "pipe", stderr: "pipe",
  });
  if (await free.exited) throw new Error(`jaal secret set failed: ${await new Response(free.stderr).text()}`);
  const unbound = await say(1, "act", opened.tab, JSON.stringify([{ type: "fill", ref: ref("Key"), text: { secret: "FREE_KEY" } }]));
  if (!unbound.stderr.includes("--host")) throw new Error(`A secret without a host filled, or said ${unbound.stderr}`);
  const unboundFetch = await say(1, "repl", 'fetch("https://api.example.com/", { headers: { A: secret("FREE_KEY") } })');
  if (!unboundFetch.stderr.includes("has no host")) throw new Error(`fetch with an unbound secret said ${unboundFetch.stderr}`);
  await say(0, "secret", "clear", "FREE_KEY");
  await say(0, "secret", "clear", "FIXTURE_KEY");
  const gone = await say(1, "act", opened.tab, fill("Key"));
  if (!gone.stderr.includes("No secret has this name")) throw new Error(`A cleared secret said ${gone.stderr}`);

  const forms = [SECRET, btoa(SECRET), encodeURIComponent(SECRET), JSON.stringify(SECRET).slice(1, -1)];
  const holds = (text: string) => forms.some((form) => text.includes(form));
  if (holds(replies.join("\n"))) throw new Error("A reply carried the secret's value");
  const written = readdirSync(profile, { recursive: true, encoding: "utf8" })
    .filter((path) => /jaal/i.test(path)).map((path) => join(profile, path));
  const leaks = [log, ...written].filter((path) => {
    try {
      return holds(readFileSync(path, "latin1"));
    } catch {
      return false; // A folder.
    }
  });
  if (leaks.length) throw new Error(`The secret's value is in ${leaks.join(", ")}`);
  record("jaal secret", true, `fills a field; out of ${replies.length / 2} replies, the log and ${written.length} jaal files`);
}

/** Bindings stay from one `jaal repl` to the next and end with the session. */
async function repl() {
  // Engines before ABI 1.31 lease one tab per site, and the secrets check still
  // holds its page.
  await expect(0, "repl", `const page = openTab("http://127.0.0.1:${fixture.port}/"); let calls = 1;`);
  const listed = await json("repl", "calls += 1; JSON.stringify({ calls, open: listBrowserTabs().map(({ id, title }) => [id === page.id, title]) })");
  if (listed.calls !== 2 || !listed.open.some(([mine, title]: [boolean, string]) => mine && title === "Secret fixture")) {
    throw new Error(`repl kept ${JSON.stringify(listed)}`);
  }
  const [{ id }] = await json("session", "list");
  if ((await expect(0, "repl", "--session", id, "calls")).stdout.trim() !== "2") throw new Error("--session lost the bindings");
  const stuck = await expect(1, "repl", "while (true) {}");
  if (!stuck.stderr.includes("250 ms")) throw new Error(`A stuck script said ${stuck.stderr}`);
  if ((await expect(0, "repl", "calls")).stdout.trim() !== "2") throw new Error("A stuck script took the bindings");
  await expect(0, "session", "stop", id);
  await expect(1, "repl", "--session", id, "calls");
  const fresh = await expect(1, "repl", "calls");
  if (!fresh.stderr.includes("calls")) throw new Error(`A new session said ${fresh.stderr}`);
  record("jaal repl", true, "bindings last until the session stops");
}

/** One delegated task, from a timeout through queue, resume and archive. */
async function sessions() {
  const [driven] = await json("session", "list");
  await expect(1, "exec", "While tabs are driven");
  await expect(0, "session", "stop", driven.id);

  const early = await expect(2, "exec", "Fixture task", "--timeout", "1", "--title", "Fixture title");
  if (!early.stderr.includes("still running")) throw new Error(`exec --timeout said ${early.stderr}`);
  const [{ id, status }] = await json("session", "list");
  if (id === driven.id || status !== "running") throw new Error(`The timed-out task is ${status}`);
  const { title } = await json("status");
  if (title !== "Fixture title") throw new Error(`jaal status names the conversation ${title}`);
  record("jaal exec --timeout", true, "exits 2 and leaves the task running");

  if ((await json("session", "queue", id, "Then this")).queued !== 1) throw new Error("The message was not queued");
  // The queued message's own run replaces the first, so wait for that one.
  let followed = await json("session", "inspect", id);
  for (const end = Date.now() + 40_000; followed.queued || followed.status === "running";) {
    if (Date.now() > end) throw new Error(`The queued message never ran: ${JSON.stringify(followed).slice(0, 300)}`);
    await Bun.sleep(500);
    followed = await json("session", "inspect", id);
  }
  if (!followed.text) throw new Error("The queued message has no reply");

  const resumed = await json("session", "resume", id, "And this", "--json");
  if (resumed.session !== id || resumed.status !== "completed" || resumed.text !== followed.text) {
    throw new Error(`resume returned ${JSON.stringify(resumed).slice(0, 300)}, not this run's reply alone`);
  }
  const plain = await expect(0, "exec", "One more", "--session", id);
  if (plain.stdout.trim() !== followed.text.trim()) throw new Error(`exec printed ${plain.stdout.slice(0, 200)}`);
  record("jaal session queue and resume", true, "each reply is its own run's");

  // A stopped session takes a new task at once.
  await expect(2, "exec", "Stop this", "--session", id, "--timeout", "1");
  await expect(0, "session", "stop", id);
  if ((await json("session", "inspect", id)).status !== "interrupted") throw new Error("The stopped task isn't interrupted");
  await expect(0, "exec", "Do this instead", "--session", id);
  record("jaal session stop", true, "the next task starts at once");

  await expect(1, "exec", "Not mine", "--session", crypto.randomUUID());
  await expect(0, "session", "archive", id);
  await expect(1, "session", "inspect", id);
  record("jaal session archive", true, "the archived session is out of reach");
}

type Window = { hwnd: string };

/**
 * A client paired read-only asks before each script, and the card shows the
 * script whole. jaal knows a client by its executable's path, so a copy of
 * the command is a second client.
 */
async function scriptCard(main: Window, sidebar: Window, scale: number) {
  const reader = join(profile, "..", "reader", "jaal.exe");
  mkdirSync(dirname(reader), { recursive: true });
  copyFileSync(cli, reader);
  const call = async (...args: string[]) => {
    const child = Bun.spawn([reader, ...args], { env, stdout: "pipe", stderr: "pipe" });
    const [code, stderr] = await Promise.all([child.exited, new Response(child.stderr).text()]);
    return { code, stderr };
  };
  const target = async (name: string, after: number) => {
    const found = await waitFor(name, 15_000, () => [...readLog(log).slice(after).matchAll(
      new RegExp(`^ui: browser fixture ${name} ([\\d.]+) ([\\d.]+)`, "gm"))].at(-1));
    return () => ps("postclick", sidebar.hwnd, Math.round(Number(found[1]) * scale), Math.round(Number(found[2]) * scale));
  };
  let before = readLog(log).length;
  const paired = call("status");
  (await target("pair-read", before))();
  const pairing = await paired;
  if (!pairing.stderr.includes("Pairing approved")) throw new Error(`The reader could not pair: ${pairing.stderr}`);
  const script = [
    "const page = openTab(\"https://example.com/\");",
    'const rows = page.snapshot().split("\\n").filter((row) => row.includes("link"));',
    "for (const row of rows.slice(0, 3)) {",
    "\tconsole.log(row.trim());",
    "}",
    "rows.length",
  ].join("\n");
  before = readLog(log).length;
  const asked = call("repl", script);
  const refuse = await target("task-refuse", before);
  await Bun.sleep(300);
  const shot = join(profile, "..", "repl-card.png");
  ps("print", main.hwnd, shot);
  refuse();
  const refused = await asked;
  if (refused.code === 0 || !refused.stderr.includes("Outside task refused in jaal")) {
    throw new Error(`The refused script said ${refused.stderr}`);
  }
  record("jaal repl asks a read-only client first", true, shot);
}

async function main() {
  checkInstall();
  if (!existsSync(cli) || !existsSync(sidecar)) throw new Error(`Build jaal-cli and jaal-ai first (${cli}, ${sidecar})`);
  mkdirSync(profile, { recursive: true });
  const browser = Bun.spawn([
    EXE, `--user-data-dir=${profile}`,
    `--host-resolver-rules=MAP ${SECRET_HOST} 127.0.0.1:${secure.port}`,
    `--ignore-certificate-errors-spki-list=${fingerprint}`, ...inBackground(),
  ], {
    env: {
      ...env, JAAL_UI_LOG: log, JAAL_UI_URL: "about:blank", JAAL_AI_PROVIDER: "fake",
      JAAL_AI_EXECUTABLE: sidecar,
      // When this is set, jaal logs where the card's buttons are. While it is
      // empty, the fake provider replays its recorded reply.
      JAAL_AI_BROWSER_FIXTURE_URL: "",
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, "agent CLI");
  try {
    const main = await waitFor("main browser window", 20_000, () =>
      topLevel(browser.pid).find((item) => item.owner === "0"));
    const scale = Number((await waitFor("browser scale", 20_000, () =>
      readLog(log).match(/scale: ([\d.]+)/)))[1]);
    const sidebar = await waitFor("sidebar", 10_000, () => children(main.hwnd)
      .find((view) => view.visible && view.className === "Zed::Window" && view.rect.right - view.rect.left < 300 * scale));
    // The first call from a new client opens the pairing card and waits for
    // it. A call that comes before the pipe is up fails at once; retry it.
    for (let attempt = 1; ; attempt++) {
      let early: Awaited<ReturnType<typeof command>> | undefined;
      const pair = command("status").then((result) => (early = result));
      const seen = await waitFor("pairing card", 15_000, () =>
        early ?? readLog(log).match(/^ui: browser fixture pair-allow ([\d.]+) ([\d.]+)/m));
      if (!Array.isArray(seen)) {
        if (!seen.stderr.includes("Could not connect") || attempt === 5) {
          throw new Error(`jaal status before pairing: ${seen.stderr || seen.stdout}`);
        }
        await Bun.sleep(1000);
        continue;
      }
      ps("postclick", sidebar.hwnd, Math.round(Number(seen[1]) * scale), Math.round(Number(seen[2]) * scale));
      const approved = await pair;
      if (!approved.stderr.includes("Pairing approved")) throw new Error(`Pairing failed: ${approved.stderr}`);
      break;
    }
    const status = await command("status");
    if (status.code) throw new Error(`jaal status failed: ${status.stderr}`);
    const value = JSON.parse(status.stdout);
    if (value.profile !== "Agent") throw new Error(`jaal status names profile ${value.profile}`);
    record("jaal status", true, status.stdout.trim().slice(0, 120));
    await mcpModes();
    await separate();
    await secrets();
    await repl();
    await scriptCard(main, sidebar, scale);
    await sessions();
  } finally {
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    await fixture.stop(true);
    await secure.stop(true);
    foreground();
  }
}

try {
  await main();
} catch (error) {
  record("agent CLI", false, String(error));
}
process.exit(finish());
