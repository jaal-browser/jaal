// The user's MCP servers (docs/ai.md, "Tools, MCP and skills per thread").
// Settings › AI › Tools writes them to `<user data>/jaal-ai/settings.json` in
// T3 Code's `mcpServers` shape, so a server's own docs paste in. Values like
// `${LINEAR_TOKEN}` come from Windows Credential Manager, then the
// environment. Threads never load the servers in the user's own Claude Code
// or Codex config; "Found in your agents" offers to copy them in.
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";
import type { SecretStore } from "./secrets";

export type HttpServer = { type?: "http" | "sse"; url: string; headers?: Record<string, string> };
export type StdioServer = { type?: "stdio"; command: string; args?: string[]; env?: Record<string, string> };
export type McpServerConfig = HttpServer | StdioServer;

/** The parts of settings.json that jaal-ai reads. The browser is its only writer. */
export interface AiFile {
  mcpServers: Record<string, McpServerConfig>;
  /** Servers turned off everywhere. */
  mcpServersOff: string[];
  /** Servers turned off in a space, as `<profile folder>:<space id>`. */
  mcpSpacesOff: Record<string, string[]>;
  disabledSkills: string[];
}

/** The user's home, where Claude Code and Codex keep their configs. Checks point it at a fixture. */
export const agentsHome = () => process.env.JAAL_AI_HOME ?? homedir();

export const NAME = /^[a-z][a-z0-9_-]{0,39}$/;
/** Names jaal's own run-local servers take in every session. */
export const RESERVED = ["jaal", "jaal-skills"];

const strings = (value: unknown): Record<string, string> | undefined => {
  if (!value || typeof value !== "object" || Array.isArray(value)) return undefined;
  const entries = Object.entries(value).filter((entry): entry is [string, string] => typeof entry[1] === "string");
  return entries.length ? Object.fromEntries(entries) : undefined;
};

/** One server from the file, or undefined when it is neither a URL nor a command. */
function parseServer(value: unknown): McpServerConfig | undefined {
  if (!value || typeof value !== "object") return undefined;
  const raw = value as Record<string, unknown>;
  if (typeof raw.url === "string" && /^https?:\/\//i.test(raw.url)) {
    const headers = strings(raw.headers);
    return { ...(raw.type === "sse" ? { type: "sse" as const } : { type: "http" as const }), url: raw.url, ...(headers ? { headers } : {}) };
  }
  if (typeof raw.command === "string" && raw.command.trim()) {
    const args = Array.isArray(raw.args) ? raw.args.filter((arg): arg is string => typeof arg === "string") : [];
    const env = strings(raw.env);
    return { command: raw.command, ...(args.length ? { args } : {}), ...(env ? { env } : {}) };
  }
  return undefined;
}

export function isHttp(server: McpServerConfig): server is HttpServer {
  return "url" in server;
}

const list = (value: unknown) => Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];

export function parseAiFile(text: string): AiFile {
  let raw: Record<string, unknown> = {};
  try {
    const parsed = JSON.parse(text);
    if (parsed && typeof parsed === "object") raw = parsed;
  } catch {}
  const servers: Record<string, McpServerConfig> = {};
  const source = raw.mcpServers && typeof raw.mcpServers === "object" ? raw.mcpServers as Record<string, unknown> : {};
  for (const [name, value] of Object.entries(source)) {
    const server = parseServer(value);
    if (server && NAME.test(name) && !RESERVED.includes(name)) servers[name] = server;
  }
  const spaces: Record<string, string[]> = {};
  if (raw.mcpSpacesOff && typeof raw.mcpSpacesOff === "object") {
    for (const [name, value] of Object.entries(raw.mcpSpacesOff)) spaces[name] = list(value);
  }
  return { mcpServers: servers, mcpServersOff: list(raw.mcpServersOff), mcpSpacesOff: spaces, disabledSkills: list(raw.disabledSkills) };
}

export function readAiFile(userData: string): AiFile {
  const path = join(userData, "jaal-ai", "settings.json");
  return parseAiFile(existsSync(path) ? readFileSync(path, "utf8") : "{}");
}

/** The space key settings.json uses: the profile folder's name and the space's ID. */
export function spaceKey(profile: string, space: number) {
  return `${basename(profile)}:${space}`;
}

/** The servers a thread in this space gets, in the file's order. */
export function serversFor(file: AiFile, space?: string): [string, McpServerConfig][] {
  return Object.entries(file.mcpServers).filter(([name]) =>
    !file.mcpServersOff.includes(name) && !(space && file.mcpSpacesOff[name]?.includes(space)));
}

const secretKey = (server: string, name: string) => `mcp/${server}/${name}`;
export const oauthKey = (server: string) => `mcp/${server}/oauth`;

/** Every `${NAME}` the server's values use. */
export function variables(server: McpServerConfig): string[] {
  const values = isHttp(server) ? Object.values(server.headers ?? {}) : [...Object.values(server.env ?? {}), ...(server.args ?? [])];
  return [...new Set(values.flatMap((value) => [...value.matchAll(/\$\{([A-Za-z_][A-Za-z0-9_]*)\}/g)].map((match) => match[1]!)))];
}

/** Fills each `${NAME}` from the store, then the environment. Missing names are listed, not guessed. */
export function fill(name: string, server: McpServerConfig, secrets: SecretStore, env: Record<string, string | undefined> = process.env) {
  const missing = new Set<string>();
  const sub = (value: string) => value.replace(/\$\{([A-Za-z_][A-Za-z0-9_]*)\}/g, (_, key: string) => {
    const found = secrets.get(secretKey(name, key)) ?? env[key];
    if (found === undefined) missing.add(key);
    return found ?? "";
  });
  const map = (values?: Record<string, string>) => values && Object.fromEntries(Object.entries(values).map(([key, value]) => [key, sub(value)]));
  const filled: McpServerConfig = isHttp(server)
    ? { ...server, ...(server.headers ? { headers: map(server.headers) } : {}) }
    : { ...server, ...(server.args ? { args: server.args.map(sub) } : {}), ...(server.env ? { env: map(server.env) } : {}) };
  return { server: filled, missing: [...missing] };
}

export function withBearer(server: HttpServer, token: string | undefined): HttpServer {
  if (!token || Object.keys(server.headers ?? {}).some((key) => key.toLowerCase() === "authorization")) return server;
  return { ...server, headers: { ...server.headers, Authorization: `Bearer ${token}` } };
}

export type CodexServer = {
  enabled: true;
  url?: string;
  http_headers?: Record<string, string>;
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  tool_timeout_sec?: number;
  default_tools_approval_mode?: "approve";
};

/**
 * Codex's `mcp_servers` table. A server the user added runs without an
 * approval per call, like jaal's own: the user chose it in Settings, and
 * there is no per-server "ask first" yet (decided 2026-12-11).
 */
export function toCodex(servers: [string, McpServerConfig][]): Record<string, CodexServer> {
  return Object.fromEntries(servers.filter(([, server]) => !isHttp(server) || server.type !== "sse").map(([name, server]) => [name, isHttp(server)
    ? { enabled: true, url: server.url, ...(server.headers ? { http_headers: server.headers } : {}), default_tools_approval_mode: "approve" }
    : { enabled: true, command: server.command, args: server.args ?? [], ...(server.env ? { env: server.env } : {}), default_tools_approval_mode: "approve" }]));
}

export type ClaudeServer =
  | { type: "http" | "sse"; url: string; headers?: Record<string, string> }
  | { type: "stdio"; command: string; args?: string[]; env?: Record<string, string> };

export function toClaude(servers: [string, McpServerConfig][]): Record<string, ClaudeServer> {
  return Object.fromEntries(servers.map(([name, server]) => [name, isHttp(server)
    ? { type: server.type ?? "http", url: server.url, ...(server.headers ? { headers: server.headers } : {}) }
    : { type: "stdio", command: server.command, ...(server.args ? { args: server.args } : {}), ...(server.env ? { env: server.env } : {}) }]));
}

/** A server in Claude Code's or Codex's own config, which Settings can copy in. */
export interface FoundServer {
  /** Stable for one listing: `<agent>:<scope>:<name>`. */
  id: string;
  name: string;
  from: "claude" | "codex";
  /** Where it was configured, such as "user" or a project folder's name. */
  scope: string;
  /** The URL or the command line, for the row. Never a header or variable value. */
  summary: string;
  sse: boolean;
  config: McpServerConfig;
}

export function summary(server: McpServerConfig) {
  return isHttp(server) ? server.url : [server.command, ...(server.args ?? [])].join(" ");
}

function claudeServers(home: string): FoundServer[] {
  const path = join(home, ".claude.json");
  if (!existsSync(path)) return [];
  let raw: { mcpServers?: Record<string, unknown>; projects?: Record<string, { mcpServers?: Record<string, unknown> }> };
  try {
    raw = JSON.parse(readFileSync(path, "utf8"));
  } catch {
    return [];
  }
  const scopes: [string, Record<string, unknown> | undefined][] = [
    ["user", raw.mcpServers],
    ...Object.entries(raw.projects ?? {}).map(([folder, project]): [string, Record<string, unknown> | undefined] =>
      [folder.split(/[\\/]/).filter(Boolean).pop() ?? folder, project?.mcpServers]),
  ];
  return scopes.flatMap(([scope, servers]) => Object.entries(servers ?? {}).flatMap(([name, value]) => {
    const config = parseServer(value);
    return config ? [found("claude", scope, name, config)] : [];
  }));
}

function codexServers(home: string): FoundServer[] {
  const path = join(process.env.CODEX_HOME ?? join(home, ".codex"), "config.toml");
  if (!existsSync(path)) return [];
  let raw: { mcp_servers?: Record<string, Record<string, unknown>> };
  try {
    raw = Bun.TOML.parse(readFileSync(path, "utf8")) as typeof raw;
  } catch {
    return [];
  }
  return Object.entries(raw.mcp_servers ?? {}).flatMap(([name, value]) => {
    const headers = { ...strings(value.http_headers) };
    if (typeof value.bearer_token_env_var === "string") headers.Authorization = `Bearer \${${value.bearer_token_env_var}}`;
    const config = parseServer({ ...value, headers });
    return config ? [found("codex", "user", name, config)] : [];
  });
}

function found(from: FoundServer["from"], scope: string, name: string, config: McpServerConfig): FoundServer {
  return { id: `${from}:${scope}:${name}`, name, from, scope, summary: summary(config), sse: isHttp(config) && config.type === "sse", config };
}

/** Servers in the user's agents' own configs, user scope and every project. */
export function foundInAgents(home = agentsHome()): FoundServer[] {
  return [...claudeServers(home), ...codexServers(home)];
}

/** jaal already has a server at the same address or command line. */
export function alreadyAdded(config: McpServerConfig, servers: Record<string, McpServerConfig>) {
  return Object.values(servers).some((server) => summary(server) === summary(config));
}

/**
 * Copies a found server in as `name`. Header and variable values that aren't
 * `${NAME}` references move to the secret store; the config keeps references.
 */
export function importServer(found: FoundServer, name: string, secrets: SecretStore): McpServerConfig {
  const keep = (values: Record<string, string> | undefined) => values && Object.fromEntries(Object.entries(values).map(([key, value]) => {
    if (/^\$\{[A-Za-z_][A-Za-z0-9_]*\}$/.test(value) || /^Bearer \$\{[A-Za-z_][A-Za-z0-9_]*\}$/.test(value)) return [key, value];
    const variable = key.toUpperCase().replace(/[^A-Z0-9_]/g, "_");
    secrets.set(secretKey(name, variable), value);
    return [key, `\${${variable}}`];
  }));
  const config = found.config;
  return isHttp(config)
    ? { ...config, ...(config.headers ? { headers: keep(config.headers) } : {}) }
    : { ...config, ...(config.env ? { env: keep(config.env) } : {}) };
}
