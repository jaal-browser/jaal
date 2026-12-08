import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { suffix } from "bun:ffi";

const root = join(import.meta.dir, "..");
async function run(args: string[]) {
  const code = await Bun.spawn([process.execPath, ...args], {
    cwd: root, stdout: "inherit", stderr: "inherit",
  }).exited;
  if (code !== 0) process.exit(code);
}
await run(["install", "--frozen-lockfile"]);
await run(["scripts/heavy.ts", "cargo", "build", "--locked", "--release", "-p", "jaal-quickjs"]);
const target = join(root, "target");
mkdirSync(target, { recursive: true });
const filename = (suffix === "dll" ? "" : "lib") + "jaal_quickjs." + suffix;
const entry = join(target, "jaal-ai-entry.ts");
await Bun.write(entry, `import native from "./release/${filename}" with { type: "file" };
import bindingLicense from "../crates/jaal-quickjs/LICENSE.rquickjs" with { type: "file" };
import engineLicense from "../crates/jaal-quickjs/LICENSE.quickjs" with { type: "file" };
if (!native || !bindingLicense || !engineLicense) throw new Error("QuickJS bundle is incomplete");
await import("../ai/main");
`);
await run(["build", "--compile", entry, "--outfile",
  process.argv[2] ?? join(target, "release/jaal-ai.exe")]);
