// What one thread gets beside jaal's browser tools: the user's MCP servers
// that are on in its space, with values and sign-ins filled in, and the
// skills it may load. A server that can't be filled in is left out; the turn
// still runs (docs/ai.md).
import { dirname } from "node:path";
import { resolveServer } from "./mcp-check";
import { type McpServerConfig, readAiFile, serversFor, spaceKey } from "./mcp";
import { secretStore } from "./secrets";
import { listing, readSkills, skillsDir, threadSkills } from "./skills";
import { SKILLS_SERVER, serveSkills } from "./skills-tool";

export interface ThreadTools {
  servers: [string, McpServerConfig][];
  instructions: string;
  close(): void;
}

/** `profile` is the browser profile folder; settings and skills live beside it. */
export async function threadTools(profile: string, space: number, hosts: string[]): Promise<ThreadTools> {
  const userData = dirname(profile);
  const file = readAiFile(userData);
  const secrets = await secretStore(userData);
  const resolved = await Promise.all(serversFor(file, spaceKey(profile, space)).map(async ([name, config]) =>
    [name, await resolveServer(secrets, name, config).catch(() => undefined)] as const));
  const servers = resolved.filter((entry): entry is [string, McpServerConfig] => entry[1] !== undefined);
  const skills = threadSkills(readSkills(skillsDir(userData), file.disabledSkills), hosts);
  const instructions = listing(skills);
  // Only the skills the listing named can be loaded; the rest didn't fit.
  const listed = skills.filter((skill) => instructions.includes(`\n- ${skill.name}: `));
  const skillServer = listed.length ? serveSkills(listed) : undefined;
  if (skillServer) servers.push([SKILLS_SERVER, { type: "http", url: skillServer.url }]);
  return { servers, instructions, close: () => void skillServer?.close() };
}

export function hostsOf(urls: string[]): string[] {
  return [...new Set(urls.flatMap((url) => {
    try {
      return [new URL(url).hostname.toLowerCase().replace(/^www\./, "")];
    } catch {
      return [];
    }
  }))];
}
