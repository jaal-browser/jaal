import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { expect, test } from "bun:test";
import { serveThreadTools } from "./thread-mcp";
import { turnToolBudget } from "./turn-tool-budget";

async function connect(url: string) {
  const client = new Client({ name: "fixture", version: "1" });
  await client.connect(new StreamableHTTPClientTransport(new URL(url)));
  return client;
}

test("one unreachable server leaves the thread's other tools usable", async () => {
  let forwarded = 0;
  const unavailable = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch() {
    forwarded++;
    return new Response(null, { status: 503 });
  } });
  const tools = serveThreadTools({
    unavailable: { url: unavailable.url.href },
    disabled: { url: unavailable.url.href },
    hostOnly: { url: unavailable.url.href, enabled: false },
    withSecret: { url: unavailable.url.href, headers: { Authorization: "Bearer ${UNAVAILABLE_TOKEN}" } },
  }, ["disabled"], {
    instructions: "- example: A local recipe\n",
    get: (name) => name === "example" ? "Read this recipe." : undefined,
  }, turnToolBudget());
  const bad = await connect(tools.servers.unavailable);
  const good = await connect(tools.servers["jaal-skills"]);
  try {
    expect(Object.keys(tools.servers)).toEqual(["unavailable", "jaal-skills"]);
    expect((await bad.listTools()).tools).toEqual([]);
    expect(forwarded).toBeGreaterThan(0);
    expect((await good.listTools()).tools.map((tool) => tool.name)).toEqual(["skill"]);
    expect(await good.callTool({ name: "skill", arguments: { name: "example" } })).toEqual({
      content: [{ type: "text", text: "Read this recipe." }],
    });
    expect(await good.callTool({ name: "skill", arguments: { name: "secret" } })).toMatchObject({ isError: true });
  } finally {
    await bad.close();
    await good.close();
    await tools.close();
    await unavailable.stop(true);
  }
});

test("tool limits reject a step before dispatch and leave later steps usable", () => {
  const budget = turnToolBudget();
  let calls = 0;
  const dispatch = (name: string, input: unknown) => {
    const ticket = budget.reserve(name, input, true);
    calls++;
    ticket.result("ok");
  };
  expect(() => dispatch("act", { actions: new Array(21).fill({}) })).toThrow("20 actions");
  expect(() => dispatch("read", "x".repeat(70_000))).toThrow("64 KiB");
  expect(calls).toBe(0);
  for (let i = 0; i < 64; ++i) dispatch("read", {});
  expect(() => dispatch("read", {})).toThrow("tool budget");
  expect(calls).toBe(64);
  expect(() => turnToolBudget().reserve("sign_in", {}, true).result("word ".repeat(41))).toThrow("40 tokens");
});

test("the MCP relay returns an error for oversized arguments before calling the configured server", async () => {
  let calls = 0;
  const upstream = Bun.serve({
    hostname: "127.0.0.1", port: 0,
    async fetch(request) {
      if (request.method !== "POST") return new Response(null, { status: 405 });
      const frame = await request.json() as { id?: string | number; method: string };
      if (frame.id === undefined) return new Response(null, { status: 202 });
      const answer = (result: unknown) => Response.json({ jsonrpc: "2.0", id: frame.id, result });
      if (frame.method === "initialize") return answer({
        protocolVersion: "2025-11-25", capabilities: { tools: {} }, serverInfo: { name: "fixture", version: "1" },
      });
      if (frame.method === "tools/call") {
        calls++;
        return answer({ content: [{ type: "text", text: "Fixture reply" }] });
      }
      return answer({ tools: [] });
    },
  });
  const tools = serveThreadTools({ fixture: { url: upstream.url.href } }, [],
    { instructions: "", get: () => undefined }, turnToolBudget());
  const client = await connect(tools.servers.fixture);
  try {
    expect(await client.callTool({ name: "read", arguments: { text: "x".repeat(70_000) } })).toEqual({
      isError: true, content: [{ type: "text", text: "Tool arguments exceed 64 KiB." }],
    });
    expect(calls).toBe(0);
    expect(await client.callTool({ name: "read", arguments: { text: "ok" } })).toEqual({
      content: [{ type: "text", text: "Fixture reply" }],
    });
    expect(calls).toBe(1);
  } finally {
    await client.close();
    await tools.close();
    await upstream.stop(true);
  }
});
