import { randomUUID } from "node:crypto";

type Action = { type: string; ref: string } & Record<string, unknown>;

type BrowserRequest = { title: string } & (
  | { method: "tabs"; attach?: string }
  | { method: "open"; url: string }
  | { method: "snapshot" | "read" | "screenshot" | "sign_in" | "request_takeover"; tab: string }
  | { method: "find"; tab: string; text: string }
  | { method: "act"; tab: string; actions: Action[] });

const string = { type: "string" };
const number = { type: "number" };
const tab = { tab: string };
const title = { type: "string", minLength: 1, maxLength: 40 };

function object(properties: Record<string, unknown>) {
  return {
    type: "object", properties, required: Object.keys(properties), additionalProperties: false,
  };
}

const actionArguments = {
  click: {},
  fill: { text: string },
  press: { key: string },
  select: { label: string },
  scroll: { delta_x: number, delta_y: number },
};

const actions = {
  type: "array", minItems: 1, maxItems: 32,
  items: {
    oneOf: Object.entries(actionArguments).map(([type, args]) =>
      object({ type: { const: type }, ref: string, ...args })),
  },
};

export const browserTools = [
  {
    name: "tabs",
    description: "List tabs in this space, or attach one to this thread.",
    inputSchema: { ...object({ title, attach: string }), required: ["title"] },
  },
  { name: "open", description: "Open an HTTP(S) page under this thread.", inputSchema: object({ title, url: string }) },
  { name: "snapshot", description: "Read the page and its element refs.", inputSchema: object({ title, ...tab }) },
  { name: "act", description: "Apply actions by ref in order.", inputSchema: object({ title, ...tab, actions }) },
  { name: "read", description: "Read visible page text.", inputSchema: object({ title, ...tab }) },
  { name: "find", description: "Find page elements matching text.", inputSchema: object({ title, ...tab, text: string }) },
  { name: "screenshot", description: "Capture the tab as an image.", inputSchema: object({ title, ...tab }) },
  { name: "sign_in", description: "Ask the user to sign in.", inputSchema: object({ title, ...tab }) },
  { name: "request_takeover", description: "Give the user control of this tab.", inputSchema: object({ title, ...tab }) },
];

function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("Expected an object");
  }
  return value as Record<string, unknown>;
}

function exact(value: Record<string, unknown>, keys: string[]) {
  if (Object.keys(value).length !== keys.length || keys.some((key) => !Object.hasOwn(value, key))) {
    throw new Error("Unexpected browser tool arguments");
  }
}

function request(name: unknown, input: unknown): BrowserRequest {
  const args = record(input ?? {});
  if (typeof args.title !== "string" || !args.title.trim() || Array.from(args.title).length > 40 ||
      /[\p{Cc}\p{Cf}]/u.test(args.title)) {
    throw new Error("Provide a tool title of up to 40 characters");
  }
  const title = args.title.trim();
  if (name === "tabs") {
    exact(args, Object.hasOwn(args, "attach") ? ["title", "attach"] : ["title"]);
    if (args.attach !== undefined && (typeof args.attach !== "string" ||
        !/^\d{1,10}:\d{1,10}$/.test(args.attach))) {
      throw new Error("Expected a tab ID from this space");
    }
    return typeof args.attach === "string" ? { method: name, title, attach: args.attach } :
      { method: name, title };
  }
  if (name === "open") {
    exact(args, ["title", "url"]);
    if (typeof args.url !== "string" || args.url.length > 8192) throw new Error("Invalid URL");
    const url = new URL(args.url);
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) {
      throw new Error("Expected an HTTP(S) URL without credentials");
    }
    return { method: name, title, url: url.href };
  }
  if (name !== "snapshot" && name !== "screenshot" && name !== "read" &&
      name !== "find" && name !== "sign_in" && name !== "request_takeover" && name !== "act") {
    throw new Error("Unknown browser tool");
  }
  exact(args, name === "act" ? ["title", "tab", "actions"] :
    name === "find" ? ["title", "tab", "text"] : ["title", "tab"]);
  if (typeof args.tab !== "string" || !args.tab || args.tab.length > 128) {
    throw new Error("Invalid tab ID");
  }
  if (name === "find") {
    if (typeof args.text !== "string" || !args.text.trim() || args.text.length > 512) {
      throw new Error("Provide nonempty search text");
    }
    return { method: name, title, tab: args.tab, text: args.text };
  }
  if (name !== "act") return { method: name, title, tab: args.tab };
  if (!Array.isArray(args.actions) || args.actions.length < 1 || args.actions.length > 32) {
    throw new Error("Expected 1 to 32 browser actions");
  }
  const parsed = args.actions.map((input): Action => {
    const action = record(input);
    const { type, ref } = action;
    if (typeof type !== "string" || !Object.hasOwn(actionArguments, type) ||
        typeof ref !== "string" || !/^e[0-9]{1,20}$/.test(ref)) {
      throw new Error("Expected a supported action and an element ref");
    }
    const fields = actionArguments[type as keyof typeof actionArguments];
    exact(action, ["type", "ref", ...Object.keys(fields)]);
    for (const [key, schema] of Object.entries(fields)) {
      const value = action[key];
      if (schema.type === "string" ? typeof value !== "string" || value.length > 64_000 :
        typeof value !== "number" || !Number.isFinite(value)) {
        throw new Error("Invalid action argument");
      }
    }
    return { ...action, type, ref };
  });
  if (Buffer.byteLength(JSON.stringify(parsed)) > 64 * 1024) {
    throw new Error("The action batch exceeds the browser's size limit");
  }
  return { method: name, title, tab: args.tab, actions: parsed };
}

export function browserToolHandler(dispatch: (request: BrowserRequest) => Promise<unknown>) {
  return async (name: unknown, input: unknown) => {
    try {
      const call = request(name, input);
      const result = await dispatch(call);
      if (call.method === "act" && result && typeof result === "object" && "stopped" in result) {
        if (result.stopped === "Use sign_in") {
          return { isError: true, content: [{ type: "text", text: "Use sign_in" }] };
        }
        if (["page_blocked", "navigation_outside_grant", "unsupported_target"].includes(String(result.stopped))) {
          return { content: [{
            type: "text",
            text: JSON.stringify({ ...result, note: "This browser action is blocked. Do not try another route." }),
          }] };
        }
      }
      if (call.method === "screenshot" && typeof result === "string") {
        return { content: [{ type: "image", mimeType: "image/png", data: result }] };
      }
      return { content: [{ type: "text", text: JSON.stringify(result) ?? "null" }] };
    } catch (error) {
      return { isError: true, content: [{ type: "text", text: String(error) }] };
    }
  };
}


export function serveBrowserTools(dispatch: (request: BrowserRequest) => Promise<unknown>) {
  const path = "/" + randomUUID();
  const call = browserToolHandler(dispatch);
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    maxRequestBodySize: 256 * 1024,
    idleTimeout: 0,
    async fetch(request) {
      if (new URL(request.url).pathname !== path || request.headers.has("origin") ||
          request.headers.get("host") !== server.url.host) {
        return new Response(null, { status: 404 });
      }
      if (request.method !== "POST") return new Response(null, { status: 405 });
      const data = await request.json().catch(() => null);
      const frame = typeof data === "object" && data !== null
        ? data as { id?: unknown; jsonrpc?: unknown; method?: unknown; params?: { name?: unknown; arguments?: unknown } }
        : null;
      const reply = (body: object) => Response.json({ jsonrpc: "2.0", id: frame?.id ?? null, ...body });
      if (!frame || frame.jsonrpc !== "2.0" || typeof frame.method !== "string") {
        return reply({ error: { code: -32600, message: "Invalid MCP request" } });
      }
      if (frame.id === undefined) return new Response(null, { status: 202 });
      switch (frame.method) {
        case "initialize":
          return reply({
            result: {
              protocolVersion: "2025-03-26",
              serverInfo: { name: "jaal", version: "1" },
              capabilities: { tools: {} },
            },
          });
        case "ping":
          return reply({ result: {} });
        case "tools/list":
          return reply({ result: { tools: browserTools } });
        case "tools/call":
          return reply({ result: await call(frame.params?.name, frame.params?.arguments) });
        default:
          return reply({ error: { code: -32601, message: "Unknown MCP method" } });
      }
    },
  });
  return { url: new URL(path, server.url).href, close: () => server.stop(true) };
}
