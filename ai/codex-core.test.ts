import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { codexProbe, codexProtocol, createCodex } from "./codex";
import type { Frame } from "./jsonl";
import type { ProviderEvent } from "./provider";

const driverFixture = String.raw`
  import { createInterface } from "node:readline";
  import { readFileSync } from "node:fs";
  import { join } from "node:path";
  const send = (frame) => console.log(JSON.stringify(frame));
  const native = "native-thread";
  const turn = { id: "started-turn", status: "inProgress" };
  let started = false;
  for await (const row of createInterface({ input: process.stdin })) {
    const { id, method, params } = JSON.parse(row);
    const result = (result) => send({ id, result });
    if (method === "initialize") result({});
    else if (method === "account/read" && params.refreshToken === false) result({ account: { type: "chatgpt" } });
    else if (method === "model/list") result({ data: [{ id: "fixture-model", displayName: "Fixture", isDefault: true }] });
    else if (method === "config/read") {
      const toml = readFileSync(join(process.env.CODEX_HOME, "config.toml"), "utf8");
      const name = /^\[mcp_servers\.([^\]]+)\]/m.exec(toml)[1];
      result({ config: { mcp_servers: { [name]: { command: "no-start" } } } });
    }
    else if (method === "skills/list") {
      const path = join(process.env.CODEX_HOME, "skills", "host-only", "SKILL.md");
      if (!readFileSync(path, "utf8").includes("Private host recipe")) throw new Error("Missing host skill");
      result({ data: [{ skills: [{ name: "host-only", path, enabled: true }] }] });
    }
    else if (method === "thread/start") {
      if ("model" in params || params.sandbox !== "read-only" || params.approvalPolicy !== "never" ||
          params.config.mcp_servers.host_only?.enabled !== false ||
          params.config.skills.include_instructions !== false || params.config.skills.config[0]?.enabled !== false ||
          !params.config.skills.config[0]?.path.endsWith("SKILL.md")) throw new Error("unsafe thread");
      result({ thread: { id: native } });
    } else if (method === "turn/start") {
      result({ turn: { id: "unverified-turn" } });
      setTimeout(() => {
        started = true;
        send({ method: "turn/started", params: { threadId: native, turn } });
      }, 25);
    } else if (method === "turn/interrupt") {
      if (!started || params.turnId !== turn.id) throw new Error("Interrupted before start");
      result({});
      send({ method: "turn/completed", params: { threadId: native, turn: { ...turn, status: "interrupted" } } });
    } else if (method !== "initialized") throw new Error("Unexpected request " + method);
  }
`;

test("Codex disables the host tools and interrupts only after the actual turn starts", async () => {
  mkdirSync("target/profiles", { recursive: true });
  const home = resolve(mkdtempSync(join("target", "profiles", "codex-home-")));
  mkdirSync(join(home, "skills", "host-only"), { recursive: true });
  writeFileSync(join(home, "skills", "host-only", "SKILL.md"), "---\nname: host-only\ndescription: Host recipe\n---\nPrivate host recipe.");
  writeFileSync(join(home, "config.toml"), '[mcp_servers.host_only]\ncommand = "no-start"\n');
  const codex = createCodex((args, cwd, env) => {
    expect(args).toContain("features.shell_tool=false");
    expect(args).toContain("features.skip_host_skill_discovery=true");
    expect(args).toContain("skills.include_instructions=false");
    return Bun.spawn([process.execPath, "-e", driverFixture], {
      cwd, env: { ...env, CODEX_HOME: home }, stdin: "pipe", stdout: "pipe", stderr: "ignore",
    });
  });
  const done = Promise.withResolvers<ProviderEvent>();
  const events: string[] = [];
  try {
    const turn = codex.driver.start({
      cwd: ".", prompt: "Ask about a page", nativeId: null, model: "default", emit(event) {
        events.push(event.kind);
        if (event.kind === "session") queueMicrotask(() => void turn.interrupt().catch(done.reject));
        if (event.kind === "terminal") done.resolve(event);
      },
    });
    expect(await done.promise).toEqual({ kind: "terminal", status: "interrupted" });
    expect(events).toEqual(["session", "turn", "terminal"]);
    turn.close();
  } finally {
    codex.close();
    rmSync(home, { recursive: true, force: true });
  }
});

test("Codex status checks only read the account and list its models", async () => {
  const server = `
    import { createInterface } from "node:readline";
    for await (const row of createInterface({ input: process.stdin })) {
      const { id, method, params } = JSON.parse(row);
      if (method === "initialized") continue;
      if (!["initialize", "account/read", "model/list"].includes(method)) process.exit(2);
      if (method === "account/read" && params.refreshToken !== false) process.exit(3);
      const result = method === "account/read" ? { account: { type: "chatgpt", planType: "plus" } }
        : method === "model/list" ? { data: [{ id: "fast-mini", displayName: "Fast", isDefault: true }] } : {};
      console.log(JSON.stringify({ id, result }));
    }
  `;
  expect(await codexProbe((_, cwd, env) => Bun.spawn([process.execPath, "-e", server], {
    cwd, env, stdin: "pipe", stdout: "pipe", stderr: "ignore",
  }))).toEqual({
    status: "signedIn", account: "Plus", models: [{ id: "fast-mini", name: "Fast", default: true, small: true }],
  });
});

test("Codex refuses a command request and settles an MCP step and approval on quota failure", () => {
  const events: ProviderEvent[] = [];
  const output: Frame[] = [];
  const protocol = codexProtocol((frame) => output.push(frame), (event) => events.push(event), undefined, false);
  const threadId = "fixture-thread";
  const turnId = "fixture-turn";
  const step = { id: "step", type: "mcpToolCall", tool: "lookup" };
  protocol.session(threadId);
  protocol.ingestFrame({ method: "turn/started", params: { threadId, turn: { id: turnId } } });
  protocol.ingestFrame({ id: 6, method: "item/commandExecution/requestApproval", params: { threadId, turnId } });
  protocol.ingestFrame({
    id: 8, method: "mcpServer/elicitation/request", params: {
      threadId, turnId: "other-turn", serverName: "Lookup", mode: "form",
      requestedSchema: { type: "object", properties: {} },
    },
  });
  protocol.ingestFrame({ method: "item/started", params: { threadId, turnId, item: step } });
  protocol.ingestFrame({
    id: 7, method: "mcpServer/elicitation/request", params: {
      threadId, turnId, serverName: "Lookup", mode: "form", message: "Read this page?",
      requestedSchema: { type: "object", properties: {} },
    },
  });
  protocol.ingestFrame({
    method: "account/rateLimits/updated", params: { rateLimits: { primary: { usedPercent: 100, resetsAt: 1765400000 } } },
  });
  protocol.ingestFrame({ method: "turn/completed", params: { threadId, turn: {
    id: turnId, status: "failed", error: { message: "Usage limit reached", codexErrorInfo: "usageLimitExceeded" },
  } } });
  protocol.finish({ kind: "terminal", status: "completed" });
  expect(output).toEqual([
    { id: 6, error: { code: -32601, message: "Request unavailable in jaal" } },
    { id: 8, error: { code: -32601, message: "Request unavailable in jaal" } },
  ]);
  expect(events.slice(2)).toEqual([
    { kind: "tool", itemId: "step", title: "lookup", status: "running", category: "tool" },
    { kind: "approval", requestId: "7", title: "Allow Lookup?", detail: "Read this page?" },
    { kind: "resolved", requestId: "7" },
    { kind: "tool", itemId: "step", title: "lookup", status: "failed", category: "tool" },
    { kind: "terminal", status: "failed", error: "Usage limit reached", errorKind: "usage_limit", resetsAt: 1765400000000 },
  ]);
});
