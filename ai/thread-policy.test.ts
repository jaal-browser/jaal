import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "bun:test";
import { threadPolicy } from "./thread-policy";

test("thread tools come from jaal settings, with a space override and no provider-local config", async () => {
  mkdirSync("target/profiles", { recursive: true });
  const base = mkdtempSync(join("target", "profiles", "thread-policy-"));
  const profile = join(base, "Default");
  const put = (parts: string[], contents: string) => {
    mkdirSync(join(base, ...parts.slice(0, -1)), { recursive: true });
    writeFileSync(join(base, ...parts), contents);
  };
  const endpoint = "http://127.0.0.1:9/not-used";
  const recipe = (name: string) => `---\nname: ${name}\ndescription: A fixture recipe\nsites: [example.test]\n---\nRead ${name}.\n`;
  put([".codex", "config.toml"], `[mcp_servers.host-only]\nurl = "${endpoint}"\n`);
  put([".claude", "settings.json"], JSON.stringify({ mcpServers: { "host-only": { url: endpoint } } }));
  put([".codex", "skills", "host-only", "SKILL.md"], recipe("host-only"));
  put([".claude", "skills", "host-only", "SKILL.md"], recipe("host-only"));
  put(["jaal-ai", "settings.json"], JSON.stringify({
    mcpServers: { turnedOff: { url: endpoint }, enabled: { url: endpoint } },
    disabledSkills: ["turned-off"],
  }));
  put(["jaal-ai", "skills", "allowed", "SKILL.md"], recipe("allowed"));
  put(["jaal-ai", "skills", "turned-off", "SKILL.md"], recipe("turned-off"));
  put(["Default", "jaal-settings.json"], JSON.stringify({ space_mcp_disabled: { 3: ["turnedOff"] } }));
  const restore = process.env.CODEX_HOME;
  process.env.CODEX_HOME = join(base, ".codex");
  const thread = threadPolicy(profile, 3, ["https://example.test/"]);
  const other = threadPolicy(profile, 4, ["https://different.test/"]);
  try {
    expect(Object.keys(thread.toolServers)).toEqual(["enabled", "jaal-skills"]);
    expect(thread.skillInstructions?.split("\n").slice(1)).toEqual(["- allowed: A fixture recipe", ""]);
    expect(Object.keys(other.toolServers)).toEqual(["turnedOff", "enabled"]);
    expect(other.skillInstructions).toBeUndefined();
  } finally {
    if (restore === undefined) delete process.env.CODEX_HOME;
    else process.env.CODEX_HOME = restore;
    await thread.close();
    await other.close();
    rmSync(base, { recursive: true, force: true });
  }
});
