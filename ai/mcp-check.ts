// Status and sign-in for the user's MCP servers, for Settings › AI › Tools.
// A check connects, lists the server's tools and disconnects. Sign-in is the
// server's own OAuth (discovery, client registration, PKCE) through the MCP
// SDK, finished on a loopback redirect; the tokens go to the secret store.
import { auth, type OAuthClientProvider } from "@modelcontextprotocol/sdk/client/auth.js";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { StreamableHTTPClientTransport, StreamableHTTPError } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import type { OAuthClientInformationMixed, OAuthTokens } from "@modelcontextprotocol/sdk/shared/auth.js";
import {
  type AiFile, alreadyAdded, fill, type FoundServer, foundInAgents, type HttpServer, isHttp, type McpServerConfig,
  oauthKey, withBearer,
} from "./mcp";
import type { SecretStore } from "./secrets";

// `url` is the server the tokens came from. A server whose address changed
// sends nothing until it signs in again, even before Settings drops the old
// sign-in, so a token never reaches a host it wasn't issued for.
type Stored = { client?: OAuthClientInformationMixed; tokens?: OAuthTokens; savedAt?: number; url?: string };

const load = (secrets: SecretStore, name: string): Stored => {
  try {
    return JSON.parse(secrets.get(oauthKey(name)) ?? "{}");
  } catch {
    return {};
  }
};

class NeedsSignIn extends Error {}

/**
 * The SDK's OAuth hooks over the secret store. Without `open` it never sends
 * the user anywhere: a thread or a check only uses and refreshes tokens.
 */
function provider(secrets: SecretStore, name: string, url: string, options: { redirectUrl?: string; state?: string; open?: (url: URL) => void } = {}): OAuthClientProvider {
  let verifier = "";
  let registered: OAuthClientInformationMixed | undefined;
  const state = options.state ?? crypto.randomUUID();
  const save = (patch: Stored) => secrets.set(oauthKey(name), JSON.stringify({ ...load(secrets, name), ...patch }));
  return {
    // Without a redirect URL the SDK never tries the refresh token.
    get redirectUrl() { return options.redirectUrl ?? "http://127.0.0.1/callback"; },
    get clientMetadata() {
      return {
        client_name: "jaal",
        redirect_uris: options.redirectUrl ? [options.redirectUrl] : [],
        grant_types: ["authorization_code", "refresh_token"],
        response_types: ["code"],
        token_endpoint_auth_method: "none",
      };
    },
    state: () => state,
    // A sign-in registers again: its loopback port is new each time. The
    // client is saved with its tokens, so an abandoned one changes nothing.
    clientInformation: () => options.open ? registered : load(secrets, name).client,
    saveClientInformation: (client) => options.open ? void (registered = client) : save({ client }),
    tokens: () => options.open ? undefined : load(secrets, name).tokens,
    saveTokens: (tokens) => save({ ...(registered ? { client: registered } : {}), tokens, savedAt: Date.now(), url }),
    redirectToAuthorization(url) {
      if (!options.open) throw new NeedsSignIn("Sign in to use this server");
      options.open(url);
    },
    saveCodeVerifier: (code) => void (verifier = code),
    codeVerifier: () => verifier,
  };
}

/**
 * The access token to send, refreshed when it has expired. Undefined when
 * the user never signed in or the refresh failed; the server then reports
 * that it needs a sign-in.
 */
async function accessToken(secrets: SecretStore, name: string, server: HttpServer, now = Date.now()): Promise<string | undefined> {
  const stored = load(secrets, name);
  const tokens = stored.url === server.url ? stored.tokens : undefined;
  if (!tokens?.access_token) return undefined;
  const expires = tokens.expires_in && stored.savedAt ? stored.savedAt + tokens.expires_in * 1000 - 60_000 : Infinity;
  if (now < expires) return tokens.access_token;
  if (!tokens.refresh_token) return undefined;
  try {
    // A turn waits on this, so a server that never answers can't hold it.
    const signal = AbortSignal.timeout(10_000);
    await auth(provider(secrets, name, server.url), { serverUrl: server.url, fetchFn: (url, init) => fetch(url, { ...init, signal }) });
    return load(secrets, name).tokens?.access_token;
  } catch {
    return undefined;
  }
}

/** A server ready to hand to a provider: values filled in, the token added. Undefined when a value is missing. */
export async function resolveServer(secrets: SecretStore, name: string, config: McpServerConfig): Promise<McpServerConfig | undefined> {
  const { server, missing } = fill(name, config, secrets);
  if (missing.length) return undefined;
  return isHttp(server) ? withBearer(server, await accessToken(secrets, name, server)) : server;
}

/** Opens the server's sign-in in the user's browser and waits for the redirect, up to 5 minutes. */
export async function signIn(secrets: SecretStore, name: string, saved: McpServerConfig, open: (url: URL) => void) {
  // The sign-in goes to the address requests go to, and is kept for it.
  const { server: config, missing } = fill(name, saved, secrets);
  if (!isHttp(config)) throw new Error("Only servers at a URL have a sign-in");
  if (missing.length) throw new Error(`Needs a value for ${missing.map((key) => `\${${key}}`).join(", ")}`);
  const { promise, resolve, reject } = Promise.withResolvers<string>();
  const state = crypto.randomUUID();
  const loopback = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    fetch(request) {
      const url = new URL(request.url);
      if (url.pathname !== "/callback") return new Response(null, { status: 404 });
      const code = url.searchParams.get("state") === state ? url.searchParams.get("code") : null;
      if (code) resolve(code);
      else reject(new Error(url.searchParams.get("error_description") ?? "The sign-in didn't finish"));
      const message = code ? "You can close this tab and go back to jaal." : "The sign-in didn't finish. Go back to jaal and try again.";
      return new Response(`<!doctype html><title>jaal</title><p style="font:15px system-ui;margin:40px">${message}</p>`,
        { headers: { "content-type": "text/html; charset=utf-8", connection: "close" } });
    },
  });
  const redirectUrl = `http://127.0.0.1:${loopback.port}/callback`;
  const hooks = provider(secrets, name, config.url, { redirectUrl, state, open });
  const timer = setTimeout(() => reject(new Error("The sign-in took longer than 5 minutes")), 5 * 60_000);
  try {
    const first = await auth(hooks, { serverUrl: config.url });
    if (first === "AUTHORIZED") return;
    const code = await promise;
    await auth(hooks, { serverUrl: config.url, authorizationCode: code });
  } finally {
    clearTimeout(timer);
    // Let the browser get the page it was redirected to, then drop any spare connection it holds.
    await Promise.race([loopback.stop(), Bun.sleep(1_000)]);
    void loopback.stop(true);
  }
}

export function signOut(secrets: SecretStore, name: string) {
  secrets.delete(oauthKey(name));
}

export type ServerState = "ready" | "needsSignIn" | "unreachable" | "error";

export interface ServerStatus {
  name: string;
  state: ServerState;
  tools: string[];
  /** Why it isn't ready, in words for the user. */
  detail?: string;
  /** jaal holds an OAuth sign-in for it. */
  signedIn: boolean;
}

const withTimeout = <T>(promise: Promise<T>, ms: number) => Promise.race([
  promise,
  new Promise<never>((_, reject) => setTimeout(() => reject(new Error("timeout")), ms)),
]);

/** Connects once and lists the server's tools. Never opens a sign-in. */
export async function checkServer(secrets: SecretStore, name: string, config: McpServerConfig): Promise<ServerStatus> {
  const stored = load(secrets, name);
  const { server, missing } = fill(name, config, secrets);
  const signedIn = Boolean(stored.tokens) && isHttp(server) && stored.url === server.url;
  const base = { name, tools: [] as string[], signedIn };
  if (isHttp(config) && config.type === "sse") {
    return { ...base, state: "error", detail: "Uses SSE, which jaal doesn't support. Use the server's HTTP address." };
  }
  if (missing.length) return { ...base, state: "error", detail: `Needs a value for ${missing.map((key) => `\${${key}}`).join(", ")}` };
  const client = new Client({ name: "jaal", version: "1" });
  try {
    const transport = isHttp(server)
      ? new StreamableHTTPClientTransport(new URL(server.url), {
        requestInit: { headers: withBearer(server, await accessToken(secrets, name, server)).headers ?? {} },
      })
      : new StdioClientTransport({ command: server.command, args: server.args, env: server.env, stderr: "ignore" });
    await withTimeout(client.connect(transport), 20_000);
    const { tools } = await withTimeout(client.listTools(), 10_000);
    return { ...base, state: "ready", tools: tools.map((tool) => tool.name) };
  } catch (error) {
    const status = error instanceof StreamableHTTPError ? error.code : undefined;
    const message = error instanceof Error ? error.message : String(error);
    if (status === 401 || status === 403 || /\b401\b|unauthori[sz]ed/i.test(message)) {
      const header = isHttp(config) && Object.keys(config.headers ?? {}).some((key) => key.toLowerCase() === "authorization");
      return header
        ? { ...base, state: "error", detail: "The server turned down its Authorization header." }
        : { ...base, state: "needsSignIn", detail: signedIn ? "The sign-in expired. Sign in again." : "Sign in so threads can use it." };
    }
    // Windows starts a command through cmd.exe, which exits when there is no such command.
    const exited = !isHttp(config) && /connection closed|executable not found/i.test(message);
    if (exited || message === "timeout" || /ECONNREFUSED|ENOTFOUND|fetch failed|Unable to connect|ENOENT/i.test(message)) {
      return { ...base, state: "unreachable", detail: isHttp(config) ? "Couldn't reach it." : `Couldn't start ${config.command}.` };
    }
    return { ...base, state: "error", detail: message.slice(0, 200) };
  } finally {
    await client.close().catch(() => {});
  }
}

/** What `jaal-ai tools` prints and caches for Settings › AI › Tools. */
export interface ToolsReport {
  version: 1;
  checkedAt: number;
  servers: ServerStatus[];
  found: (Omit<FoundServer, "config"> & { added: boolean })[];
}

export async function checkTools(file: AiFile, secrets: SecretStore, home?: string, now = Date.now()): Promise<ToolsReport> {
  const servers = await Promise.all(Object.entries(file.mcpServers).map(([name, config]) => checkServer(secrets, name, config)));
  const found = foundInAgents(home).map(({ config, ...entry }) => ({
    ...entry, added: alreadyAdded(config, file.mcpServers),
  }));
  return { version: 1, checkedAt: now, servers, found };
}

