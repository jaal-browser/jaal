// `bun engine/scripts/build.ts [--apply] [--release] [--args <name> --out <dir>] [--jobs N]`:
// build the engine in the Chromium checkout, after apply.ts: out/Release with
// engine/args/windows-x64-dev.gn, or with --release out/Daily with
// windows-x64-release.gn, the optimized build to use day to day (a first
// build takes most of a day; it needs Chrome's PGO profile, see
// docs/engine.md). --args and --out name any other args file and output
// folder; the Depot workflows use them (docs/depot.md).
//
// Keeps going past failures (-k 0) so one run shows every compile error.
// Runs on Windows and, for the Depot Mac build, on macOS. Output and timing
// go to <checkout>/../build-<out>.log as well as the terminal.

import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { cpus, homedir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { heavyJob } from "./heavy";
import { ENGINE, chromiumSrc } from "./lib";

const windows = process.platform === "win32";
if (!windows && process.platform !== "darwin") {
  console.error("build.ts builds the engine on Windows or macOS.");
  process.exit(1);
}

function flag(name: string): string | undefined {
  const at = process.argv.indexOf(name);
  return at > 0 ? process.argv[at + 1] : undefined;
}

const src = chromiumSrc();
const release = process.argv.includes("--release");
const argsName = flag("--args") ?? (release ? "windows-x64-release" : "windows-x64-dev");
const outName = flag("--out") ?? (release ? "Daily" : flag("--args") ? argsName : "Release");
const out = join(src, "out", outName);
const args = readFileSync(join(ENGINE, "args", `${argsName}.gn`), "utf8");
const requestedJobs = flag("--jobs");
if (process.argv.includes("--jobs") && (!requestedJobs || !/^\d+$/.test(requestedJobs) || Number(requestedJobs) < 1)) {
  throw new Error("--jobs needs a positive integer");
}
const limit = await heavyJob("engine");
if (process.argv.includes("--apply")) {
  for (const script of ["apply.ts", "check.ts"]) {
    const step = Bun.spawn([process.execPath, join(import.meta.dir, script)], {
      env: { ...process.env }, stdout: "inherit", stderr: "inherit",
    });
    const code = await step.exited;
    if (code !== 0) process.exit(code);
  }
}
mkdirSync(out, { recursive: true });
// Changing args.gn makes GN regenerate and can rebuild everything, so only
// write it when it differs.
if (!existsSync(join(out, "args.gn")) || readFileSync(join(out, "args.gn"), "utf8") !== args) {
  writeFileSync(join(out, "args.gn"), args);
  console.log(`wrote ${join(out, "args.gn")}`);
}

const jobs = limit === undefined
  ? requestedJobs ?? String(Math.max(1, cpus().length - 4))
  : requestedJobs === undefined ? String(limit) : String(Math.min(Number(requestedJobs), limit));

const depotTools =
  process.env.DEPOT_TOOLS ?? (windows ? "C:\\src\\depot_tools" : join(homedir(), "depot_tools"));
const log = join(dirname(src), release ? "build-daily.log" : outName === "Release" ? "build.log" : `build-${outName}.log`);
const started = new Date();
writeFileSync(log, `start ${started.toISOString()} args ${argsName} jobs ${jobs}\n`);

const env: Record<string, string | undefined> = {
  ...process.env,
  PATH: `${depotTools}${delimiter}${process.env.PATH}`,
};
if (windows) {
  // Bun can pass both Path and PATH to cmd. vcvarsall updates one, then
  // Chromium's `set` parser can overwrite it with the stale copy.
  for (const name of Object.keys(env)) {
    if (name !== "PATH" && name.toUpperCase() === "PATH") delete env[name];
  }
  env.DEPOT_TOOLS_WIN_TOOLCHAIN = "0";
  // The laptop has Visual Studio 2026 Community; a Depot runner installs the
  // Build Tools and sets vs2026_install itself.
  env.vs2026_install = process.env.vs2026_install ?? "C:\\Program Files\\Microsoft Visual Studio\\18\\Community";
}
// depot_tools' gn and autoninja are .bat files on Windows, which only cmd runs.
const shell = (cmd: string[]) => (windows ? ["cmd", "/c", ...cmd] : cmd);

// A new output folder has no build files until GN makes them; after that
// ninja runs GN itself whenever args.gn changes.
if (!existsSync(join(out, "build.ninja"))) {
  const gen = Bun.spawnSync(shell(["gn", "gen", out]), { cwd: src, env, stdout: "inherit", stderr: "inherit" });
  if (gen.exitCode !== 0) process.exit(gen.exitCode ?? 1);
}

const proc = Bun.spawn(shell(["autoninja", "-C", out, "chrome", "-j", jobs, "-k", "0"]), {
  cwd: src,
  env,
  stdout: "pipe",
  stderr: "pipe",
});

async function pump(stream: ReadableStream<Uint8Array>) {
  const decoder = new TextDecoder();
  for await (const chunk of stream) {
    const text = decoder.decode(chunk);
    process.stdout.write(text);
    appendFileSync(log, text);
  }
}
await Promise.all([pump(proc.stdout), pump(proc.stderr)]);
const code = await proc.exited;
const minutes = ((Date.now() - started.getTime()) / 60000).toFixed(1);
appendFileSync(log, `exit ${code} after ${minutes} min\n`);
console.log(`exit ${code} after ${minutes} min`);
process.exit(code);
