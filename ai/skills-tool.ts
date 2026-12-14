// The run-local MCP server that gives a thread its one `skill` tool. It has
// the same guards as jaal's browser server: a random path, loopback only, no
// browser origin. Each provider gets it under the name `jaal-skills`.
import { randomUUID } from "node:crypto";
import { type Skill, skillBody } from "./skills";

export const SKILLS_SERVER = "jaal-skills";

export function serveSkills(skills: Skill[], used: (name: string) => void = () => {}) {
  const path = "/" + randomUUID();
  const tool = {
    name: "skill",
    description: "Load a skill's instructions by name. Follow them for the rest of the task.",
    inputSchema: {
      type: "object",
      properties: { name: { type: "string", enum: skills.map((skill) => skill.name) } },
      required: ["name"],
      additionalProperties: false,
    },
  };
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    maxRequestBodySize: 64 * 1024,
    async fetch(request) {
      if (new URL(request.url).pathname !== path || request.headers.has("origin") ||
          request.headers.get("host") !== server.url.host) {
        return new Response(null, { status: 404 });
      }
      if (request.method !== "POST") return new Response(null, { status: 405 });
      const data = await request.json().catch(() => null);
      const frame = typeof data === "object" && data !== null
        ? data as { id?: unknown; jsonrpc?: unknown; method?: unknown; params?: { name?: unknown; arguments?: { name?: unknown } } }
        : null;
      const reply = (body: object) => Response.json({ jsonrpc: "2.0", id: frame?.id ?? null, ...body });
      if (!frame || frame.jsonrpc !== "2.0" || typeof frame.method !== "string") {
        return reply({ error: { code: -32600, message: "Invalid MCP request" } });
      }
      if (frame.id === undefined) return new Response(null, { status: 202 });
      switch (frame.method) {
        case "initialize":
          return reply({ result: { protocolVersion: "2025-03-26", serverInfo: { name: SKILLS_SERVER, version: "1" }, capabilities: { tools: {} } } });
        case "ping":
          return reply({ result: {} });
        case "tools/list":
          return reply({ result: { tools: [tool] } });
        case "tools/call": {
          const skill = frame.params?.name === "skill" ? skills.find((entry) => entry.name === frame.params?.arguments?.name) : undefined;
          if (!skill) return reply({ result: { isError: true, content: [{ type: "text", text: "No skill by that name" }] } });
          used(skill.name);
          return reply({ result: { content: [{ type: "text", text: skillBody(skill) }] } });
        }
        default:
          return reply({ error: { code: -32601, message: "Unknown MCP method" } });
      }
    },
  });
  return { url: new URL(path, server.url).href, close: () => server.stop(true) };
}
