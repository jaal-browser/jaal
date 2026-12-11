import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tokens } from "./browser-format";
import { threadSkills } from "./thread-skills";

test("a thread can list and read only its enabled skills on matching sites", () => {
  mkdirSync("target/profiles", { recursive: true });
  const root = mkdtempSync(join("target", "profiles", "thread-skills-"));
  const add = (name: string, description: string, sites?: string) => {
    const dir = join(root, name);
    mkdirSync(dir);
    writeFileSync(join(dir, "SKILL.md"), `---\nname: ${name}\ndescription: ${description}\n${sites ? `sites: ${sites}\n` : ""}---\nRead ${name}.\n`);
  };
  try {
    add("general", "Read this clip");
    add("site-help", "Find a repository", "[github.com]");
    add("turned-off", "Private recipe", "github.com");
    add("large", "word ".repeat(701));
    const matching = threadSkills(root, ["https://docs.github.com/en"], ["turned-off"]);
    expect(matching.instructions).toBe("- general: Read this clip\n- site-help: Find a repository\n");
    expect(matching.get("site-help")).toBe("Read site-help.");
    expect(matching.get("turned-off")).toBeUndefined();
    expect(matching.get("large")).toBeUndefined();
    expect(tokens(matching.instructions)).toBeLessThanOrEqual(600);

    const other = threadSkills(root, ["https://github.com.example.test", "file:///github.com"], []);
    expect(other.instructions).toBe("- general: Read this clip\n");
    expect(other.get("site-help")).toBeUndefined();
    expect(other.get("../site-help")).toBeUndefined();
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
