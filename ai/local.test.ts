import { afterEach, expect, test } from "bun:test";
import { serveBrowserTools } from "./browser-tools";
import { suggest } from "./cleanup";
import type { HistoryItem } from "./handoff";
import type { Frame } from "./jsonl";
import { lmStudio, ollama } from "./local";
import { type Driver, listProviders, type ProviderEvent, type ProviderTurn } from "./provider";
import { generateTitle } from "./title";

type Seen = { path: string; body: Frame };
type Reply = Frame[] | ((body: Frame, request: Request) => Response | Frame[] | Promise<Response | Frame[]>);
type Start = Parameters<Driver["run"]["start"]>[0];

const servers: { stop(force: boolean): unknown }[] = [];
afterEach(() => { for (const server of servers.splice(0)) server.stop(true); });

/** A server that records every request. Chat replies are taken in order. */
function serve(routes: Record<string, Reply>, frame: (rows: Frame[]) => string) {
  const seen: Seen[] = [];
  const server = Bun.serve({
    hostname: "127.0.0.1", port: 0, idleTimeout: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      const body = request.method === "POST" ? await request.json() as Frame : {};
      seen.push({ path, body });
      const route = routes[path];
      if (!route) return Response.json({ error: "not found" }, { status: 404 });
      const reply = typeof route === "function" ? await route(body, request) : route;
      return reply instanceof Response ? reply : new Response(frame(reply));
    },
  });
  servers.push(server);
  return { base: server.url.origin, seen, chats: () => seen.filter(({ path }) => /chat/.test(path)).map(({ body }) => body) };
}

const said = (content: string): Frame[] => [{ message: { role: "assistant", content } }, { message: { content: "" }, done: true }];
const called = (name: string, args: object): Frame[] =>
  [{ message: { role: "assistant", content: "", tool_calls: [{ function: { name, arguments: args } }] } }, { message: {}, done: true }];

type OllamaModel = { size?: string; capabilities?: string[]; max?: number; parameters?: string; thinking?: object; cloud?: boolean; broken?: boolean };

function fakeOllama(models: Record<string, OllamaModel>, replies: Reply[] = [], running: Frame[] = []) {
  return serve({
    "/api/tags": () => Response.json({ models: Object.entries(models).map(([model, { size = "8.0B" }]) =>
      ({ name: model, model, details: { parameter_size: size } })) }),
    "/api/ps": () => Response.json({ models: running }),
    "/api/show": ({ model }) => {
      const found = models[model];
      return found && !found.broken ? Response.json({
        capabilities: found.capabilities ?? ["completion", "tools"], parameters: found.parameters, thinking: found.thinking,
        model_info: { "general.architecture": "llama", "llama.context_length": found.max ?? 131_072 },
        ...(found.cloud ? { remote_model: model } : {}),
      }) : Response.json({ error: `model '${model}' not found` }, { status: 404 });
    },
    "/api/chat": async (body, request) => {
      const reply = replies.shift() ?? said("Done.");
      return typeof reply === "function" ? reply(body, request) : reply;
    },
  }, (rows) => rows.map((row) => JSON.stringify(row)).join("\n") + "\n");
}

function start(driver: Driver, input: Partial<Start> = {}) {
  const events: ProviderEvent[] = [];
  let turn!: ProviderTurn;
  const done = new Promise<ProviderEvent[]>((resolve) => {
    turn = driver.run.start({
      cwd: ".", prompt: "What is this?", nativeId: null, ...input,
      emit(event) {
        events.push(event);
        input.emit?.(event);
        if (event.kind === "terminal") resolve(events);
      },
    });
  });
  return { turn, done, events };
}

/** A tool server whose one tool returns a page of `length` characters. */
function pages(length: number) {
  const tool = { name: "read_page", description: "Reads a page.", inputSchema: { type: "object", properties: {} } };
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, async fetch(request) {
    const { method } = await request.json() as Frame;
    return Response.json({ result: method === "tools/list" ? { tools: [tool] } : { content: [{ type: "text", text: "x".repeat(length) }] } });
  } });
  servers.push(server);
  return server.url.href;
}

const text = (events: ProviderEvent[]) => events.flatMap((event) => event.kind === "delta" ? [event.text] : []).join("");
const item = (role: HistoryItem["role"], text: string): HistoryItem => ({ role, text });

test("Ollama's models are listed passively, with what each can do", async () => {
  const server = fakeOllama({
    "kimi-k3:cloud": { size: "1T", cloud: true, max: 262_144 },
    "tiny:latest": { size: "270M", capabilities: ["completion"] },
    "qwen4:8b": { size: "8.2B", max: 8_192 },
    "gemma5:4b": { size: "4.0B", capabilities: ["completion"], parameters: "stop \"x\"\nnum_ctx      32768" },
    "gpt-oss:20b": { size: "20.9B", capabilities: ["completion", "tools", "thinking"], thinking: { values: ["low", "medium", "high"], default: "medium" } },
    "embed:latest": { capabilities: ["embedding"] },
    "broken:latest": { broken: true },
  });
  const list = await listProviders({ ollama: ollama(server.base) });
  expect(list.instances).toEqual([{ id: "ollama", driver: "ollama", name: "Ollama", local: true, status: "signedIn", models: [
    { id: "kimi-k3:cloud", name: "kimi-k3:cloud", context: 262_144, cloud: true },
    { id: "tiny:latest", name: "tiny", context: 16_384, tools: false },
    { id: "qwen4:8b", name: "qwen4:8b", context: 8_192, default: true },
    { id: "gemma5:4b", name: "gemma5:4b", context: 32_768, tools: false, small: true },
    { id: "gpt-oss:20b", name: "gpt-oss:20b", context: 16_384, efforts: ["low", "medium", "high"], defaultEffort: "medium" },
  ] }]);
  expect(new Set(server.seen.map(({ path }) => path))).toEqual(new Set(["/api/tags", "/api/show"]));
});

test("a server that isn't running is listed as missing, and a run on it says so", async () => {
  const closed = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => new Response() });
  const base = closed.url.origin;
  await closed.stop(true);
  expect((await listProviders({ ollama: ollama(base), lmstudio: lmStudio(base) })).instances).toMatchObject([
    { id: "ollama", local: true, status: "missing", models: [] }, { id: "lmstudio", local: true, status: "missing", models: [] },
  ]);
  for (const [driver, name] of [[ollama(base), "Ollama"], [lmStudio(base), "LM Studio"]] as const) {
    expect((await start(driver, { model: "any" }).done).at(-1)).toEqual({
      kind: "terminal", status: "failed", errorKind: "provider", error: `${name} isn't running. Start it and try again.`,
    });
  }
});

test("OLLAMA_HOST moves where jaal looks", async () => {
  const server = fakeOllama({ "qwen4:8b": {} });
  const before = process.env.OLLAMA_HOST;
  try {
    for (const host of [server.base, server.base.replace("http://", ""), server.base.replace("http://127.0.0.1", "0.0.0.0")]) {
      process.env.OLLAMA_HOST = host;
      expect((await ollama().probe()).models).toHaveLength(1);
    }
  } finally {
    if (before === undefined) delete process.env.OLLAMA_HOST;
    else process.env.OLLAMA_HOST = before;
  }
});

test("a thread's history reaches a local model as chat, in a context the server won't cut", async () => {
  const server = fakeOllama({ "qwen4:8b": {} }, [said("A fund.")]);
  const { done } = start(ollama(server.base), { model: "qwen4:8b", prompt: "And bonds?", history: [
    item("user", "What is an index fund?"), item("step", "Read example.com"), item("assistant", "A basket."), item("error", "Stopped early"),
  ] });
  const events = await done;
  expect(events[0]!.kind).toBe("turn");
  expect(text(events)).toBe("A fund.");
  expect(events.at(-1)).toEqual({ kind: "terminal", status: "completed" });
  const [chat] = server.chats();
  expect(chat!.options).toEqual({ num_ctx: 16_384 });
  expect(chat!.messages.map(({ role }: Frame) => role)).toEqual(["system", "user", "assistant", "user"]);
  expect(chat!.messages[2].content).toBe("[Step: Read example.com]\n\nA basket.\n\n[This reply failed: Stopped early]");
  expect(chat!.messages[3].content).toBe("And bonds?");
});

test("a model that already runs with more room isn't loaded again with less", async () => {
  const server = fakeOllama({ "qwen4:8b": {}, "kimi-k3:cloud": { cloud: true } }, [], [{ model: "qwen4:8b", context_length: 65_536 }]);
  await start(ollama(server.base), { model: "qwen4:8b" }).done;
  await start(ollama(server.base), { model: "kimi-k3:cloud" }).done;
  expect(server.chats().map(({ options }) => options)).toEqual([{ num_ctx: 65_536 }, undefined]);
});

test("a model works through jaal's browser tools until it answers", async () => {
  const calls: Frame[] = [];
  const browser = serveBrowserTools(async (call) => {
    calls.push(call);
    return { tabs: [] };
  });
  const server = fakeOllama({ "qwen4:8b": {} }, [
    called("tabs", {}), called("no_such_tool", {}), called("tabs", { title: "A title that is much longer than the forty characters jaal allows" }), said("No tabs."),
  ]);
  try {
    const events = await start(ollama(server.base), { model: "qwen4:8b", browserMcpUrl: browser.url }).done;
    expect(text(events)).toBe("No tabs.");
    expect(calls.map(({ method, title }) => [method, title])).toEqual([["tabs", "tabs"], ["tabs", "A title that is much longer than the for"]]);
    const chats = server.chats();
    const names = chats[0]!.tools.map((tool: Frame) => tool.function.name);
    expect(names).toContain("open");
    expect(names).not.toContain("screenshot");
    expect(chats[1]!.messages.at(-2).tool_calls[0].function).toEqual({ name: "tabs", arguments: {} });
    expect(chats[1]!.messages.at(-1)).toMatchObject({ role: "tool", tool_name: "tabs" });
    expect(chats[2]!.messages.at(-1).content).toStartWith("Error: there is no tool called no_such_tool.");
  } finally {
    await browser.close();
  }
});

test("a model that can't use tools isn't offered any, and is told so", async () => {
  const browser = serveBrowserTools(async () => ({}));
  const server = fakeOllama({ chatty: { capabilities: ["completion"] }, cramped: { max: 4_096 } });
  try {
    for (const model of ["chatty", "cramped"]) await start(ollama(server.base), { model, browserMcpUrl: browser.url }).done;
    for (const chat of server.chats()) {
      expect(chat.tools).toBeUndefined();
      expect(chat.messages[0].content).toContain("You have no tools here");
    }
  } finally {
    await browser.close();
  }
});

test("a repeated call works while its result changes, and a turn that never answers ends", async () => {
  let dispatched = 0;
  const browser = serveBrowserTools(async () => ({ tabs: [Math.min(++dispatched, 10)] }));
  const server = fakeOllama({ "qwen4:8b": { max: 1_000_000, parameters: "num_ctx 1000000" } }, Array.from({ length: 100 }, () => called("tabs", { title: "Look" })));
  try {
    const events = await start(ollama(server.base), { model: "qwen4:8b", browserMcpUrl: browser.url }).done;
    const chats = server.chats();
    expect(chats).toHaveLength(64);
    const results = chats.at(-1)!.messages.filter(({ role }: Frame) => role === "tool").map(({ content }: Frame) => content.startsWith("Error: this call keeps"));
    expect(results.indexOf(true)).toBe(11);
    expect(text(events)).toContain("I stopped after 64 steps");
    expect(events.at(-1)).toEqual({ kind: "terminal", status: "completed" });
  } finally {
    await browser.close();
  }
});

test("a long thread drops old results and turns, and keeps the question", async () => {
  const browser = serveBrowserTools(async () => ({ tabs: ["x".repeat(900)] }));
  const server = fakeOllama({ small: { max: 8_192 } }, [
    ...Array.from({ length: 40 }, (_, index) => called("tabs", { title: `Look ${index}` })), said("Done."),
  ]);
  try {
    const history = Array.from({ length: 20 }, (_, index) => [item("user", `Question ${index} ${"q".repeat(400)}`), item("assistant", "a".repeat(400))]).flat();
    await start(ollama(server.base), { model: "small", prompt: "The question", history, browserMcpUrl: browser.url }).done;
    const chats = server.chats();
    expect(chats).toHaveLength(41);
    for (const { messages, tools } of chats) {
      expect(Buffer.byteLength(JSON.stringify({ messages, tools }))).toBeLessThan(8_192 * 3);
      expect(messages.some(({ role, content }: Frame) => role === "user" && content === "The question")).toBeTrue();
    }
    const last = chats.at(-1)!.messages;
    expect(last.at(-1).content).toContain("xxx");
    expect(last.some(({ content }: Frame) => content.startsWith("[Removed"))).toBeTrue();
  } finally {
    await browser.close();
  }
});

test("every result of one reply reaches the model, even when earlier turns must go", async () => {
  const calls = ["one", "two", "three"].map((page) => called("read_page", { page })[0]!);
  const server = fakeOllama({ "qwen4:8b": {} }, [[...calls, { message: {}, done: true }], said("Done.")]);
  const history = ["q", "a", "r", "b"].map((letter, index) => item(index % 2 ? "assistant" : "user", letter.repeat(4_000)));
  await start(ollama(server.base), { model: "qwen4:8b", history, browserMcpUrl: pages(8_000) }).done;
  const [before, after] = server.chats();
  expect(before!.messages).toHaveLength(6);
  expect(after!.messages.map(({ role }: Frame) => role)).toEqual(["system", "user", "assistant", "user", "assistant", "tool", "tool", "tool"]);
  expect(after!.messages.slice(-3).map(({ content }: Frame) => content.length)).toEqual([8_000, 8_000, 8_000]);
});

test("a long browsing turn keeps the question and the newest page", async () => {
  const server = fakeOllama({ "qwen4:8b": {} }, Array.from({ length: 63 }, (_, index) => called("read_page", { page: `${index} ${"v".repeat(700)}` })));
  await start(ollama(server.base), { model: "qwen4:8b", prompt: "Fill the form", browserMcpUrl: pages(6_000) }).done;
  const chats = server.chats();
  expect(chats).toHaveLength(64);
  for (const { messages, tools } of chats.slice(1)) {
    expect(Buffer.byteLength(JSON.stringify({ messages, tools }))).toBeLessThan(16_384 * 3 * 0.75);
    expect(messages[1]).toEqual({ role: "user", content: "Fill the form" });
    expect(messages.at(-1).content).toHaveLength(6_000);
  }
});

test("a page too long for the model is cut rather than sent whole", async () => {
  const server = fakeOllama({ small: { max: 8_192 } });
  await start(ollama(server.base), { model: "small", prompt: `Sum this up\n${"page ".repeat(20_000)}` }).done;
  const { content } = server.chats()[0]!.messages.at(-1);
  expect(content).toStartWith("Sum this up");
  expect(content).toEndWith("… [cut]");
  expect(content.length).toBeLessThan(8_192 * 3);
});

test("a message sent during a reply is answered in the same turn", async () => {
  const server = fakeOllama({ "qwen4:8b": {} }, [said("First."), said("Second.")]);
  const run = start(ollama(server.base), { model: "qwen4:8b", emit(event) {
    if (event.kind === "turn") void run.turn.steer("Shorter, please");
  } });
  expect(text(await run.done)).toBe("First.Second.");
  expect(server.chats()[1]!.messages.slice(-2)).toEqual([
    { role: "assistant", content: "First." }, { role: "user", content: "Shorter, please" },
  ]);
});

test("Stop ends the request at the server, and its status says whether the reply had begun", async () => {
  const aborted = Promise.withResolvers<void>();
  const server = fakeOllama({ "qwen4:8b": {} }, [
    (_, request) => {
      request.signal.addEventListener("abort", () => aborted.resolve());
      return new Response(new ReadableStream({ start: (stream) => stream.enqueue(JSON.stringify(said("Thinking")[0]) + "\n") }));
    },
  ]);
  const run = start(ollama(server.base), { model: "qwen4:8b", emit(event) {
    if (event.kind === "delta") void run.turn.interrupt();
  } });
  expect((await run.done).at(-1)).toEqual({ kind: "terminal", status: "interrupted" });
  await aborted.promise;

  const early = start(ollama(server.base), { model: "qwen4:8b" });
  await early.turn.interrupt();
  expect(await early.done).toEqual([{ kind: "terminal", status: "cancelled" }]);
  await Bun.sleep(50);
  expect(early.events).toHaveLength(1);
});

test("what the server refuses is said in words that help", async () => {
  const refuse = (status: number, error: string, headers = {}) => () => Response.json({ error }, { status, headers });
  const server = fakeOllama({ cloudy: { cloud: true } }, [
    refuse(429, "slow down", { "retry-after": "60" }), refuse(401, "unauthorized"), refuse(500, "out of memory"),
    [{ message: { content: "Half" } }], [{ error: "runner crashed" }], said(""),
  ]);
  const last = async (model = "cloudy") => (await start(ollama(server.base), { model }).done).at(-1);
  expect(await last()).toMatchObject({ errorKind: "usage_limit", error: "You've reached your Ollama usage limit.", resetsAt: expect.any(Number) });
  expect(await last()).toMatchObject({ errorKind: "auth", error: expect.stringContaining("ollama signin") });
  expect(await last()).toMatchObject({ errorKind: "provider", error: "out of memory" });
  expect(await last()).toMatchObject({ status: "failed", error: "The model server stopped in the middle of the reply" });
  expect(await last()).toMatchObject({ status: "failed", error: "runner crashed" });
  expect(await last()).toMatchObject({ status: "failed", error: expect.stringContaining("without an answer") });
  expect(await last("")).toMatchObject({ error: "Your Ollama models all run on Ollama's servers. Pick one to use it." });
  expect(await last("gone")).toMatchObject({ error: "Ollama no longer has gone. Pick another model." });
});

test("tab cleanup and titles run on a local model, without thinking first", async () => {
  const server = fakeOllama({ "qwen4:4b": { size: "4B", capabilities: ["completion", "tools", "thinking"] } }, [
    said('Here you go:\n```json\n{"moves":[[1,2,null,"Matches the space name"]],"related":[]}\n```'), said("Index fund basics"),
  ]);
  const { run } = ollama(server.base);
  expect(await suggest(run, ".", "moves", { tabs: [{ id: 1, title: "Docs", url: "https://example.com" }] })).toEqual({
    moves: [{ tab: 1, space: 2, folder: null, reason: "Matches the space name" }], related: [],
  });
  expect(await generateTitle(run, ".", "How do index funds work?")).toBe("Index fund basics");
  const [cleanup, title] = server.chats();
  expect(cleanup).toMatchObject({ model: "qwen4:4b", think: false, format: "json" });
  expect(cleanup!.tools).toBeUndefined();
  expect(title).toMatchObject({ think: false });
  expect(title!.format).toBeUndefined();
});

const sse = (rows: Frame[]) => rows.map((row) => `data: ${JSON.stringify(row)}\n\n`).join("") + "data: [DONE]\n\n";
const delta = (value: Frame, finish_reason: string | null = null): Frame => ({ choices: [{ delta: value, finish_reason }] });

function fakeStudio(replies: Frame[][]) {
  const loaded: Frame[] = [];
  return serve({
    "/api/v1/models": () => Response.json({ models: [
      { type: "embedding", key: "nomic" },
      { type: "llm", key: "qwen/qwen4-8b", display_name: "Qwen4 8B", params_string: "8B", max_context_length: 40_960,
        loaded_instances: loaded, capabilities: { vision: false, trained_for_tool_use: true } },
    ] }),
    "/api/v1/models/load": ({ model, context_length }) => {
      loaded.push({ id: `${model}:2`, config: { context_length } });
      return Response.json({ instance_id: `${model}:2`, status: "loaded" });
    },
    "/api/v1/models/unload": () => Response.json({}),
    "/v1/chat/completions": () => replies.shift() ?? [delta({ content: "Done." }, "stop")],
  }, sse);
}

test("LM Studio loads a model once with room for a page, and lets go of it at the end", async () => {
  const server = fakeStudio([]);
  const driver = lmStudio(server.base);
  expect((await listProviders({ lmstudio: driver })).instances[0]).toEqual({ id: "lmstudio", driver: "lmstudio", name: "LM Studio", local: true, status: "signedIn",
    models: [{ id: "qwen/qwen4-8b", name: "Qwen4 8B", context: 16_384, default: true, small: true }] });
  expect(server.seen.map(({ path }) => path)).toEqual(["/api/v1/models"]);
  await Promise.all([start(driver).done, start(driver).done]);
  await start(driver, { model: "qwen/qwen4-8b" }).done;
  expect(server.seen.filter(({ path }) => path.endsWith("/load")).map(({ body }) => body)).toEqual([{ model: "qwen/qwen4-8b", context_length: 16_384 }]);
  expect(server.chats().map(({ model }) => model)).toEqual(Array(3).fill("qwen/qwen4-8b:2"));
  driver.close!();
  for (let tries = 0; tries < 40 && !server.seen.at(-1)!.path.endsWith("/unload"); ++tries) await Bun.sleep(5);
  expect(server.seen.at(-1)).toEqual({ path: "/api/v1/models/unload", body: { instance_id: "qwen/qwen4-8b:2" } });
});

test("a tool call that streams in pieces runs once, and thinking stays out of the reply", async () => {
  const calls: Frame[] = [];
  const browser = serveBrowserTools(async (call) => {
    calls.push(call);
    return { tabs: [] };
  });
  const server = fakeStudio([
    [delta({ content: "<thi" }), delta({ content: "nk>Which tabs?</think>\n\nLet me look." }),
      delta({ tool_calls: [{ index: 0, id: "c1", function: { name: "tabs", arguments: "" } }] }),
      delta({ tool_calls: [{ index: 0, function: { arguments: '{"title":' } }] }),
      delta({ tool_calls: [{ index: 0, function: { arguments: '"Look"}' } }] }, "tool_calls")],
    [delta({ content: "<b" }), delta({ content: "> is a tag." }, "stop")],
  ]);
  try {
    const events = await start(lmStudio(server.base), { browserMcpUrl: browser.url }).done;
    expect(text(events)).toBe("Let me look.<b> is a tag.");
    expect(calls).toMatchObject([{ method: "tabs", title: "Look" }]);
    expect(server.chats()[1]!.messages.slice(-2)).toMatchObject([
      { role: "assistant", content: "Let me look.", tool_calls: [{ id: "c1", type: "function", function: { name: "tabs", arguments: '{"title":"Look"}' } }] },
      { role: "tool", tool_call_id: "c1" },
    ]);
  } finally {
    await browser.close();
  }
});

test("a call whose arguments aren't JSON is answered, and doesn't spoil the next request", async () => {
  const browser = serveBrowserTools(async () => ({ tabs: [] }));
  const call = (args: string) => [delta({ tool_calls: [{ index: 0, id: "c1", function: { name: "tabs", arguments: args } }] }, "tool_calls")];
  const server = fakeStudio([call('{"title": "Lo'), call(""), [delta({ content: "Done." }, "stop")]]);
  try {
    expect((await start(lmStudio(server.base), { browserMcpUrl: browser.url }).done).at(-1)).toEqual({ kind: "terminal", status: "completed" });
    const messages = server.chats().at(-1)!.messages;
    expect(messages.filter((message: Frame) => message.tool_calls).map((message: Frame) => message.tool_calls[0].function.arguments)).toEqual(["{}", "{}"]);
    expect(messages.filter(({ role }: Frame) => role === "tool").map(({ content }: Frame) => content.startsWith("Error: the arguments"))).toEqual([true, false]);
  } finally {
    await browser.close();
  }
});
