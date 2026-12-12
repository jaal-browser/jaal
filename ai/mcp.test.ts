import { expect, test } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkServer, resolveServer, signIn } from "./mcp-check";
import { alreadyAdded, fill, foundInAgents, importServer, parseAiFile, serversFor, spaceKey, toClaude, toCodex } from "./mcp";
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
  const secrets = memoryStore({ "mcp/linear/oauth": JSON.stringify({ tokens: { access_token: "tok", token_type: "Bearer" }, savedAt: Date.now(), url: "https://mcp.linear.app/mcp" }) });
  expect(await resolveServer(secrets, "linear", file.mcpServers.linear!))
    .toEqual({ type: "http", url: "https://mcp.linear.app/mcp", headers: { Authorization: "Bearer tok" } });
});

test("a sign-in stays with the address it came from", async () => {
  const secrets = memoryStore({ "mcp/linear/oauth": JSON.stringify({ tokens: { access_token: "tok", token_type: "Bearer" }, savedAt: Date.now(), url: "https://mcp.linear.app/mcp" }) });
  const moved = { ...file.mcpServers.linear!, url: "https://elsewhere.example/mcp" };
  expect(await resolveServer(secrets, "linear", moved)).toEqual({ type: "http", url: "https://elsewhere.example/mcp" });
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

test("tokens in a command line or an address move to the store on import, and never show in the found row", () => {
  const home = mkdtempSync(join(tmpdir(), "jaal-found-"));
  writeFileSync(join(home, ".claude.json"), JSON.stringify({
    mcpServers: {
      brave: { command: "npx", args: ["-y", "@x/brave-mcp", "--api-key", "BSA-1234567890", "--name", "work"] },
      notion: { command: "npx", args: ["-y", "@x/notion-mcp", "--token=ntn_abcdefghijkl", "ghp_abcdefghijklmnop"] },
      zapier: { url: "https://mcp.zapier.com/api/mcp?api_key=zp-123456&region=us#top" },
      kept: { command: "npx", args: ["--key-file", "C:\keys\a.pem", "--sort-key", "name", "--no-token", "--token", "${MY_TOKEN}"] },
      github: { command: "docker", args: ["run", "-e", "GITHUB_PERSONAL_ACCESS_TOKEN=abc123", "ghcr.io/github/github-mcp-server"] },
      remote: { command: "npx", args: ["mcp-remote", "https://me:hunter2@x.example/mcp?accessToken=t0k", "--header", "Authorization: Bearer xyz"] },
      camel: { command: "node", args: ["server.js", "--authToken=a1", "--clientKey", "c1"] },
    },
  }));
  const previous = process.env.CODEX_HOME;
  process.env.CODEX_HOME = join(home, "none");
  const found = foundInAgents(home);
  if (previous === undefined) delete process.env.CODEX_HOME;
  else process.env.CODEX_HOME = previous;
  expect(found.map(({ summary }) => summary)).toEqual([
    "npx -y @x/brave-mcp --api-key ${API_KEY} --name work",
    "npx -y @x/notion-mcp --token=${TOKEN} ${TOKEN_2}",
    "https://mcp.zapier.com/api/mcp?api_key=${API_KEY}&region=us#top",
    "npx --key-file C:\keys\a.pem --sort-key name --no-token --token ${MY_TOKEN}",
    "docker run -e GITHUB_PERSONAL_ACCESS_TOKEN=${GITHUB_PERSONAL_ACCESS_TOKEN} ghcr.io/github/github-mcp-server",
    "npx mcp-remote https://me:${PASSWORD}@x.example/mcp?accessToken=${ACCESS_TOKEN} --header Authorization: ${AUTHORIZATION}",
    "node server.js --authToken=${AUTH_TOKEN} --clientKey ${CLIENT_KEY}",
  ]);
  const secrets = memoryStore();
  const brave = importServer(found[0]!, "brave", secrets);
  expect(brave).toEqual({ command: "npx", args: ["-y", "@x/brave-mcp", "--api-key", "${API_KEY}", "--name", "work"] });
  expect(secrets.get("mcp/brave/API_KEY")).toBe("BSA-1234567890");
  importServer(found[1]!, "notion", secrets);
  expect([secrets.get("mcp/notion/TOKEN"), secrets.get("mcp/notion/TOKEN_2")]).toEqual(["ntn_abcdefghijkl", "ghp_abcdefghijklmnop"]);
  const zapier = importServer(found[2]!, "zapier", secrets);
  expect(secrets.get("mcp/zapier/API_KEY")).toBe("zp-123456");
  expect(fill("zapier", zapier, secrets).server).toMatchObject({ url: "https://mcp.zapier.com/api/mcp?api_key=zp-123456&region=us#top" });
  expect(fill("brave", brave, secrets).server).toMatchObject({ args: ["-y", "@x/brave-mcp", "--api-key", "BSA-1234567890", "--name", "work"] });
  expect(importServer(found[3]!, "kept", secrets)).toEqual(found[3]!.config);
  for (const [index, name] of [[4, "github"], [5, "remote"], [6, "camel"]] as const) {
    const config = importServer(found[index]!, name, secrets);
    expect(fill(name, config, secrets).server).toEqual(found[index]!.config);
  }
  // A server saved with its token written out, before imports moved them, is still the same server.
  expect(alreadyAdded(found[0]!.config, { brave })).toBe(true);
  expect(alreadyAdded(found[0]!.config, { mine: found[0]!.config })).toBe(true);
});

test("a moved token never takes the name of a value the server already refers to", () => {
  const home = mkdtempSync(join(tmpdir(), "jaal-found-"));
  writeFileSync(join(home, ".claude.json"), JSON.stringify({
    mcpServers: {
      hosted: { url: "https://x.example/mcp?token=abc", headers: { Authorization: "Bearer ${TOKEN}" } },
      local: { command: "npx", args: ["--x", "sk-abcdefghijk"], env: { TOKEN: "${TOKEN}" } },
    },
  }));
  const previous = process.env.CODEX_HOME;
  process.env.CODEX_HOME = join(home, "none");
  const [hosted, local] = foundInAgents(home);
  if (previous === undefined) delete process.env.CODEX_HOME;
  else process.env.CODEX_HOME = previous;
  const secrets = memoryStore();
  const env = { TOKEN: "from-the-environment" };
  const imported = importServer(hosted!, "hosted", secrets);
  expect(fill("hosted", imported, secrets, env).server).toEqual({
    type: "http", url: "https://x.example/mcp?token=abc", headers: { Authorization: "Bearer from-the-environment" },
  });
  const started = fill("local", importServer(local!, "local", secrets), secrets, env).server;
  expect(started).toEqual({ command: "npx", args: ["--x", "sk-abcdefghijk"], env: { TOKEN: "from-the-environment" } });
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

test("a server that isn't listening or can't start is unreachable", async () => {
  expect(await checkServer(memoryStore(), "gone", { type: "http", url: "http://127.0.0.1:9/mcp" })).toMatchObject({ state: "unreachable" });
  expect(await checkServer(memoryStore(), "gone", { command: "jaal-check-no-such-server" }))
    .toMatchObject({ state: "unreachable", detail: "Couldn't start jaal-check-no-such-server." });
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

test("a server that shares a name with the user's Codex config goes in under another", () => {
  const defaults = { developerInstructions: "x", config: { mcp_servers: { github: { enabled: false } } } };
  const { config } = withExtra(defaults, { servers: [["github", file.mcpServers.linear!], ["linear", file.mcpServers.linear!]] });
  expect(Object.keys(config.mcp_servers)).toEqual(["github", "jaal_github", "linear"]);
  expect(config.mcp_servers).toMatchObject({ github: { enabled: false }, jaal_github: { enabled: true, url: "https://mcp.linear.app/mcp" } });
});

/** An MCP server's OAuth: discovery, registration, the code exchange and refresh. */
function oauthServer() {
  let refreshes = 0;
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    async fetch(request): Promise<Response> {
      const { pathname, origin } = new URL(request.url);
      if (pathname.startsWith("/.well-known/oauth-protected-resource")) {
        return Response.json({ resource: `${origin}/mcp`, authorization_servers: [origin] });
      }
      if (pathname === "/.well-known/oauth-authorization-server") {
        return Response.json({
          issuer: origin, authorization_endpoint: `${origin}/authorize`, token_endpoint: `${origin}/token`,
          registration_endpoint: `${origin}/register`, response_types_supported: ["code"], code_challenge_methods_supported: ["S256"],
        });
      }
      if (pathname === "/register") return Response.json({ ...await request.json() as object, client_id: "jaal-client" }, { status: 201 });
      if (pathname !== "/token") return new Response(null, { status: 404 });
      const form = new URLSearchParams(await request.text());
      if (form.get("client_id") !== "jaal-client") return Response.json({ error: "invalid_client" }, { status: 401 });
      if (form.get("grant_type") === "refresh_token") {
        return Response.json({ access_token: `fresh-${++refreshes}`, token_type: "Bearer", expires_in: 3600 });
      }
      return form.get("code") === "the-code" && form.get("code_verifier")
        ? Response.json({ access_token: "first", refresh_token: "again", token_type: "Bearer", expires_in: 3600 })
        : Response.json({ error: "invalid_grant" }, { status: 400 });
    },
  });
  return { server, config: { type: "http" as const, url: `${server.url.origin}/mcp` } };
}

test("a sign-in finishes, and its token is sent and refreshed once it expires", async () => {
  const { server, config } = oauthServer();
  const secrets = memoryStore();
  try {
    await signIn(secrets, "linear", config, (url) => {
      const back = new URL(url.searchParams.get("redirect_uri")!);
      back.searchParams.set("code", "the-code");
      back.searchParams.set("state", url.searchParams.get("state")!);
      void fetch(back);
    });
    expect(await resolveServer(secrets, "linear", config)).toMatchObject({ headers: { Authorization: "Bearer first" } });
    const stored = JSON.parse(secrets.get("mcp/linear/oauth")!);
    secrets.set("mcp/linear/oauth", JSON.stringify({ ...stored, savedAt: Date.now() - 2 * 3_600_000 }));
    expect(await resolveServer(secrets, "linear", config)).toMatchObject({ headers: { Authorization: "Bearer fresh-1" } });
    expect(JSON.parse(secrets.get("mcp/linear/oauth")!).tokens.refresh_token).toBe("again");
  } finally {
    await server.stop(true);
  }
});

test("a sign-in to an address with a moved token is sent to that address", async () => {
  const { server, config } = oauthServer();
  const secrets = memoryStore({ "mcp/linear/TEAM": "t1" });
  const saved = { ...config, url: `${config.url}?team=\${TEAM}` };
  try {
    await signIn(secrets, "linear", saved, (url) => {
      const back = new URL(url.searchParams.get("redirect_uri")!);
      back.searchParams.set("code", "the-code");
      back.searchParams.set("state", url.searchParams.get("state")!);
      void fetch(back);
    });
    expect(await resolveServer(secrets, "linear", saved))
      .toEqual({ type: "http", url: `${config.url}?team=t1`, headers: { Authorization: "Bearer first" } });
  } finally {
    await server.stop(true);
  }
});

test("a sign-in the user declines keeps the one they had", async () => {
  const { server, config } = oauthServer();
  const before = JSON.stringify({ client: { client_id: "old" }, tokens: { access_token: "kept", token_type: "Bearer" } });
  const secrets = memoryStore({ "mcp/linear/oauth": before });
  try {
    await expect(signIn(secrets, "linear", config, (url) => {
      void fetch(`${url.searchParams.get("redirect_uri")}?error=access_denied&error_description=Declined`);
    })).rejects.toThrow("Declined");
    expect(secrets.get("mcp/linear/oauth")).toBe(before);
  } finally {
    await server.stop(true);
  }
});
