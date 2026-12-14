import { expect, test } from "bun:test";
import { codexModels, codexProtocol, createCodex } from "./codex";
import { replay } from "./fake";
import fixture from "./fixtures/codex-reply.jsonl" with { type: "text" };
import { line, type Frame } from "./jsonl";
import type { ProviderEvent } from "./provider";
import { Store } from "./store";

const rows = fixture.trim().split("\n");
const encoder = new TextEncoder();

test("Codex replies complete once, even if app-server disconnects after completion", () => {
  const events: ProviderEvent[] = [];
  const received: Frame[] = [];
  const protocol = codexProtocol((frame) => received.push(frame), (event) => events.push(event));
  protocol.session("fixture-thread");
  const bytes = encoder.encode(fixture.replace("Jaal keeps your", "Jaal keeps café"));
  for (const byte of bytes) protocol.ingest(Uint8Array.of(byte));
  protocol.finish({ kind: "terminal", status: "failed" });
  expect(events.filter((event) => event.kind === "terminal")).toEqual([{ kind: "terminal", status: "completed" }]);
  expect(events.flatMap((event) => event.kind === "delta" ? [event.text] : []).join("")).toBe("Jaal keeps café answer in this thread.");
  expect(received).toEqual([]);
});

test("a runtime request pauses replay and resolves on approval", async () => {
  const events: ProviderEvent[] = [];
  const approval = line({
    id: 19, method: "item/commandExecution/requestApproval",
    params: { threadId: "fixture-thread", turnId: "fixture-turn", itemId: "command", command: "echo hello" },
  }).trim();
  const driver = replay([rows[0], approval, ...rows.slice(1)].join("\n"), 0);
  await new Promise<void>((done) => {
    const turn = driver.start({ cwd: ".", prompt: "Test", nativeId: null, emit(event) {
      events.push(event);
      if (event.kind === "approval") {
        expect(events.some((event) => event.kind === "delta")).toBeFalse();
        queueMicrotask(() => turn.answer(event.requestId, true));
      }
      if (event.kind === "terminal") {
        turn.close();
        done();
      }
    } });
  });
  expect(events.map((event) => event.kind)).toEqual(["session", "turn", "approval", "resolved", "delta", "delta", "terminal"]);
});

test("a stopped turn emits interrupted and a truncated replay fails", async () => {
  for (const stop of [true, false]) {
    const terminal = await new Promise<ProviderEvent>((done) => {
      const turn = replay(rows.slice(0, 2).join("\n"), 0).start({
        cwd: ".", prompt: "Follow-up", nativeId: "fixture-thread", emit(event) {
          if (event.kind === "turn" && stop) void turn.interrupt();
          if (event.kind === "terminal") {
            turn.close();
            done(event);
          }
        },
      });
    });
    expect(terminal).toMatchObject({ kind: "terminal", status: stop ? "interrupted" : "failed" });
  }
});

test("one SQLite thread keeps the provider ID, reply and close state across runs", () => {
  const store = new Store(":memory:");
  try {
    store.begin("local", 2, "run-1", "What changed?", "fake");
    store.record("local", "run-1", { kind: "session", nativeId: "native" });
    for (const text of ["One ", "answer"]) {
      store.record("local", "run-1", { kind: "delta", text, itemId: "reply" });
    }
    store.record("local", "run-1", { kind: "terminal", status: "completed" });
    expect(store.continuation("local", "fake").nativeId).toBe("native");
    store.begin("local", 2, "run-2", "Continue", "fake");
    store.shelve("local", true);
    expect(store.db.query("SELECT space,closed FROM threads").get()).toEqual({ space: 2, closed: 1 });
    expect(store.db.query("SELECT text FROM messages ORDER BY rowid").all()).toEqual([
      { text: "What changed?" }, { text: "One answer" }, { text: "Continue" },
    ]);
  } finally {
    store.db.close();
  }
});

test("Codex web steps become one line each, and a turn that ends settles the open one", () => {
  const events: ProviderEvent[] = [];
  const protocol = codexProtocol(() => {}, (event) => events.push(event));
  protocol.session("fixture-thread");
  const turn = { threadId: "fixture-thread", turnId: "fixture-turn" };
  const item = (method: string, item: Frame) => protocol.ingest(encoder.encode(line({ method, params: { ...turn, item } })));
  protocol.ingest(encoder.encode(line({ method: "turn/started", params: { threadId: turn.threadId, turn: { id: turn.turnId } } })));
  item("item/started", { id: "a", type: "webSearch", query: "", action: null });
  item("item/completed", { id: "a", type: "webSearch", query: "workers pricing", action: { type: "search", query: "workers pricing" } });
  item("item/completed", { id: "b", type: "webSearch", action: { type: "openPage", url: "https://www.vercel.com/pricing" } });
  item("item/completed", { id: "c", type: "commandExecution", command: "rm -rf /", status: "declined" });
  item("item/completed", { id: "d", type: "reasoning", summary: [] });
  item("item/started", { id: "e", type: "mcpToolCall", server: "github", tool: "search_issues" });
  item("item/started", { id: "f", type: "mcpToolCall", server: "jaal", tool: "act" });
  item("item/started", { id: "g", type: "commandExecution", command: "ls" });
  protocol.finish({ kind: "terminal", status: "interrupted" });
  expect(events.filter((event) => event.kind === "tool")).toEqual([
    { kind: "tool", itemId: "a", title: "Searching the web", status: "running" },
    { kind: "tool", itemId: "a", title: "Searched for \u201cworkers pricing\u201d", status: "completed" },
    { kind: "tool", itemId: "b", title: "Read vercel.com", url: "https://www.vercel.com/pricing", status: "completed" },
    { kind: "tool", itemId: "c", title: "Ran rm -rf /", status: "failed" },
    { kind: "tool", itemId: "e", title: "github: search_issues", status: "running" },
    { kind: "tool", itemId: "g", title: "Running ls", status: "running" },
    { kind: "tool", itemId: "e", title: "github: search_issues", status: "failed" },
    { kind: "tool", itemId: "g", title: "Ran ls", status: "failed" },
  ]);
  expect(events.at(-1)).toEqual({ kind: "terminal", status: "interrupted" });
});

test("the store keeps each step and the exact text a run sent", () => {
  const store = new Store(":memory:");
  try {
    const pages = [{ title: "Pricing", url: "https://vercel.com/pricing" }];
    store.begin("local", 2, "run-1", "Compare", "codex", { provider: "codex", model: "gpt-6.2-sol", text: "Compare\n\n[pages]", pages });
    store.record("local", "run-1", { kind: "tool", itemId: "a", title: "Searching the web", status: "running" });
    store.record("local", "run-1", { kind: "tool", itemId: "a", title: "Searched for \u201cx\u201d", status: "completed" });
    store.record("local", "run-1", { kind: "tool", itemId: "b", title: "Reading vercel.com", url: "https://vercel.com", status: "running" });
    store.record("local", "run-1", { kind: "terminal", status: "failed", error: "Lost" });
    expect(store.db.query("SELECT item_id,title,url,status FROM steps ORDER BY rowid").all()).toEqual([
      { item_id: "a", title: "Searched for \u201cx\u201d", url: null, status: "completed" },
      { item_id: "b", title: "Reading vercel.com", url: "https://vercel.com", status: "failed" },
    ]);
    expect(JSON.parse(store.db.query<{ sent: string }, []>("SELECT sent FROM runs").get()!.sent))
      .toEqual({ provider: "codex", model: "gpt-6.2-sol", text: "Compare\n\n[pages]", pages });
    expect(store.db.query("SELECT model FROM threads").get()).toEqual({ model: "gpt-6.2-sol" });
  } finally {
    store.db.close();
  }
});

test("Ask reuses its warmed Codex process and reconnects after it exits", async () => {
  const server = `
    import { createInterface } from "node:readline";
    const send = (frame) => console.log(JSON.stringify(frame));
    let ids = 0;
    let turns = 0;
    const known = new Set();
    for await (const row of createInterface({ input: process.stdin })) {
      const { id, method, params } = JSON.parse(row);
      const result = (result) => send({ id, result });
      if (method === "initialize") result({});
      else if (method === "account/read") result({ account: { type: "chatgpt" } });
      else if (method === "config/read") result({ config: { mcp_servers: { fixture: {} } } });
      else if (method === "thread/start") {
        if (params.config.mcp_servers.fixture.enabled !== false) throw new Error("MCP enabled");
        const id = "thread-" + ++ids;
        known.add(id);
        result({ thread: { id } });
      } else if (method === "thread/resume") {
        known.add(params.threadId);
        result({ thread: { id: params.threadId } });
      } else if (method === "turn/start") {
        const { threadId, effort, input } = params;
        if (input[0].text === "Disconnect during this ask") process.exit(1);
        if (!known.has(threadId) || effort !== "low") throw new Error("Invalid Ask options");
        const turn = { id: "turn-" + ++turns, status: "completed" };
        result({ turn });
        send({ method: "turn/started", params: { threadId, turn } });
        send({ method: "item/agentMessage/delta", params: { threadId, turnId: turn.id,
          itemId: "reply", delta: threadId + " " + turn.id } });
        send({ method: "turn/completed", params: { threadId, turn } });
      } else if (method !== "initialized") throw new Error("Unexpected request " + method);
    }
  `;
  let processCount = 0;
  const codex = createCodex((args, cwd, env) => {
    expect(args).toContain("features.plugins=false");
    expect(args).toContain("features.skip_host_skill_discovery=true");
    expect(args).toContain("skills.include_instructions=false");
    processCount++;
    return Bun.spawn([process.execPath, "-e", server], {
      cwd, env, stdin: "pipe", stdout: "pipe", stderr: "ignore",
    });
  });
  const ask = (nativeId: string | null, prompt = "A question") => new Promise<string>((resolve, reject) => {
    let text = "";
    const turn = codex.driver.start({
      cwd: ".", prompt, nativeId, emit(event) {
        if (event.kind === "delta") text += event.text;
        if (event.kind === "terminal") {
          turn.close();
          if (event.status === "completed") resolve(text);
          else reject(new Error(event.error ?? event.status));
        }
      },
    });
  });
  try {
    await codex.warm(".");
    expect(processCount).toBe(1);
    expect(await ask(null)).toBe("thread-1 turn-1");
    expect(await ask("thread-1")).toBe("thread-1 turn-2");
    expect(await ask(null)).toBe("thread-2 turn-3");
    expect(processCount).toBe(1);
    await expect(ask("thread-2", "Disconnect during this ask")).rejects.toThrow("Codex app-server disconnected");
    expect(await ask("thread-2")).toBe("thread-2 turn-1");
    expect(processCount).toBe(2);
  } finally {
    codex.close();
  }
});

test("each turn gets the servers that are on for it, not the thread's first ones", async () => {
  const server = `
    import { createInterface } from "node:readline";
    const send = (frame) => console.log(JSON.stringify(frame));
    let servers;
    for await (const row of createInterface({ input: process.stdin })) {
      const { id, method, params } = JSON.parse(row);
      if (method === "initialize") send({ id, result: {} });
      else if (method === "account/read") send({ id, result: { account: { type: "chatgpt" } } });
      else if (method === "config/read") send({ id, result: { config: {} } });
      else if (method === "thread/start" || method === "thread/resume") {
        servers = Object.keys(params.config.mcp_servers).join();
        send({ id, result: { thread: { id: params.threadId ?? "thread-1" } } });
      } else if (method === "turn/start") {
        const turn = { id: "turn-1", status: "completed" };
        const at = { threadId: params.threadId, turnId: turn.id };
        send({ id, result: { turn } });
        send({ method: "turn/started", params: { ...at, turn } });
        send({ method: "item/agentMessage/delta", params: { ...at, itemId: "reply", delta: servers } });
        send({ method: "turn/completed", params: { ...at, turn } });
      }
    }
  `;
  const codex = createCodex((_, cwd, env) => Bun.spawn([process.execPath, "-e", server], {
    cwd, env, stdin: "pipe", stdout: "pipe", stderr: "ignore",
  }));
  const ask = (nativeId: string | null, name: string) => new Promise<string>((resolve, reject) => {
    let text = "";
    const turn = codex.driver.start({
      cwd: ".", prompt: "A question", nativeId, mcpServers: [[name, { type: "http", url: "https://example.com/mcp" }]],
      emit(event) {
        if (event.kind === "delta") text += event.text;
        if (event.kind !== "terminal") return;
        turn.close();
        if (event.status === "completed") resolve(text);
        else reject(new Error(event.error ?? event.status));
      },
    });
  });
  try {
    expect(await ask(null, "linear")).toBe("linear");
    expect(await ask("thread-1", "github")).toBe("github");
  } finally {
    codex.close();
  }
});

test("turn/start carries the chosen effort, low when none was sent, the fast tier when picked, and title jobs get their own instructions", async () => {
  const server = `
    import { createInterface } from "node:readline";
    const send = (frame) => console.log(JSON.stringify(frame));
    const instructions = new Map();
    let ids = 0;
    for await (const row of createInterface({ input: process.stdin })) {
      const { id, method, params } = JSON.parse(row);
      const result = (result) => send({ id, result });
      if (method === "initialize") result({});
      else if (method === "account/read") result({ account: { type: "chatgpt" } });
      else if (method === "config/read") result({ config: {} });
      else if (method === "model/list") result({ data: [{ model: "gpt-6-mini", hidden: false, isDefault: false,
        supportedReasoningEfforts: [{ reasoningEffort: "low" }, { reasoningEffort: "medium" }] }] });
      else if (method === "thread/start") {
        const id = "thread-" + ++ids;
        instructions.set(id, params.developerInstructions);
        result({ thread: { id } });
      } else if (method === "turn/start") {
        const { threadId, effort, serviceTier, model } = params;
        const turn = { id: "turn-" + threadId, status: "completed" };
        result({ turn });
        send({ method: "turn/started", params: { threadId, turn } });
        send({ method: "item/agentMessage/delta", params: { threadId, turnId: turn.id, itemId: "reply",
          delta: JSON.stringify({ effort: effort ?? null, tier: serviceTier ?? null, instructions: instructions.get(threadId), model }) } });
        send({ method: "turn/completed", params: { threadId, turn } });
      } else if (method !== "initialized") throw new Error("Unexpected request " + method);
    }
  `;
  const codex = createCodex((_args, cwd, env) => Bun.spawn([process.execPath, "-e", server], {
    cwd, env, stdin: "pipe", stdout: "pipe", stderr: "ignore",
  }));
  const ask = (input: { nativeId?: string; model?: string; effort?: string; fast?: boolean; smallJob?: boolean; instructions?: string }) =>
    new Promise<{ effort: string | null; tier: string | null; instructions: string; model?: string }>((resolve, reject) => {
      let text = "";
      const turn = codex.driver.start({
        cwd: ".", prompt: "A question", nativeId: null, ...input, emit(event) {
          if (event.kind === "delta") text += event.text;
          if (event.kind === "terminal") {
            turn.close();
            if (event.status === "completed") resolve(JSON.parse(text));
            else reject(new Error(event.error ?? event.status));
          }
        },
      });
    });
  try {
    expect((await ask({ effort: "high" })).effort).toBe("high");
    expect((await ask({})).effort).toBe("low");
    expect((await ask({ nativeId: "thread-1", model: "gpt-6-luna" })).model).toBe("gpt-6-luna");
    expect((await ask({})).tier).toBeNull();
    expect((await ask({ fast: true })).tier).toBe("fast");
    expect(await ask({ smallJob: true, instructions: "Name this thread." }))
      .toEqual({ effort: "low", tier: null, instructions: "Name this thread." });
  } finally {
    codex.close();
  }
});

test("a spent ChatGPT quota is a usage limit that names the window's reset", async () => {
  const resetsAt = Math.floor(Date.now() / 1000) + 3_600;
  const fail = (codexErrorInfo: unknown, limits?: Frame) => new Promise<ProviderEvent>((done) => {
    const protocol = codexProtocol((frame) => {
      if (frame.method === "account/rateLimits/read") {
        protocol.ingestFrame(limits ? { id: frame.id, result: limits } : { id: frame.id, error: { message: "Offline" } });
      }
    }, (event) => { if (event.kind === "terminal") done(event); });
    protocol.session("t");
    protocol.ingestFrame({ method: "turn/started", params: { threadId: "t", turn: { id: "1" } } });
    protocol.ingestFrame({ method: "turn/completed", params: { threadId: "t", turn: {
      id: "1", status: "failed", error: { message: "Codex said no", codexErrorInfo } } } });
  });
  const limits = { rateLimits: {
    primary: { usedPercent: 100, resetsAt }, secondary: { usedPercent: 40, resetsAt: resetsAt + 500_000 } } };
  expect(await fail("usageLimitExceeded", limits)).toMatchObject({ errorKind: "usage_limit", resetsAt: resetsAt * 1000 });
  expect(await fail({ responseTooManyFailedAttempts: { httpStatusCode: 429 } })).toEqual({
    kind: "terminal", status: "failed", errorKind: "usage_limit", error: "You've reached your ChatGPT usage limit." });
  expect(await fail("unauthorized")).toMatchObject({ errorKind: "auth" });
  expect(await fail({ responseTooManyFailedAttempts: { httpStatusCode: 502 } }))
    .toEqual({ kind: "terminal", status: "failed", error: "Codex said no" });
});

test("Codex models list their efforts lowest first, without none, and their default", () => {
  expect(codexModels([
    { id: "gpt-6.2-sol", model: "gpt-6.2-sol", displayName: "GPT-6.2-Sol", description: "Frontier model", hidden: false,
      isDefault: true, defaultReasoningEffort: "medium", supportedReasoningEfforts: [
        { reasoningEffort: "none", description: "Off" }, { reasoningEffort: "low", description: "Fast" },
        { reasoningEffort: "medium", description: "Balanced" }, { reasoningEffort: "xhigh", description: "Deep" },
      ] },
    { id: "gpt-6-luna", model: "gpt-6-luna", displayName: "GPT-6-Luna", description: "", hidden: false,
      isDefault: false, defaultReasoningEffort: "none", supportedReasoningEfforts: [] },
    { id: "hidden", model: "hidden", displayName: "Hidden", hidden: true },
  ])).toEqual([
    { id: "gpt-6.2-sol", name: "GPT-6.2-Sol", default: true, efforts: ["low", "medium", "xhigh"], defaultEffort: "medium" },
    { id: "gpt-6-luna", name: "GPT-6-Luna", small: true },
  ]);
});
