// Skills (docs/ai.md, "Tools, MCP and skills per thread"): folders with a
// SKILL.md in `<user data>/jaal-ai/skills/`. A thread's instructions list
// each skill's name and one line within 600 tokens; the `skill` tool returns
// the body. A skill whose header has `sites:` is listed only when one of the
// thread's tabs is on that site. The same list feeds the composer's `/`
// drawer, where a skill shows as `/name` with a Skill badge.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tokens } from "./browser-format";
import { agentsHome } from "./mcp";

const SKILL_NAME = /^[a-z0-9][a-z0-9-]{0,63}$/;
const LISTING_TOKENS = 600;

export interface Skill {
  name: string;
  description: string;
  /** Hosts it is listed on, such as "github.com". Empty: every site. */
  sites: string[];
  path: string;
  files: number;
  enabled: boolean;
}

type Header = { name?: string; description?: string; sites: string[]; end: number };

/**
 * The YAML subset skills use: `key: value`, values that run over indented
 * lines (plain, `>` and `|`), `key: [a, b]` and `- item` lists. Lenient where
 * YAML isn't: many skills' descriptions hold an unquoted colon.
 */
export function parseHeader(text: string): Header | undefined {
  const match = text.match(/^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/);
  if (!match) return undefined;
  const header: Header = { sites: [], end: match[0].length };
  const lines = match[1]!.split(/\r?\n/);
  for (let at = 0; at < lines.length; at++) {
    const pair = lines[at]!.match(/^([A-Za-z_-]+):\s*(.*)$/);
    if (!pair) continue;
    const [, key, first] = pair as unknown as [string, string, string];
    const more: string[] = [];
    while (at + 1 < lines.length && CONTINUES.test(lines[at + 1]!)) more.push(lines[++at]!.trim());
    const value = [/^[|>][-+\d]*$/.test(first.trim()) ? "" : first.trim(), ...more].filter(Boolean).join(" ");
    if (key === "name") header.name = unquote(value);
    else if (key === "description") header.description = unquote(value);
    else if (key === "sites") {
      const items = value.startsWith("[") ? value.replace(/^\[|\]$/g, "").split(",")
        : first ? [value] : more.map((line) => line.replace(/^-\s*/, ""));
      header.sites = items.map(unquote).filter(Boolean);
    }
  }
  header.sites = header.sites.map((site) => site.toLowerCase().replace(/^https?:\/\//, "").replace(/\/.*$/, "")).filter(Boolean);
  return header;
}

/** A line that belongs to the key above it: indented, blank, or a list's item or end. */
const CONTINUES = /^(?:\s|-\s|\]|$)/;

const unquote = (value: string) => value.trim().replace(/^(["'])(.*)\1$/, "$2");

function countFiles(folder: string): number {
  let count = 0;
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    count += entry.isDirectory() ? countFiles(join(folder, entry.name)) : 1;
  }
  return count;
}

/** Every skill folder under `dir` with a readable SKILL.md, by name. */
export function readSkills(dir: string, disabled: string[] = []): Skill[] {
  if (!existsSync(dir)) return [];
  const skills: Skill[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const path = join(dir, entry.name);
    const file = join(path, "SKILL.md");
    if (!existsSync(file)) continue;
    // A folder the user can't read is left out, like one with no SKILL.md,
    // so one bad skill never stops a turn or the Skills page.
    let text: string;
    let files: number;
    try {
      text = readFileSync(file, "utf8");
      files = countFiles(path);
    } catch {
      continue;
    }
    const header = parseHeader(text);
    const name = header?.name ?? entry.name;
    if (!header?.description || !SKILL_NAME.test(name)) continue;
    skills.push({
      name, description: header.description.slice(0, 300), sites: header.sites, path,
      files, enabled: !disabled.includes(name),
    });
  }
  return skills.sort((a, b) => a.name.localeCompare(b.name));
}

export const skillsDir = (userData: string) => join(userData, "jaal-ai", "skills");

const onSite = (skill: Skill, hosts: string[]) =>
  skill.sites.length === 0 || hosts.some((host) => skill.sites.some((site) => host === site || host.endsWith("." + site)));

/** The skills a thread may load, given the hosts of its tabs. */
export function threadSkills(skills: Skill[], hosts: string[]): Skill[] {
  return skills.filter((skill) => skill.enabled && onSite(skill, hosts));
}

const LISTING_HEAD = "Skills you can load with the jaal skill tool, by name. Load one when the task matches its description:";

/** The lines a thread's instructions get, cut to fit the token budget. */
export function listing(skills: Skill[], budget = LISTING_TOKENS): string {
  if (!skills.length) return "";
  let text = LISTING_HEAD;
  for (const skill of skills) {
    const next = `${text}\n- ${skill.name}: ${skill.description}`;
    if (tokens(next) > budget) break;
    text = next;
  }
  return text === LISTING_HEAD ? "" : text;
}

/** The body the `skill` tool returns: SKILL.md without its header. */
export function skillBody(skill: Skill): string {
  const text = readFileSync(join(skill.path, "SKILL.md"), "utf8");
  const header = parseHeader(text);
  return header ? text.slice(header.end).trim() : text.trim();
}

/** A skill in the user's agents, which Settings can copy in. */
export interface FoundSkill {
  name: string;
  description: string;
  from: "claude" | "codex" | "agents";
  path: string;
}

export function foundSkills(home = agentsHome(), have: string[] = []): FoundSkill[] {
  const roots: [FoundSkill["from"], string][] = [
    ["claude", join(home, ".claude", "skills")],
    ["agents", join(home, ".agents", "skills")],
    ["codex", join(process.env.CODEX_HOME ?? join(home, ".codex"), "skills")],
  ];
  const seen = new Set(have);
  return roots.flatMap(([from, dir]) => readSkills(dir).flatMap((skill) => {
    if (seen.has(skill.name)) return [];
    seen.add(skill.name);
    return [{ name: skill.name, description: skill.description, from, path: skill.path }];
  }));
}

/** What `jaal-ai skills` prints and caches for Settings and the `/` drawer. */
export interface SkillsReport {
  version: 1;
  checkedAt: number;
  skills: Skill[];
  /** Tokens the listing of every turned-on skill takes, against the budget. */
  listed: { tokens: number; budget: number };
  found: FoundSkill[];
}

export function skillsReport(userData: string, disabled: string[], home?: string, now = Date.now()): SkillsReport {
  const skills = readSkills(skillsDir(userData), disabled);
  const text = listing(skills.filter((skill) => skill.enabled), Infinity);
  return {
    version: 1, checkedAt: now, skills,
    listed: { tokens: text ? tokens(text) : 0, budget: LISTING_TOKENS },
    found: foundSkills(home, skills.map((skill) => skill.name)),
  };
}

/** Copies a skill folder in. Fails when it has no SKILL.md or the name is taken. */
export function addSkill(userData: string, source: string): string {
  const file = join(source, "SKILL.md");
  if (!existsSync(file) || !statSync(source).isDirectory()) throw new Error("Pick a folder with a SKILL.md in it");
  const header = parseHeader(readFileSync(file, "utf8"));
  const name = header?.name ?? source.split(/[\\/]/).filter(Boolean).pop() ?? "";
  if (!SKILL_NAME.test(name)) throw new Error("A skill's name uses lowercase letters, digits and -");
  if (!header?.description) throw new Error("Its SKILL.md needs a description line");
  const target = join(skillsDir(userData), name);
  if (existsSync(target)) throw new Error(`There's already a skill named ${name}`);
  mkdirSync(skillsDir(userData), { recursive: true });
  cpSync(source, target, { recursive: true });
  return name;
}

/** Starts a skill from a blank SKILL.md and returns its file, for the user's editor. */
export function newSkill(userData: string, name: string): string {
  if (!SKILL_NAME.test(name)) throw new Error("A skill's name uses lowercase letters, digits and -");
  const folder = join(skillsDir(userData), name);
  if (existsSync(folder)) throw new Error(`There's already a skill named ${name}`);
  mkdirSync(folder, { recursive: true });
  const file = join(folder, "SKILL.md");
  writeFileSync(file, `---\nname: ${name}\ndescription: Say in one line when a thread should load this.\n---\n\n# ${name}\n\nWrite the steps here.\n`);
  return file;
}

/** Rewrites the `sites:` line of a skill's header. An empty list means every site. */
export function setSites(skill: Skill, sites: string[]) {
  const file = join(skill.path, "SKILL.md");
  const text = readFileSync(file, "utf8");
  const header = parseHeader(text);
  if (!header) throw new Error("This skill's SKILL.md has no header");
  const lines = text.slice(0, header.end).split(/\r?\n/);
  const kept: string[] = [];
  let inSites = false;
  for (const line of lines) {
    if (/^sites:/.test(line)) {
      inSites = true;
      continue;
    }
    if (inSites && CONTINUES.test(line)) continue;
    inSites = false;
    kept.push(line);
  }
  if (sites.length) kept.splice(kept.lastIndexOf("---"), 0, `sites: [${sites.join(", ")}]`);
  writeFileSync(file, kept.join("\n") + text.slice(header.end));
}

/** Moves a skill out of the folder threads read, keeping it under `skills-removed`. */
export function removeSkill(userData: string, skill: Skill) {
  const bin = join(userData, "jaal-ai", "skills-removed");
  mkdirSync(bin, { recursive: true });
  renameSync(skill.path, join(bin, `${skill.name}-${Date.now()}`));
}
