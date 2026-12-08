import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { SSEClientTransport } from "@modelcontextprotocol/sdk/client/sse.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { WebStandardStreamableHTTPServerTransport } from "@modelcontextprotocol/sdk/server/webStandardStreamableHttp.js";
import { CallToolRequestSchema, ListToolsRequestSchema, type ListToolsResult } from "@modelcontextprotocol/sdk/types.js";
import type { TurnToolBudget } from "./turn-tool-budget";

const namePattern = /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$/;
const variable = /\$\{([A-Za-z_][A-Za-z0-9_]*)\}/g;
const reserved = new Set(["jaal", "jaal-skills"]);
const serverWaitMs = 1500;
type Transport = StdioClientTransport | SSEClientTransport | StreamableHTTPClientTransport;
type Skills = { instructions: string; get(name: string): string | undefined };
type Source = {
  list(): Promise<ListToolsResult>;
  call(name: string, args: Record<string, unknown>): Promise<unknown>;
  close(): Promise<void>;
};

function object(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown> : undefined;
}

function expand(value: string, secret: (name: string) => string | undefined) {
  return value.replace(variable, (_, name: string) => {
    const resolved = secret(name);
    if (resolved === undefined) throw new Error("A required MCP credential is unavailable.");
    return resolved;
  });
}

function properties(input: unknown, secret: (name: string) => string | undefined, headers = false) {
  const values = object(input);
  return Object.fromEntries(Object.entries(values ?? {}).map(([key, value]) => {
    if (typeof value !== "string") throw new Error("Expected an MCP setting string.");
    if (headers && /authorization|cookie|token|api[-_]?key/i.test(key) && !value.includes("${")) {
      throw new Error("MCP credentials must use a secret reference.");
    }
    return [key, expand(value, secret)];
  }));
}

function transport(config: Record<string, unknown>, secret: (name: string) => string | undefined): Transport | undefined {
  if (typeof config.url === "string") {
    const url = new URL(expand(config.url, secret));
    if (url.protocol !== "http:" && url.protocol !== "https:" || url.username || url.password) return;
    const requestInit = { headers: properties(config.headers, secret, true) };
    return (config.type === "sse" || config.type === undefined && url.pathname.endsWith("/sse"))
      ? new SSEClientTransport(url, { requestInit }) : new StreamableHTTPClientTransport(url, { requestInit });
  }
  if (typeof config.command !== "string") return;
  const args = Array.isArray(config.args) ? config.args.map((arg: unknown) => {
    if (typeof arg !== "string") throw new Error("Expected an MCP command argument.");
    return expand(arg, secret);
  }) : [];
  return new StdioClientTransport({
    command: expand(config.command, secret), args, env: properties(config.env, secret),
    stderr: "ignore",
  });
}

function upstream(candidate: Transport): Source {
  const client = new Client({ name: "jaal", version: "1" });
  let connected: Promise<void> | undefined;
  const ready = () => connected ??= client.connect(candidate, { timeout: serverWaitMs }).catch(async () => {
    await client.close().catch(() => {});
    throw new Error("This MCP server is unavailable.");
  });
  return {
    async list() {
      try {
        await ready();
        return await client.listTools(undefined, { timeout: serverWaitMs });
      } catch {
        return { tools: [] };
      }
    },
    async call(name, args) {
      await ready();
      try {
        return await client.callTool({ name, arguments: args }, undefined, { timeout: 25_000 });
      } catch {
        throw new Error("The MCP tool did not return a result.");
      }
    },
    close: () => client.close(),
  };
}

function skillSource(skills: Skills): Source {
  return {
    async list() {
      return { tools: [{
        name: "skill", description: "Read a skill listed in this thread's instructions.",
        inputSchema: { type: "object", properties: { name: { type: "string" } }, required: ["name"] },
      }] };
    },
    async call(tool, args) {
      const text = tool === "skill" && typeof args.name === "string" ? skills.get(args.name) : undefined;
      if (!text) throw new Error("This skill is unavailable in this thread.");
      return { content: [{ type: "text", text }] };
    },
    async close() {},
  };
}

function relay(source: Source, budget: TurnToolBudget) {
  const path = "/" + crypto.randomUUID();
  const server = Bun.serve({
    hostname: "127.0.0.1", port: 0, maxRequestBodySize: 256 * 1024,
    async fetch(request) {
      if (new URL(request.url).pathname !== path || request.headers.has("origin") ||
          request.headers.get("host") !== server.url.host) return new Response(null, { status: 404 });
      const protocol = new Server({ name: "jaal-tools", version: "1" }, { capabilities: { tools: {} } });
      protocol.setRequestHandler(ListToolsRequestSchema, () => source.list());
      protocol.setRequestHandler(CallToolRequestSchema, async ({ params }) => {
        let quota;
        try {
          quota = budget.reserve(params.name, params.arguments, false);
          const result = await source.call(params.name, params.arguments ?? {});
          const value = object(result);
          if (!value) throw new Error("The MCP server returned an invalid result.");
          quota.result(JSON.stringify(value));
          return value;
        } catch (error) {
          quota?.failed();
          return { isError: true, content: [{ type: "text", text: error instanceof Error ? error.message : "MCP tool failed." }] };
        }
      });
      const connection = new WebStandardStreamableHTTPServerTransport({ enableJsonResponse: true });
      await protocol.connect(connection);
      try {
        return await connection.handleRequest(request);
      } finally {
        await protocol.close();
      }
    },
  });
  return { url: new URL(path, server.url).href, async close() { await server.stop(true); await source.close(); } };
}

export function serveThreadTools(
  configs: unknown,
  disabled: string[],
  skills: Skills,
  budget: TurnToolBudget,
  secret: (name: string) => string | undefined = () => undefined,
) {
  const servers: Record<string, string> = {};
  const relays: ReturnType<typeof relay>[] = [];
  const add = (name: string, source: Source) => {
    const server = relay(source, budget);
    servers[name] = server.url;
    relays.push(server);
  };
  for (const [name, candidate] of Object.entries(object(configs) ?? {})) {
    const config = object(candidate);
    if (!config || config.enabled === false || !namePattern.test(name) || reserved.has(name) || disabled.includes(name)) continue;
    try {
      const connection = transport(config, secret);
      if (connection) add(name, upstream(connection));
    } catch {
      // One broken optional server must not stop the provider turn.
    }
  }
  if (skills.instructions) add("jaal-skills", skillSource(skills));
  return { servers, close: () => Promise.allSettled(relays.map((server) => server.close())) };
}
