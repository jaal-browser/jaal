import { expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { addSkill, foundSkills, listing, newSkill, parseHeader, readSkills, removeSkill, setSites, skillsDir, skillsReport, threadSkills } from "./skills";
import { serveSkills } from "./skills-tool";
import { threadTools } from "./thread-tools";

function skill(dir: string, folder: string, header: string, body = "Steps.") {
  mkdirSync(join(dir, folder), { recursive: true });
  writeFileSync(join(dir, folder, "SKILL.md"), `---\n${header}\n---\n${body}\n`);
}

function userData() {
  const root = mkdtempSync(join(tmpdir(), "jaal-skills-"));
  const dir = skillsDir(root);
  skill(dir, "research", "name: research\ndescription: Read several sources and write it up with citations");
  skill(dir, "compare-prices", "name: compare-prices\ndescription: Check a product across stores you use");
  skill(dir, "file-github-issue", "name: file-github-issue\ndescription: Files a bug with steps\nsites:\n  - github.com", "Open the new issue form.");
  skill(dir, "no-description", "name: no-description");
  return root;
}

test("headers give the name, the line and the sites in either list form", () => {
  expect(parseHeader("---\nname: a\ndescription: \"Does a\"\nsites: [GitHub.com, https://linear.app/team]\n---\nbody"))
    .toMatchObject({ name: "a", description: "Does a", sites: ["github.com", "linear.app"] });
  expect(parseHeader("---\nsites:\n- github.com\n- linear.app\nname: a\n---\n")).toMatchObject({ name: "a", sites: ["github.com", "linear.app"] });
  expect(parseHeader("no header")).toBeUndefined();
});

test("a description that runs over several lines reads as one", () => {
  const description = (text: string) => parseHeader(`---\nname: a\n${text}\nversion: 2\n---\n`)?.description;
  for (const mark of [">-", "|", ">", ""]) {
    expect(description(`description: ${mark}\n  Use when: the user\n\n  asks for a price`)).toBe("Use when: the user asks for a price");
  }
  expect(description("description: Use when the user\n  asks")).toBe("Use when the user asks");
  expect(description("description: \"Quoted\n  text\"")).toBe("Quoted text");
});

test("skills without a description are skipped and turned-off ones say so", () => {
  const skills = readSkills(skillsDir(userData()), ["compare-prices"]);
  expect(skills.map(({ name, sites, enabled }) => [name, sites, enabled])).toEqual([
    ["compare-prices", [], false],
    ["file-github-issue", ["github.com"], true],
    ["research", [], true],
  ]);
});

test("a skill whose SKILL.md can't be read is left out, not the whole list", () => {
  const root = userData();
  mkdirSync(join(skillsDir(root), "broken", "SKILL.md"), { recursive: true });
  expect(readSkills(skillsDir(root)).map(({ name }) => name)).toEqual(["compare-prices", "file-github-issue", "research"]);
});

test("a site skill is listed only when a thread tab is on its site", () => {
  const skills = readSkills(skillsDir(userData()));
  expect(threadSkills(skills, ["example.com"]).map((s) => s.name)).toEqual(["compare-prices", "research"]);
  expect(threadSkills(skills, ["gist.github.com"]).map((s) => s.name)).toContain("file-github-issue");
});

test("the listing stops before the token budget", () => {
  const skills = readSkills(skillsDir(userData()));
  expect(listing(skills)).toContain("- research: Read several sources");
  const short = listing(skills, 40);
  expect(short).toContain("- compare-prices:");
  expect(short).not.toContain("- research:");
  expect(listing([])).toBe("");
});

test("the skill tool returns the body without its header", async () => {
  const skills = readSkills(skillsDir(userData()));
  const used: string[] = [];
  const server = serveSkills(skills, (name) => used.push(name));
  try {
    const call = async (args: unknown) => {
      const response = await fetch(server.url, {
        method: "POST", body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "skill", arguments: args } }),
      });
      return (await response.json() as { result: { isError?: boolean; content?: unknown } }).result;
    };
    expect(await call({ name: "file-github-issue" })).toEqual({ content: [{ type: "text", text: "Open the new issue form." }] });
    expect((await call({ name: "nope" })).isError).toBe(true);
    expect(used).toEqual(["file-github-issue"]);
    expect((await fetch(server.url, { method: "POST", headers: { origin: "https://evil.example" }, body: "{}" })).status).toBe(404);
  } finally {
    await server.close();
  }
});

test("a thread gets the listed skills as the jaal-skills server and its instructions", async () => {
  const root = userData();
  const tools = await threadTools(join(root, "Default"), 1, ["github.com"]);
  try {
    expect(tools.servers.map(([name]) => name)).toEqual(["jaal-skills"]);
    expect(tools.instructions).toContain("- file-github-issue: Files a bug with steps");
  } finally {
    tools.close();
  }
});

test("Settings can add, start, re-site and remove skills", () => {
  const root = userData();
  const source = mkdtempSync(join(tmpdir(), "jaal-source-"));
  skill(source, "unslop", "name: unslop\ndescription: Make prose sound human");
  expect(addSkill(root, join(source, "unslop"))).toBe("unslop");
  expect(() => addSkill(root, join(source, "unslop"))).toThrow("already a skill named unslop");
  expect(() => addSkill(root, source)).toThrow("Pick a folder with a SKILL.md");
  const file = newSkill(root, "triage-linear");
  expect(readFileSync(file, "utf8")).toStartWith("---\nname: triage-linear\n");
  const research = readSkills(skillsDir(root)).find((s) => s.name === "research")!;
  setSites(research, ["github.com", "linear.app"]);
  expect(readSkills(skillsDir(root)).find((s) => s.name === "research")!.sites).toEqual(["github.com", "linear.app"]);
  setSites(readSkills(skillsDir(root)).find((s) => s.name === "file-github-issue")!, []);
  const cleared = readSkills(skillsDir(root)).find((s) => s.name === "file-github-issue")!;
  expect(cleared.sites).toEqual([]);
  expect(readFileSync(join(cleared.path, "SKILL.md"), "utf8")).toBe("---\nname: file-github-issue\ndescription: Files a bug with steps\n---\nOpen the new issue form.\n");
  removeSkill(root, research);
  expect(existsSync(research.path)).toBe(false);
  expect(readSkills(skillsDir(root)).map((s) => s.name)).not.toContain("research");
});

test("the report counts the listing and finds the agents' skills jaal lacks", () => {
  const root = userData();
  const home = mkdtempSync(join(tmpdir(), "jaal-home-"));
  skill(join(home, ".claude", "skills"), "unslop", "name: unslop\ndescription: Make prose sound human");
  skill(join(home, ".agents", "skills"), "research", "name: research\ndescription: Another copy");
  const report = skillsReport(root, [], home, 5);
  expect(report.listed.budget).toBe(600);
  expect(report.listed.tokens).toBeGreaterThan(20);
  expect(report.found.map(({ name, from }) => [name, from])).toEqual([["unslop", "claude"]]);
  expect(foundSkills(home).map((s) => s.name)).toEqual(["unslop", "research"]);
});
