// The `jaal` command an outside agent runs. On an installed release
// (JAAL_ENGINE_OUT is <install>\current) it checks that a new terminal finds
// `jaal` as the install's copy of current\jaal-cli.exe, not Velopack's root
// jaal.exe. Then it pairs through the card, runs
// `jaal status`, and lists the MCP tools and calls `tabs` through `jaal mcp`,
// the way `claude mcp add jaal -- jaal mcp` runs it.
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
const fixture = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  fetch: () => new Response("<!doctype html><title>Agent CLI fixture</title><main>Agent CLI fixture</main>", {
    headers: { "content-type": "text/html" },
  }),
});
// The fixture suffix gives this browser its own pipe, so the check never
// reaches a jaal the developer has open.
const env = { ...process.env, JAAL_A5_FIXTURE: crypto.randomUUID().slice(0, 18) };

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

async function command(...args: string[]) {
  const child = Bun.spawn([cli, ...args], { env, stdout: "pipe", stderr: "pipe" });
  const [code, stdout, stderr] = await Promise.all([
    child.exited, new Response(child.stdout).text(), new Response(child.stderr).text(),
  ]);
  return { code, stdout, stderr };
}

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

async function main() {
  checkInstall();
  if (!existsSync(cli) || !existsSync(sidecar)) throw new Error(`Build jaal-cli and jaal-ai first (${cli}, ${sidecar})`);
  mkdirSync(profile, { recursive: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: {
      ...env, JAAL_UI_LOG: log, JAAL_UI_URL: "about:blank", JAAL_AI_PROVIDER: "fake",
      JAAL_AI_EXECUTABLE: sidecar, JAAL_AI_BROWSER_FIXTURE_URL: fixture.url.href,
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
} finally {
  fixture.stop(true);
}
process.exit(finish());
