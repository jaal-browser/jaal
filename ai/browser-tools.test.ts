import { expect, test } from "bun:test";
import { browserToolHandler, browserTools, serveBrowserTools } from "./browser-tools";
import { fake } from "./fake";
import type { ProviderEvent, ProviderTurn } from "./provider";

test("browser tools validate arguments before dispatch", async () => {
  const dispatched: unknown[] = [];
  const call = browserToolHandler(async (request) => {
    dispatched.push(request);
    return request.method === "screenshot" ? "aW1hZ2U=" : { ok: true };
  });
  const actions = [{ type: "fill", ref: "e2", text: "Fixture" }];
  const title = "Working on the fixture";
  for (const [name, args, expected] of [
    ["tabs", {}, { method: "tabs" }],
    ["open", { url: "https://example.test" }, { method: "open", url: "https://example.test/" }],
    ["snapshot", { tab: "a" }, { method: "snapshot", tab: "a" }],
    ["act", { tab: "a", actions }, { method: "act", tab: "a", actions }],
    ["read", { tab: "a" }, { method: "read", tab: "a" }],
    ["find", { tab: "a", text: "Note" }, { method: "find", tab: "a", text: "Note" }],
    ["sign_in", { tab: "a" }, { method: "sign_in", tab: "a" }],
    ["request_takeover", { tab: "a" }, { method: "request_takeover", tab: "a" }],
  ] as const) {
    expect(await call(name, { ...args, title })).toEqual({ content: [{ type: "text", text: '{"ok":true}' }] });
    expect(dispatched.at(-1)).toEqual({ ...expected, title });
  }
  expect(await call("screenshot", { tab: "a", title })).toEqual({
    content: [{ type: "image", mimeType: "image/png", data: "aW1hZ2U=" }],
  });
  for (const method of ["DOMSnapshot.captureSnapshot", "Runtime.evaluate"]) {
    expect((await call(method, { title })).isError).toBe(true);
    expect((await call("act", { title, tab: "a", actions: [{ method }] })).isError).toBe(true);
    expect((await call("act", { title, tab: "a", actions, method })).isError).toBe(true);
  }
  expect((await call("open", { title, url: "file:///private" })).isError).toBe(true);
  expect((await call("tabs", {})).isError).toBe(true);
  expect((await call("tabs", { title: "x".repeat(41) })).isError).toBe(true);
  expect(dispatched).toHaveLength(9);
  await call("tabs", { title, attach: "9:2" });
  expect(dispatched.at(-1)).toEqual({ method: "tabs", title, attach: "9:2" });
});

test("the browser fixture fills the note and waits for the takeover state", async () => {
  const sent: unknown[] = [];
  let scans = 0;
  const server = serveBrowserTools(async (request) => {
    if (request.method === "open") return { tab: "fixture" };
    if (request.method === "snapshot") {
      scans++;
      return { nodes: [
        { name: "Fixture note", ref: "e1" },
        { name: scans < 3 ? "Submit before takeover" : "Submit after takeover", ref: "e2" },
      ] };
    }
    if (request.method === "act") {
      sent.push(...request.actions);
      return {};
    }
    throw new Error("Unexpected tool in browser fixture");
  });
  const previous = process.env.JAAL_AI_BROWSER_FIXTURE_URL;
  process.env.JAAL_AI_BROWSER_FIXTURE_URL = "http://127.0.0.1:1/form";
  let turn: ProviderTurn | undefined;
  try {
    const done = Promise.withResolvers<ProviderEvent>();
    turn = fake.start({
      cwd: ".", prompt: "Browser fixture", nativeId: null, browserMcpUrl: server.url,
      emit(event) { if (event.kind === "terminal") done.resolve(event); },
    });
    expect(await done.promise).toEqual({ kind: "terminal", status: "completed" });
    expect(scans).toBe(3);
    expect(sent).toEqual([
      { type: "fill", ref: "e1", text: "from the agent" },
      { type: "click", ref: "e2" },
    ]);
  } finally {
    turn?.close();
    await server.close();
    if (previous === undefined) delete process.env.JAAL_AI_BROWSER_FIXTURE_URL;
    else process.env.JAAL_AI_BROWSER_FIXTURE_URL = previous;
  }
});

test("password input points the agent to sign-in", async () => {
  const call = browserToolHandler(async () => ({ stopped: "Use sign_in", diffs: [] }));
  expect(await call("act", {
    title: "Entering a password", tab: "a",
    actions: [{ type: "fill", ref: "e2", text: "fixture password" }],
  })).toEqual({ isError: true, content: [{ type: "text", text: "Use sign_in" }] });
});

test("a tab given back after a takeover tells the agent what the person changed", async () => {
  const call = browserToolHandler(async (request) => request.method === "act"
    ? { stopped: "taken_over", diffs: [], changes: ['Title: "Favicons go blank" → "Favicons go blank (Windows 11)"', "Password: changed"] }
    : { nodes: [{ name: "Fixture note", ref: "e1" }] });
  const reply = await call("act", {
    title: "Adding the labels", tab: "a", actions: [{ type: "click", ref: "e1" }],
  });
  const text = reply.content[0]?.type === "text" ? reply.content[0].text : "";
  expect(text.split(/\n/).slice(0, 3)).toEqual([
    "stopped: taken_over",
    'user changed Title: "Favicons go blank" → "Favicons go blank (Windows 11)"',
    "user changed Password: changed",
  ]);
});

test("MCP advertises only the fixed tools with short descriptions", async () => {
  const server = serveBrowserTools(async (call) => call);
  const request = (method: string, params?: object, origin?: string) => fetch(server.url, {
    method: "POST",
    headers: { "content-type": "application/json", ...(origin && { origin }) },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  const rpc = async (response: Response) =>
    await response.json() as { result: {
      capabilities: object; tools: { name: string }[]; content: unknown;
    } };
  try {
    expect((await rpc(await request("initialize"))).result.capabilities).toEqual({ tools: {} });
    const { result } = await rpc(await request("tools/list"));
    expect(result.tools.map((tool: { name: string }) => tool.name))
      .toEqual(["tabs", "open", "snapshot", "act", "read", "find", "screenshot", "sign_in", "request_takeover"]);
    // ASCII byte length is a conservative upper bound on byte-pair tokens.
    const descriptionBudget = 375;
    expect(Buffer.byteLength(browserTools.map((tool) => tool.description).join("\n")))
      .toBeLessThanOrEqual(descriptionBudget);
    expect((await request("tools/list", undefined, "https://example.test")).status).toBe(404);
    const call = await request("tools/call", { name: "snapshot", arguments: { tab: "a", title: "Reading" } });
    expect((await rpc(call)).result.content).toEqual([
      { type: "text", text: '{"method":"snapshot","title":"Reading","tab":"a"}' },
    ]);
  } finally {
    await server.close();
  }
});

test("without a browser fixture the fake replays the recorded reply even with browser tools on", async () => {
  const previous = process.env.JAAL_AI_BROWSER_FIXTURE_URL;
  delete process.env.JAAL_AI_BROWSER_FIXTURE_URL;
  let calls = 0;
  const server = serveBrowserTools(async () => {
    calls++;
    return {};
  });
  const reply = async (browserMcpUrl?: string) => {
    let text = "";
    const done = Promise.withResolvers<ProviderEvent>();
    const turn = fake.start({
      cwd: ".", prompt: "Ask", nativeId: null, browserMcpUrl,
      emit(event) {
        if (event.kind === "delta") text += event.text;
        if (event.kind === "terminal") done.resolve(event);
      },
    });
    const terminal = await done.promise;
    turn.close();
    return { text, terminal };
  };
  try {
    const withoutTools = await reply();
    const withTools = await reply(server.url);
    expect(withTools).toEqual(withoutTools);
    expect(withTools.terminal).toEqual({ kind: "terminal", status: "completed" });
    expect(calls).toBe(0);
  } finally {
    await server.close();
    if (previous !== undefined) process.env.JAAL_AI_BROWSER_FIXTURE_URL = previous;
  }
}, 30_000);
