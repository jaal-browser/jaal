import { createHash } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { codexExecutable } from "./codex";
import pin from "./codex-schema.json";

const base = mkdtempSync(join(tmpdir(), "jaal-codex-schema-"));
try {
  const cli = codexExecutable();
  const version = Bun.spawnSync([cli, "--version"]).stdout.toString().trim();
  const schema = Bun.spawnSync([cli, "app-server", "generate-json-schema", "--out", base], {
    stdout: "inherit", stderr: "inherit",
  });
  if (schema.exitCode !== 0) throw new Error("Could not generate the Codex app-server schema");
  const drift: string[] = [];
  for (const [file, expected] of Object.entries(pin.schemas)) {
    const json = await Bun.file(join(base, file)).json();
    const digest = createHash("sha256").update(JSON.stringify(json)).digest("hex");
    if (digest !== expected) drift.push(file);
  }
  if (drift.length) throw new Error(`${version} differs from the ${pin.version} schema pin: ${drift.join(", ")}`);
  console.log(`Codex app-server schema matches ${pin.version} (installed ${version})`);
} finally {
  rmSync(base, { recursive: true, force: true });
}
