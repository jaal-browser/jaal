// Opt-in until the guarded browser service and the Agent profile ABI are live.
import { existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { join } from "node:path";
import { jsonLines, line, type Frame } from "../../ai/jsonl";
import {
  EXE, children, finish, inBackground, ps, readLog, record, sharedOverlayRequested,
  sharedRegion, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";
import { holdHeavy } from "./slot";

await holdHeavy("A5 browser fixture");
const cli = join(REPO, "target", "release", "jaal.exe");
const sidecar = join(REPO, "target", "release", "jaal-ai.exe");
const root = join(REPO, "target", "profiles", "a5-fixture");
mkdirSync(root, { recursive: true });
const names = Array.from({ length: 8 }, (_, index) => `Field ${index + 1}`);
const receipts: URLSearchParams[] = [];
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    if (request.method === "POST" && new URL(request.url).pathname === "/submit") {
      receipts.push(new URLSearchParams(await request.text()));
      return new Response("Fixture submitted");
    }
    return new Response(
      `<!doctype html><title>A5 form</title><form method="post" action="/submit">
      ${names.map((name, index) => `<label>${name}<input name="field${index}"></label>`).join("")}
      <button>Submit fixture</button></form>`,
      { headers: { "content-type": "text/html; charset=utf-8" } },
    );
  },
});
const url = fixture.url.href;
const shared = sharedOverlayRequested();

async function run(theme: "light" | "dark") {
  const artifacts = mkdtempSync(join(root, `${theme}-`));
  const profile = join(artifacts, "profile");
  mkdirSync(profile);
  const log = join(artifacts, "browser.log");
  rmSync(log, { force: true });
  const env = { ...process.env, JAAL_A5_FIXTURE: crypto.randomUUID().slice(0, 18) };
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: {
      ...env, JAAL_UI_LOG: log, JAAL_UI_THEME: theme, JAAL_UI_URL: "about:blank",
      JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar, JAAL_AI_BROWSER_FIXTURE_URL: url,
    },
    stdout: "ignore", stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `A5 (${theme})`);
  const processes = new Set<ReturnType<typeof Bun.spawn>>();
  const command = async (...args: string[]) => {
    const child = Bun.spawn([cli, ...args], { env, stdout: "pipe", stderr: "pipe" });
    processes.add(child);
    try {
      const [code, stdout, stderr] = await Promise.all([
        child.exited, new Response(child.stdout).text(), new Response(child.stderr).text(),
      ]);
      return { code, stdout, stderr };
    } finally { processes.delete(child); }
  };
  const callCli = async (name: string, args: Record<string, unknown>) => {
    const parameters = name === "open" ? [String(args.url)] : [String(args.tab)];
    if (name === "act") parameters.push(JSON.stringify(args.actions));
    const result = await command(name, ...parameters);
    if (result.code) throw new Error(result.stderr);
    return JSON.parse(result.stdout);
  };
  try {
    const main = await waitFor("main browser window", 20_000, () =>
      topLevel(browser.pid).find((item) => item.owner === "0"));
    const scale = Number((await waitFor("browser scale", 20_000, () =>
      readLog(log).match(/scale: ([\d.]+)/)))[1]);
    const views = () => children(main.hwnd).filter((item) => item.visible && item.className === "Zed::Window");
    const sidebar = await waitFor("sidebar", 10_000, () => shared
      ? sharedRegion(main.hwnd, log, "sidebar")
      : views().find((view) => view.rect.right - view.rect.left < 300 * scale));
    const target = (name: string, offset = 0) => waitFor(name, 15_000, () =>
      [...readLog(log).slice(offset).matchAll(new RegExp(`^ui: browser fixture ${name} ([\\d.]+) ([\\d.]+)`, "gm"))].at(-1));
    const click = (hwnd: string, match: RegExpMatchArray) =>
      ps("postclick", hwnd, Math.round(Number(match[1]) * scale), Math.round(Number(match[2]) * scale));

    const denied = command("tabs");
    click(sidebar.hwnd, await target("pair-refuse"));
    const refusal = await denied;
    if (!refusal.code || refusal.stdout || !refusal.stderr.includes("Pairing refused")) {
      throw new Error("An unpaired CLI received browser data or did not report refusal");
    }
    record(`Pairing refusal (${theme})`, true, "The unpaired client received no browser data");
    // Use a new log position. The previous card's click coordinates can still
    // be present after it has closed.
    const previous = readLog(log).length;
    const pair = command("status");
    const allow = await waitFor("new pairing card", 15_000, () =>
      readLog(log).slice(previous).match(/^ui: browser fixture pair-allow ([\d.]+) ([\d.]+)/m));
    const pairImage = join(artifacts, "pairing.png");
    ps("print", main.hwnd, pairImage);
    click(sidebar.hwnd, allow);
    if (!(await pair).stderr.includes("Pairing approved")) throw new Error("Pairing was not approved");
    const status = await command("status");
    if (status.code || JSON.parse(status.stdout).profile !== "Agent" ||
        !existsSync(join(profile, "Jaal Agent"))) throw new Error("No dedicated Agent profile");
    record(`Pairing card (${theme})`, true, pairImage);

    const mcp = Bun.spawn([cli, "mcp"], { env, stdin: "pipe", stdout: "pipe", stderr: "inherit" });
    processes.add(mcp);
    const pending = new Map<number, (frame: Frame) => void>();
    let id = 0;
    const drain = (async () => {
      const decode = jsonLines((response) => {
        pending.get(response.id)?.(response);
        pending.delete(response.id);
      });
      for await (const bytes of mcp.stdout) decode(bytes);
      pending.clear();
    })();
    const rpc = async (method: string, params?: Frame) => {
      const requestId = ++id;
      const response = new Promise<Frame>((resolve) => pending.set(requestId, resolve));
      mcp.stdin.write(line({ jsonrpc: "2.0", id: requestId, method, params }));
      mcp.stdin.flush();
      const frame = await Promise.race([response, drain.then(() => { throw new Error("MCP exited"); })]);
      if (frame.error) throw new Error(JSON.stringify(frame.error));
      return frame.result;
    };
    try {
      await rpc("initialize", {
        protocolVersion: "2025-03-26", capabilities: {}, clientInfo: { name: "jaal-a5-fixture", version: "1" },
      });
      mcp.stdin.write(line({ jsonrpc: "2.0", method: "notifications/initialized" }));
      const tools = (await rpc("tools/list")).tools;
      if (tools.length !== 9) throw new Error("Unexpected MCP schema");
      const callMcp = async (name: string, args: Record<string, unknown>) => {
        const result = await rpc("tools/call", { name, arguments: { title: `Fixture ${name}`, ...args } });
        if (result.isError) throw new Error(result.content[0].text);
        return JSON.parse(result.content[0].text);
      };
      for (const [transport, call] of [["CLI", callCli], ["scripted MCP", callMcp]] as const) {
        const uiMark = readLog(log).length;
        const { tab } = await call("open", { url });
        const { nodes } = await call("snapshot", { tab });
        const ref = (name: string) => {
          const value = nodes.find((node: { name: string }) => node.name === name)?.ref;
          if (!value) throw new Error(`Missing fixture element ${name}`);
          return value;
        };
        // Threads list newest first, and a stopped session's thread stays
        // listed. This session's row is the top one once every session so far
        // has a row.
        const sessions = transport === "CLI" ? 1 : 2;
        const thread = await waitFor("this session's thread row", 15_000, () => {
          const rows = [...readLog(log).slice(uiMark).matchAll(/^ui: browser fixture thread ([\d.]+) ([\d.]+)/gm)];
          const tops = [...new Set(rows.map((row) => Number(row[2])))];
          return tops.length >= sessions ? rows.find((row) => Number(row[2]) === Math.min(...tops)) : undefined;
        });
        const kind = transport === "CLI" ? "cli" : "mcp";
        const rowImage = join(artifacts, `thread-${kind}.png`);
        ps("print", main.hwnd, rowImage);
        click(sidebar.hwnd, thread);
        const before = receipts.length;
        const approvalMark = readLog(log).length;
        const submitted = call("act", {
          tab, actions: [
            ...names.map((name, index) => ({ type: "fill", ref: ref(name), text: `Fixture ${index + 1}` })),
            { type: "click", ref: ref("Submit fixture") },
          ],
        });
        const approval = await target("approve", approvalMark);
        const approvalImage = join(artifacts, `approval-${kind}.png`);
        ps("print", main.hwnd, approvalImage);
        if (receipts.length !== before) throw new Error("Fixture received a POST before approval");
        const threadView = await waitFor("thread page", 10_000, () => shared
          ? sharedRegion(main.hwnd, log, "ai-thread")
          : views().find((view) => view.hwnd !== sidebar.hwnd && view.rect.right - view.rect.left > 300 * scale));
        click(threadView.hwnd, approval);
        await submitted;
        await waitFor("approved fixture POST", 10_000, () => receipts.length > before);
        if (receipts.length !== before + 1 ||
            !names.every((_, index) => receipts[before].get(`field${index}`) === `Fixture ${index + 1}`)) {
          throw new Error("The approved fixture POST did not contain all eight fields exactly once");
        }
        record(`F1 via ${transport} (${theme})`, true, `${approvalImage} (row: ${rowImage})`);
        const list = await command("session", "list");
        const session = list.code === 0 && JSON.parse(list.stdout)[0]?.id;
        if (!session || (await command("session", "stop", session)).code) {
          throw new Error("Could not stop the visible outside session");
        }
      }
    } finally {
      mcp.stdin.end();
      if (mcp.exitCode === null) mcp.kill();
      await mcp.exited;
      processes.delete(mcp);
    }
  } finally {
    for (const child of processes) if (child.exitCode === null) child.kill();
    if (browser.exitCode === null) stopTree(browser.pid);
    await browser.exited;
    foreground();
  }
}

try {
  if (!existsSync(cli) || !existsSync(sidecar)) throw new Error("Build jaal-cli and jaal-ai before the fixture");
  await run("light");
  await run("dark");
} catch (error) {
  record("A5 browser fixture", false, String(error));
} finally {
  fixture.stop(true);
}
process.exit(finish());
