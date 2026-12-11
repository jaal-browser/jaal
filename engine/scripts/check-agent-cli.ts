// The `jaal` command an outside agent runs. On an installed release
// (JAAL_ENGINE_OUT is <install>\current) it checks that a new terminal finds
// `jaal` as the install's copy of current\jaal-cli.exe, not Velopack's root
// jaal.exe. Then it pairs through the card, runs
// `jaal status`, lists the MCP tools and calls `tabs` through `jaal mcp`,
// the way `claude mcp add jaal -- jaal mcp` runs it, and takes one `jaal exec`
// task through every `jaal session` command.
import { existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { jsonLines, line, type Frame } from "../../ai/jsonl";
import {
  EXE, OUT, children, finish, inBackground, profileDir, ps, readLog, record, stopTree, topLevel,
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

async function mcp() {
  const server = Bun.spawn([cli, "mcp"], { env, stdin: "pipe", stdout: "pipe", stderr: "inherit" });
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
    for (const name of ["tabs", "open", "snapshot", "act", "read", "find"]) {
      if (!names.includes(name)) throw new Error(`jaal mcp lists no ${name} tool: ${names.join(", ")}`);
    }
    const result = await rpc("tools/call", { name: "tabs", arguments: { title: "List tabs" } });
    if (result.isError) throw new Error(`tabs failed: ${result.content[0].text}`);
    JSON.parse(result.content[0].text);
    record("jaal mcp", true, `${names.length} tools; tabs returned ${result.content[0].text.slice(0, 80)}`);
  } finally {
    server.stdin.end();
    if (server.exitCode === null) server.kill();
    await server.exited;
  }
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

async function main() {
  checkInstall();
  if (!existsSync(cli) || !existsSync(sidecar)) throw new Error(`Build jaal-cli and jaal-ai first (${cli}, ${sidecar})`);
  mkdirSync(profile, { recursive: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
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
    await mcp();
    await separate();
    await sessions();
  } finally {
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  await main();
} catch (error) {
  record("agent CLI", false, String(error));
}
process.exit(finish());
