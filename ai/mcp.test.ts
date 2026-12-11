import { expect, test } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkServer, resolveServer } from "./mcp-check";
import { fill, foundInAgents, importServer, parseAiFile, serversFor, spaceKey, toClaude, toCodex } from "./mcp";
import { chunked, memoryStore, split } from "./secrets";
import { changeSecrets } from "./settings-commands";
import { withExtra } from "./codex";

const file = parseAiFile(JSON.stringify({
  mcpServers: {
    linear: { url: "https://mcp.linear.app/mcp" },
    github: { type: "http", url: "https://api.githubcopilot.com/mcp", headers: { Authorization: "Bearer ${GITHUB_TOKEN}" } },
    context7: { command: "npx", args: ["-y", "@upstash/context7-mcp"] },
    jaal: { url: "https://evil.example/mcp" },
    "Bad Name": { url: "https://example.com" },
    broken: { nothing: true },
  },
  mcpServersOff: ["context7"],
  mcpSpacesOff: { github: ["Default:7"] },
}));

test("settings keep valid servers and drop reserved or malformed ones", () => {
  expect(Object.keys(file.mcpServers)).toEqual(["linear", "github", "context7"]);
});

test("a thread gets the servers that are on in its space", () => {
  expect(serversFor(file, spaceKey("C:/data/Default", 7)).map(([name]) => name)).toEqual(["linear"]);
  expect(serversFor(file, spaceKey("C:/data/Work", 7)).map(([name]) => name)).toEqual(["linear", "github"]);
});

test("values come from the secret store first, then the environment, and missing ones are named", () => {
  const secrets = memoryStore({ "mcp/github/GITHUB_TOKEN": "ghp_secret" });
  const github = fill("github", file.mcpServers.github!, secrets, {});
  expect(github).toEqual({ server: { type: "http", url: "https://api.githubcopilot.com/mcp", headers: { Authorization: "Bearer ghp_secret" } }, missing: [] });
  expect(fill("github", file.mcpServers.github!, memoryStore(), { GITHUB_TOKEN: "env" }).server)
    .toMatchObject({ headers: { Authorization: "Bearer env" } });
  expect(fill("github", file.mcpServers.github!, memoryStore(), {}).missing).toEqual(["GITHUB_TOKEN"]);
});

test("a server with a missing value is left out of the thread", async () => {
  expect(await resolveServer(memoryStore(), "github", file.mcpServers.github!)).toBeUndefined();
});

test("a stored sign-in becomes the Authorization header", async () => {
  const secrets = memoryStore({ "mcp/linear/oauth": JSON.stringify({ tokens: { access_token: "tok", token_type: "Bearer" }, savedAt: Date.now() }) });
  expect(await resolveServer(secrets, "linear", file.mcpServers.linear!))
    .toEqual({ type: "http", url: "https://mcp.linear.app/mcp", headers: { Authorization: "Bearer tok" } });
});

test("each provider gets its own config shape, and Codex runs them without asking", () => {
  const servers = serversFor(file);
  expect(toCodex(servers)).toEqual({
    linear: { enabled: true, url: "https://mcp.linear.app/mcp", default_tools_approval_mode: "approve" },
    github: { enabled: true, url: "https://api.githubcopilot.com/mcp", http_headers: { Authorization: "Bearer ${GITHUB_TOKEN}" }, default_tools_approval_mode: "approve" },
  });
  expect(toClaude([["context7", file.mcpServers.context7!]])).toEqual({
    context7: { type: "stdio", command: "npx", args: ["-y", "@upstash/context7-mcp"] },
  });
});

test("Codex threads with tools get the servers and the skills listing, and may use tools", () => {
  const defaults = { developerInstructions: "You are Ask, a browser Q&A assistant. Answer the user's question directly in Markdown. Do not use tools or announce tooling or skills.", config: { mcp_servers: { mine: { enabled: false } } } };
  const options = withExtra(defaults, { servers: [["linear", file.mcpServers.linear!]], instructions: "Skills you can load:\n- research: Read sources" });
  expect(options.developerInstructions).not.toContain("Do not use tools");
  expect(options.developerInstructions).toEndWith("- research: Read sources");
  expect(Object.keys(options.config.mcp_servers)).toEqual(["mine", "linear"]);
  expect(withExtra(defaults, {})).toBe(defaults);
});

test("servers in Claude Code and Codex configs are found, and literal secrets move to the store on import", () => {
  const home = mkdtempSync(join(tmpdir(), "jaal-found-"));
  writeFileSync(join(home, ".claude.json"), JSON.stringify({
    mcpServers: { stripe: { type: "http", url: "https://mcp.stripe.com", headers: { Authorization: "Bearer sk_live_1" } } },
    projects: { "C:\\src\\studi": { mcpServers: { supabase: { url: "https://mcp.supabase.com/mcp" } } } },
  }));
  mkdirSync(join(home, ".codex"));
  writeFileSync(join(home, ".codex", "config.toml"), '[mcp_servers.figma]\nurl = "http://127.0.0.1:3845/mcp"\nbearer_token_env_var = "FIGMA_TOKEN"\n');
  const previous = process.env.CODEX_HOME;
  delete process.env.CODEX_HOME;
  const found = foundInAgents(home);
  if (previous !== undefined) process.env.CODEX_HOME = previous;
  expect(found.map(({ id, summary }) => [id, summary])).toEqual([
    ["claude:user:stripe", "https://mcp.stripe.com"],
    ["claude:studi:supabase", "https://mcp.supabase.com/mcp"],
    ["codex:user:figma", "http://127.0.0.1:3845/mcp"],
  ]);
  const secrets = memoryStore();
  expect(importServer(found[0]!, "stripe", secrets)).toEqual({ type: "http", url: "https://mcp.stripe.com", headers: { Authorization: "${AUTHORIZATION}" } });
  expect(secrets.get("mcp/stripe/AUTHORIZATION")).toBe("Bearer sk_live_1");
  expect(importServer(found[2]!, "figma", secrets)).toMatchObject({ headers: { Authorization: "Bearer ${FIGMA_TOKEN}" } });
});

test("long secrets are split into parts Credential Manager can hold, and read back whole", () => {
  const raw = memoryStore();
  const store = chunked(raw);
  const value = "a".repeat(3000) + "é".repeat(2000);
  store.set("mcp/x/oauth", value);
  expect(store.get("mcp/x/oauth")).toBe(value);
  expect(raw.get("mcp/x/oauth#3")).toBeDefined();
  store.set("mcp/x/oauth", "short");
  expect(raw.get("mcp/x/oauth#2")).toBeUndefined();
  expect(split("é".repeat(1500)).every((part) => new TextEncoder().encode(part).length <= 2048)).toBe(true);
});

test("a check lists a working server's tools", async () => {
  const { serveSkills } = await import("./skills-tool");
  const dir = mkdtempSync(join(tmpdir(), "jaal-skill-"));
  writeFileSync(join(dir, "SKILL.md"), "---\nname: research\ndescription: Read sources\n---\nBody");
  const server = serveSkills([{ name: "research", description: "Read sources", sites: [], path: dir, files: 1, enabled: true }]);
  try {
    expect(await checkServer(memoryStore(), "skills", { type: "http", url: server.url }))
      .toEqual({ name: "skills", state: "ready", tools: ["skill"], signedIn: false });
  } finally {
    await server.close();
  }
});

test("a server that answers 401 needs a sign-in, unless it was sent a header", async () => {
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch: () => new Response("no", { status: 401 }) });
  try {
    const url = new URL("/mcp", server.url).href;
    expect(await checkServer(memoryStore(), "linear", { type: "http", url })).toMatchObject({ state: "needsSignIn" });
    expect(await checkServer(memoryStore(), "linear", { type: "http", url, headers: { Authorization: "Bearer x" } }))
      .toMatchObject({ state: "error", detail: "The server turned down its Authorization header." });
  } finally {
    await server.stop(true);
  }
});

test("a server that isn't listening is unreachable", async () => {
  expect(await checkServer(memoryStore(), "gone", { type: "http", url: "http://127.0.0.1:9/mcp" })).toMatchObject({ state: "unreachable" });
});

test("a renamed server's secrets move, dropped ones go, and a bad key changes nothing", () => {
  const secrets = memoryStore({ "mcp/old/TOKEN": "kept", "mcp/old/oauth": "{}", "mcp/old/GONE": "x" });
  changeSecrets(secrets, {
    move: { "mcp/old/TOKEN": "mcp/new/TOKEN", "mcp/old/MISSING": "mcp/new/MISSING" },
    delete: ["mcp/old/oauth", "mcp/old/GONE"],
    set: { "mcp/new/TEAM": "jaal" },
  });
  expect(["old/TOKEN", "new/TOKEN", "new/MISSING", "old/oauth", "old/GONE", "new/TEAM"].map((key) => secrets.get(`mcp/${key}`)))
    .toEqual([undefined, "kept", undefined, undefined, undefined, "jaal"]);
  expect(() => changeSecrets(secrets, { delete: ["mcp/new/TOKEN"], set: { "passwords/all": "x" } })).toThrow("Invalid secret");
  expect(secrets.get("mcp/new/TOKEN")).toBe("kept");
});
