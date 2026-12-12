import { existsSync } from "node:fs";
import { availableParallelism, freemem } from "node:os";
import { join } from "node:path";
import { holdHeavy } from "../engine/scripts/slot";
import { shareCargoCache } from "./cargo-cache";

// Waits its turn behind other worktrees' builds and checks (slot.ts).
const cache = shareCargoCache();
if (cache.wrote) console.log(cache.line);
await holdHeavy(process.argv.includes("--changed") ? "check:changed" : "check");
const env = { ...process.env };
if (process.platform === "win32") {
  const gib = 1024 ** 3;
  const byMemory = Math.max(1, Math.floor((freemem() - 2 * gib) / gib));
  env.CARGO_BUILD_JOBS ??= String(Math.min(4, Math.max(1, availableParallelism() - 2), byMemory));
  const priority = Bun.spawnSync([
    "powershell", "-NoProfile", "-NonInteractive", "-Command",
    `(Get-Process -Id ${process.pid}).PriorityClass = 'Idle'`,
  ], { stdout: "inherit", stderr: "inherit" });
  if (priority.exitCode !== 0) process.exit(priority.exitCode);
}

async function run(command: string[]) {
  const check = Bun.spawn(command, { env, stdout: "inherit", stderr: "inherit" });
  const code = await check.exited;
  if (code !== 0) process.exit(code);
}

if (!existsSync(join(import.meta.dir, "..", "node_modules", "typescript"))) {
  await run([process.execPath, "install", "--frozen-lockfile"]);
}

const [mode, base = "origin/main"] = process.argv.slice(2);
await run([process.execPath, "engine/scripts/helium.ts", "--check"]);
if (mode === "--changed") {
  await run([process.execPath, "scripts/slop.ts"]);
  await run([process.execPath, "run", "tsc", "-p", "."]);
  const mergeBase = Bun.spawnSync(["git", "merge-base", base, "HEAD"]);
  if (mergeBase.exitCode !== 0) throw new Error(`Cannot resolve ${base}`);
  const changed = Bun.spawnSync(["git", "diff", "--name-only", "--no-renames", "-z", mergeBase.stdout.toString().trim()]);
  const untracked = Bun.spawnSync(["git", "ls-files", "--others", "--exclude-standard", "-z"]);
  if (changed.exitCode !== 0 || untracked.exitCode !== 0) throw new Error("Cannot list changed files");
  const paths = [...changed.stdout.toString().split("\0"), ...untracked.stdout.toString().split("\0")].filter(Boolean);
  if (paths.some((path) => /^(Cargo\.(toml|lock)$|clippy\.toml$|third_party\/gpui\/|\.cargo\/)/.test(path))) {
    await run([process.execPath, "run", "check"]);
    process.exit(0);
  }
  const crates = [...new Set(paths.flatMap((path) => /^crates\/([^/]+)\//.exec(path)?.[1] ?? []))];
  if (crates.length) {
    const packages = crates.flatMap((name) => ["-p", name]);
    await run(["cargo", "fmt", "--all", "--check"]);
    await run(["cargo", "clippy", "--locked", ...packages, "--all-targets", "--", "-D", "warnings"]);
    await run(["cargo", "test", "--locked", ...packages]);
    if (crates.includes("jaal-engine") || crates.includes("jaal-ui")) {
      await run([process.execPath, "run", "test:mock"]);
    }
  }
  if (paths.some((path) => /^(engine\/scripts\/|scripts\/|package\.json$|bun\.lock$)/.test(path))) {
    await run([process.execPath, "test", "./engine/scripts"]);
  }
  if (paths.some((path) => path.startsWith("scripts/"))) await run([process.execPath, "test", "./scripts"]);
  if (paths.some((path) => path.startsWith("ai/") || path.startsWith("crates/jaal-quickjs/"))) {
    await run(["cargo", "build", "--locked", "-p", "jaal-quickjs"]);
    await run([process.execPath, "test", "./ai"]);
  }
  if (paths.some((path) => path.startsWith("tools/board/"))) await run([process.execPath, "test", "./tools/board"]);
} else {
  for (const script of ["lint", "test", "test:mock"]) {
    await run([process.execPath, "run", script]);
  }
}
