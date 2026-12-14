// One-shot commands for Settings › AI › Tools and Skills. Each prints one
// JSON line and exits, like `providers`, so Settings never starts the thread
// process. The browser stays the only writer of settings.json: commands that
// change a server return its config for the browser to save.
import { mkdirSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { checkTools, signIn, signOut } from "./mcp-check";
import { foundInAgents, importServer, NAME, oauthKey, readAiFile, RESERVED } from "./mcp";
import { type SecretStore, secretStore } from "./secrets";
import { addSkill, newSkill, readSkills, removeSkill, setSites, skillsDir, skillsReport } from "./skills";

export const SETTINGS_COMMANDS = [
  "tools", "skills", "secret", "mcp-sign-in", "mcp-sign-out", "mcp-import",
  "skill-add", "skill-new", "skill-sites", "skill-remove",
];

function cache(userData: string, file: string, value: unknown) {
  const text = JSON.stringify(value);
  const dir = join(userData, "jaal-ai");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, file + ".tmp"), text);
  renameSync(join(dir, file + ".tmp"), join(dir, file));
  return text;
}

const stdin = async () => JSON.parse(await new Response(Bun.stdin.stream()).text() || "null");

/** Opens a URL in the user's default browser, as `codex login` does. */
const openUrl = (url: URL) => {
  Bun.spawn(["rundll32", "url.dll,FileProtocolHandler", url.href], { stdout: "ignore", stderr: "ignore", windowsHide: true });
};

function skill(userData: string, name: string | undefined) {
  const found = readSkills(skillsDir(userData)).find((entry) => entry.name === name);
  if (!found) throw new Error("That skill isn't in jaal's folder anymore");
  return found;
}

function server(userData: string, name: string | undefined) {
  const config = name ? readAiFile(userData).mcpServers[name] : undefined;
  if (!config || !name) throw new Error("That server isn't in Settings anymore");
  return { name, config };
}

/** Moves a renamed server's secrets, drops the ones it no longer uses, then saves new values. */
export function changeSecrets(
  secrets: SecretStore,
  input: { move?: Record<string, string>; delete?: string[]; set?: Record<string, string> } | null,
) {
  const { move = {}, delete: remove = [], set = {} } = input ?? {};
  const allowed = (key: unknown) =>
    typeof key === "string" && /^mcp\/[a-z][a-z0-9_-]{0,39}\/(?:[A-Za-z_][A-Za-z0-9_]*|oauth)$/.test(key);
  const keys = [...Object.entries(move).flat(), ...remove, ...Object.keys(set)];
  if (!keys.every(allowed) || !Object.values(set).every((value) => typeof value === "string")) throw new Error("Invalid secret");
  for (const [from, to] of Object.entries(move)) {
    const value = secrets.get(from);
    if (value !== undefined) secrets.set(to, value);
    secrets.delete(from);
  }
  for (const key of remove) secrets.delete(key);
  for (const [key, value] of Object.entries(set)) secrets.set(key, value);
}

/** Runs one command and returns the JSON line to print. */
export async function settingsCommand(command: string, userData: string, args: string[]): Promise<string> {
  try {
    const secrets = await secretStore(userData);
    switch (command) {
      case "tools":
        return cache(userData, "tools.json", await checkTools(readAiFile(userData), secrets));
      case "skills":
        return cache(userData, "skills.json", skillsReport(userData, readAiFile(userData).disabledSkills));
      case "secret":
        changeSecrets(secrets, await stdin());
        return JSON.stringify({ ok: true });
      case "mcp-sign-in": {
        const { name, config } = server(userData, args[0]);
        await signIn(secrets, name, config, openUrl);
        return JSON.stringify({ ok: true });
      }
      case "mcp-sign-out":
        signOut(secrets, server(userData, args[0]).name);
        return JSON.stringify({ ok: true });
      case "mcp-import": {
        const [id, name] = args;
        const found = foundInAgents().find((entry) => entry.id === id);
        if (!found) throw new Error("That server isn't in your agent's config anymore");
        if (!name || !NAME.test(name) || RESERVED.includes(name)) throw new Error("Invalid server name");
        secrets.delete(oauthKey(name));
        return JSON.stringify({ config: importServer(found, name, secrets) });
      }
      case "skill-add":
        return JSON.stringify({ name: addSkill(userData, args[0] ?? "") });
      case "skill-new":
        return JSON.stringify({ path: newSkill(userData, args[0] ?? "") });
      case "skill-sites": {
        const sites = await stdin();
        if (!Array.isArray(sites) || !sites.every((site) => typeof site === "string" && /^[a-z0-9.-]{1,253}$/.test(site))) {
          throw new Error("Invalid sites");
        }
        setSites(skill(userData, args[0]), sites);
        return JSON.stringify({ ok: true });
      }
      case "skill-remove":
        removeSkill(userData, skill(userData, args[0]));
        return JSON.stringify({ ok: true });
      default:
        throw new Error("Unknown settings command");
    }
  } catch (error) {
    return JSON.stringify({ error: error instanceof Error ? error.message : String(error) });
  }
}
