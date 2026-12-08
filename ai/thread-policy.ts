import { dirname, join } from "node:path";
import { readFileSync } from "node:fs";
import { serveThreadTools } from "./thread-mcp";
import { threadSkills } from "./thread-skills";
import { turnToolBudget } from "./turn-tool-budget";

function readSettings(path: string): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(readFileSync(path, "utf8"));
    if (value && typeof value === "object" && !Array.isArray(value)) return value as Record<string, unknown>;
  } catch {
    return {};
  }
  return {};
}

const strings = (input: unknown): string[] => Array.isArray(input)
  ? input.filter((value): value is string => typeof value === "string") : [];

export function threadPolicy(profile: string, space: number, urls: string[], onLimit?: (message: string) => void) {
  const shared = join(dirname(profile), "jaal-ai");
  const install = readSettings(join(shared, "settings.json"));
  const local = readSettings(join(profile, "jaal-settings.json"));
  const overrides = local.space_mcp_disabled;
  const disabled = overrides && typeof overrides === "object" && Object.hasOwn(overrides, space)
    ? strings(Reflect.get(overrides, String(space))) : [];
  const skills = threadSkills(join(shared, "skills"), urls, strings(install.disabledSkills));
  const budget = turnToolBudget(onLimit);
  const tools = serveThreadTools(install.mcpServers, disabled, skills, budget);
  return {
    budget,
    toolServers: tools.servers,
    skillInstructions: skills.instructions
      ? "Read a listed skill with the skill tool when it applies to the user's request.\n" + skills.instructions
      : undefined,
    close: tools.close,
  };
}
