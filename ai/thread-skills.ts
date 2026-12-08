import { readdirSync, readFileSync, statSync, type Dirent } from "node:fs";
import { join } from "node:path";
import { tokens } from "./browser-format";

const skillName = /^[a-z0-9][a-z0-9_-]{0,63}$/;
const siteName = /^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)*[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/;
const header = /^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/;
const listingBudget = 600;

function host(url: string) {
  try {
    const parsed = new URL(url);
    if (parsed.protocol === "https:" || parsed.protocol === "http:") {
      return parsed.hostname.toLowerCase().replace(/\.$/, "");
    }
  } catch {
    return undefined;
  }
}

function readSkill(path: string, fallbackName: string, hosts: Set<string>) {
  try {
    const file = statSync(path, { throwIfNoEntry: false });
    if (!file?.isFile() || file.size > 64 * 1024) return;
    const markdown = readFileSync(path, "utf8");
    const match = header.exec(markdown);
    if (!match) return;
    const yaml: unknown = Bun.YAML.parse(match[1]);
    if (typeof yaml !== "object" || !yaml || !("description" in yaml) || typeof yaml.description !== "string") return;
    const name = "name" in yaml ? yaml.name : fallbackName;
    if (typeof name !== "string" || !skillName.test(name)) return;
    if ("sites" in yaml) {
      const sites: unknown[] = Array.isArray(yaml.sites) ? yaml.sites : [yaml.sites];
      if (!sites.length || !sites.every((site) => typeof site === "string" && siteName.test(site.toLowerCase()))) return;
      if (!sites.some((site) => {
        const domain = String(site).toLowerCase();
        return [...hosts].some((host) => host === domain || host.endsWith("." + domain));
      })) return;
    }
    const description = yaml.description.trim().replace(/\s+/g, " ");
    const body = markdown.slice(match[0].length).trim();
    return description && body ? { name, description, body } : undefined;
  } catch {
    return undefined;
  }
}

export function threadSkills(directory: string, urls: string[], disabled: string[]) {
  const hosts = new Set(urls.map(host).filter((value) => value !== undefined));
  const excluded = new Set(disabled);
  const listed = new Map<string, string>();
  let instructions = "";
  let entries: Dirent[];
  try {
    entries = readdirSync(directory, { withFileTypes: true, encoding: "utf8" }).toSorted((a, b) => a.name.localeCompare(b.name));
  } catch {
    entries = [];
  }
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const skill = readSkill(join(directory, entry.name, "SKILL.md"), entry.name, hosts);
    if (!skill || excluded.has(skill.name) || listed.has(skill.name)) continue;
    const next = instructions + `- ${skill.name}: ${skill.description}\n`;
    if (tokens(next) > listingBudget) continue;
    instructions = next;
    listed.set(skill.name, skill.body);
  }
  return {
    instructions,
    get(name: string) {
      return listed.get(name);
    },
  };
}
