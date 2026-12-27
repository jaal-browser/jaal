import { expect, test } from "bun:test";
import { browserToolHandler, browserTools, normalizeBrowserToolResult, parseBrowserTool, serveBrowserTools } from "./browser-tools";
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
    // sign_in answers carry only a documented status, so `{ok: true}` reads
    // as an unknown one and goes to the user.
    const text = name === "sign_in" ? '{"status":"needs_user"}' : '{"ok":true}';
    expect(await call(name, { ...args, title })).toEqual({ content: [{ type: "text", text }] });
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
  expect((await call("sign_in", { tab: "a", title, hint: "x".repeat(129) })).isError).toBe(true);
  expect((await call("sign_in", { tab: "a", title, password: "x" })).isError).toBe(true);
  expect(dispatched).toHaveLength(9);
  await call("tabs", { title, close: "temporary" });
  expect(dispatched.at(-1)).toEqual({ method: "tabs", title, close: "temporary" });
  expect((await call("tabs", { title, close: "a", attach: "9:2" })).isError).toBe(true);
  expect((await call("tabs", { title, close: "" })).isError).toBe(true);
  expect(() => parseBrowserTool("tabs", { title, close: "a" }, true)).toThrow();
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

test("only an outside agent's fill takes a secret by name", () => {
  const act = (action: Record<string, unknown>, outside: boolean) => () =>
    parseBrowserTool("act", { title: "Fill", tab: "a", actions: [action] }, outside);
  const fill = { type: "fill", ref: "e2", text: { secret: "SITE_KEY" } };
  expect(act(fill, true)).not.toThrow();
  expect(act(fill, false)).toThrow("Invalid action argument");
  for (const text of [{ secret: "a b" }, { secret: "KEY", more: 1 }, { secret: 4 }, ["KEY"], null]) {
    expect(act({ ...fill, text }, true)).toThrow("Invalid action argument");
  }
  expect(act({ type: "select", ref: "e2", label: { secret: "KEY" } }, true)).toThrow("Invalid action argument");
});

test("password input points the agent to sign-in", async () => {
  const call = browserToolHandler(async () => ({ stopped: "Use sign_in", diffs: [] }));
  expect(await call("act", {
    title: "Entering a password", tab: "a",
    actions: [{ type: "fill", ref: "e2", text: "fixture password" }],
  })).toEqual({ isError: true, content: [{ type: "text", text: "Use sign_in" }] });
});

test("an outside snapshot lists the page's controls, not every accessibility node", () => {
  // The engine's tree for <label>Field 1<input></label>: the label's text
  // comes before the textbox and carries the same name.
  const page = {
    tab: "t1",
    nodes: [
      { ref: "e1", role: "RootWebArea", name: "A5 form", children: ["e2"] },
      { ref: "e2", role: "form", name: "", children: ["e3", "e13"] },
      { ref: "e3", role: "LabelText", name: "", children: ["e14", "e15"] },
      { ref: "e13", role: "button", name: "Submit fixture", actionable: true, children: ["e30"] },
      { ref: "e14", role: "StaticText", name: "Field 1", actionable: true, children: ["e31"] },
      { ref: "e15", role: "textbox", name: "Field 1", actionable: true, value: "typed by the user" },
      { ref: "e30", role: "StaticText", name: "Submit fixture", actionable: true },
      { ref: "e31", role: "InlineTextBox", name: "Field 1", actionable: false },
    ],
  };
  for (const call of [
    { method: "open", url: "http://127.0.0.1/", title: "Open" },
    { method: "snapshot", tab: "t1", title: "Read" },
  ] as const) {
    const result = normalizeBrowserToolResult(call, page) as { tab: string; nodes: { ref: string; role: string; name?: string }[] };
    expect(result.tab).toBe("t1");
    expect(result.nodes.map(({ ref, role, name }) => [ref, role, name])).toEqual([
      ["e2", "form", undefined], ["e15", "textbox", "Field 1"], ["e13", "button", "Submit fixture"],
    ]);
    expect(JSON.stringify(result)).not.toContain("typed by the user");
  }
  const scoped = normalizeBrowserToolResult({ method: "snapshot", tab: "t1", title: "Read", within: "e3" }, page) as
    { nodes: { ref: string }[] };
  expect(scoped.nodes.map(({ ref }) => ref)).toEqual(["e3", "e15"]);
  expect(() => normalizeBrowserToolResult({ method: "snapshot", tab: "t1", title: "Read", within: "e99" }, page))
    .toThrow("Stale ref");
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
      .toEqual([
        "tabs", "open", "snapshot", "act", "read", "find", "screenshot",
        "list_accounts", "sign_in", "request_takeover",
      ]);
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

function textOf(result: { content: object[] }): string {
  const part = result.content[0];
  if (!part || !("text" in part) || typeof part.text !== "string") throw new Error("no text part");
  return part.text;
}

test("sign_in passes the hint and returns only the documented fields", async () => {
  const secret = "hunter2-Sup3r$ecret";
  const sent: unknown[] = [];
  const call = browserToolHandler(async (request) => {
    sent.push(request);
    if (request.method === "list_accounts") {
      return [{ id: "a1", username: "ada", label: "github.com", source: "jaal", password: secret }];
    }
    return { status: "signed_in", account: { username: "ada", label: "github.com", password: secret }, cookie: secret };
  });
  const title = "Signing in";
  const listed = await call("list_accounts", { tab: "t", title });
  expect(JSON.parse(textOf(listed))).toEqual([
    { id: "a1", username: "ada", label: "github.com", source: "jaal" },
  ]);
  const signed = await call("sign_in", { tab: "t", title, hint: "work" });
  expect(sent.at(-1)).toEqual({ method: "sign_in", title, tab: "t", hint: "work" });
  expect(JSON.parse(textOf(signed))).toEqual({
    status: "signed_in", account: { username: "ada", label: "github.com" },
  });
  for (const result of [listed, signed]) expect(JSON.stringify(result)).not.toContain(secret);
});

test("every documented sign-in status reaches the agent and nothing else does", async () => {
  const statuses = [
    "signed_in", "filled", "needs_code", "needs_user", "denied",
    "no_account", "no_signin_form", "wrong_site", "locked",
  ];
  for (const status of [...statuses, "logged_in_probably"]) {
    const call = browserToolHandler(async () => ({ status }));
    const result = await call("sign_in", { tab: "t", title: "Signing in" });
    const expected = statuses.includes(status) ? status : "needs_user";
    expect(JSON.parse(textOf(result))).toEqual({ status: expected });
  }
});

test("without a browser fixture the fake replays the recorded reply even with browser tools on", async () => {
  const previous = process.env.JAAL_AI_BROWSER_FIXTURE_URL;
  const previousPace = process.env.JAAL_AI_FAKE_FRAME_MS;
  delete process.env.JAAL_AI_BROWSER_FIXTURE_URL;
  process.env.JAAL_AI_FAKE_FRAME_MS = "0";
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
    if (previousPace === undefined) delete process.env.JAAL_AI_FAKE_FRAME_MS;
    else process.env.JAAL_AI_FAKE_FRAME_MS = previousPace;
  }
});
