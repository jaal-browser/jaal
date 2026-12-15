// `bun engine/scripts/build.ts [--release] [--args <name> --out <dir>] [--jobs N]`:
// On Apple Silicon use macos-arm64-dev or, with --release, macos-arm64-release
// in the matching out/ directory. On Windows build in out/Release with
// engine/args/windows-x64-dev.gn, or with --release out/Daily with
// windows-x64-release.gn, the optimized build to use day to day (a first
// build takes most of a day; it needs Chrome's PGO profile, see
// docs/engine.md). --args and --out name any other args file and output
// folder; the Depot workflows use them (docs/depot.md).
//
// On this laptop the build waits its turn for the checkout (slot.ts), then
// runs apply.ts and check.ts, builds, and saves the result for
// mirror-engine.ts (engines.ts). `--status` prints the queue. CI runners own
// their checkout and run apply.ts and check.ts as their own steps.
//
// Keeps going past failures (-k 0) so one run shows every compile error.
// Runs on Windows and macOS. Output and timing
// go to <checkout>/../build-<out>.log as well as the terminal.
// --compile-check builds the jaal objects without linking Chrome.

import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { cpus, homedir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { cleanHead, compileStamp, generateHeaderChecks, jaalObjects, patchedChromiumObjects, targetBatches } from "./compile-check";
import { BUILD_INFO, ENGINES, buildInfo, describe, saveEngine } from "./engines";
import { installUblock } from "./ublock";
import { ENGINE, ENGINE_ABI_FILE, chromiumSrc, engineBuildSettings, hashFile, readEngineAbi } from "./lib";
import { HEAVY_QUEUE, holdHeavy, holdSlot, outsideBuilds, tickets } from "./slot";

// Unknown arguments stop the script. They used to fall through to a full
// 12-job Chromium build, so a typo or a flag from a newer build.ts (an old
// checkout running `--status`) started one by accident.
const VALUED = new Set(["--args", "--out", "--jobs"]);
const SWITCHES = new Set(["--release", "--status", "--compile-check"]);
for (let i = 2; i < process.argv.length; i++) {
  const arg = process.argv[i];
  const value = VALUED.has(arg) ? process.argv[++i] : undefined;
  if (SWITCHES.has(arg) || (value !== undefined && !value.startsWith("--"))) continue;
  console.error(
    VALUED.has(arg)
      ? `build.ts: ${arg} needs a value.`
      : `build.ts: unknown argument ${arg}. Use --release, --status, --compile-check, --args <name>, --out <dir> or --jobs N.`,
  );
  process.exit(2);
}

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

if (process.argv.includes("--status")) {
  const queue = tickets();
  const outside = outsideBuilds(src);
  if (!queue.length && !outside.length) console.log("The Chromium build slot is free.");
  queue.forEach((t, i) => console.log(`${i === 0 ? "building" : `waiting ${i}`}  ${t.branch}  ${t.task}  pid ${t.pid}  queued ${t.queued}  ${t.worktree}`));
  for (const busy of outside) console.log(`building outside the queue: ${busy}`);
  const heavy = tickets(HEAVY_QUEUE);
  if (heavy.length) console.log(`heavy jobs, two run at once: ${heavy.map((t) => `${t.branch} (${t.task})`).join(", ")}`);
  if (!windows) {
    const { outName } = engineBuildSettings("darwin", process.argv.includes("--release"), flag("--args"), flag("--out"));
    console.log(`Mac output directory: ${join(src, "out", outName)}`);
    process.exit(0);
  }
  const log = join(dirname(src), "build.log");
  if ((queue.length || outside.length) && existsSync(log)) {
    console.log(`out/Release: ${readFileSync(log, "utf8").trimEnd().split("\n").at(-1)}`);
  }
  const current = buildInfo(join(src, "out", "Release"));
  console.log(`out/Release holds ${describe(current)}. Saved engines: ${ENGINES}`);
  process.exit(0);
}

const release = process.argv.includes("--release");
const { argsName, outName } = engineBuildSettings(windows ? "win32" : "darwin", release, flag("--args"), flag("--out"));
const out = join(src, "out", outName);
const local = process.env.GITHUB_ACTIONS !== "true";
const compileOnly = process.argv.includes("--compile-check");
const head = compileOnly && local && windows ? cleanHead() : undefined;
if (local) {
  const task = `${compileOnly ? "compile check" : "engine build"} out/${outName}`;
  await holdSlot(task);
  if (compileOnly && windows) {
    rmSync(compileStamp, { force: true });
  }
  await holdHeavy(task);
  if (head && cleanHead() !== head) {
    console.error("The checkout changed while waiting to compile. Rerun the compile check.");
    process.exit(1);
  }
  for (const script of ["apply.ts", "check.ts"]) {
    const step = Bun.spawnSync([process.execPath, join(import.meta.dir, script)], {
      // Bun's Windows child needs the slot tokens written after startup.
      env: { ...process.env }, stdout: "inherit", stderr: "inherit",
    });
    if (step.exitCode !== 0) process.exit(step.exitCode ?? 1);
  }
}
const args = readFileSync(join(ENGINE, "args", `${argsName}.gn`), "utf8");
mkdirSync(out, { recursive: true });
// Changing args.gn makes GN regenerate and can rebuild everything, so only
// write it when it differs.
if (!existsSync(join(out, "args.gn")) || readFileSync(join(out, "args.gn"), "utf8") !== args) {
  writeFileSync(join(out, "args.gn"), args);
  console.log(`wrote ${join(out, "args.gn")}`);
}

// The laptop has 15 GB of RAM: 12 jobs left about 2 GB free in M0.
const jobs = flag("--jobs") ?? String(Math.max(1, cpus().length - 4));

const depotTools =
  process.env.DEPOT_TOOLS ?? (windows ? "C:\\src\\depot_tools" : join(homedir(), "depot_tools"));
const log = join(dirname(src), compileOnly ? `compile-check-${outName}.log` :
  release ? "build-daily.log" : outName === "Release" ? "build.log" : `build-${outName}.log`);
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

async function pump(stream: ReadableStream<Uint8Array>) {
  const decoder = new TextDecoder();
  for await (const chunk of stream) {
    const text = decoder.decode(chunk);
    process.stdout.write(text);
    appendFileSync(log, text);
  }
}

async function runLogged(command: string[]) {
  const proc = Bun.spawn(shell(command), { cwd: src, env, stdout: "pipe", stderr: "pipe" });
  await Promise.all([pump(proc.stdout), pump(proc.stderr)]);
  return proc.exited;
}

function finish(code: number): never {
  const minutes = ((Date.now() - started.getTime()) / 60000).toFixed(1);
  appendFileSync(log, `exit ${code} after ${minutes} min\n`);
  console.log(`exit ${code} after ${minutes} min`);
  process.exit(code);
}

// A new output folder has no build files until GN makes them; after that
// ninja runs GN itself whenever args.gn changes.
const headerCount = compileOnly ? generateHeaderChecks(src) : 0;
if (compileOnly || !existsSync(join(out, "build.ninja"))) {
  const code = await runLogged(["gn", "gen", out]);
  if (code !== 0) finish(code);
}

const abiPath = join(out, ENGINE_ABI_FILE);
const abi = windows && !compileOnly ? readEngineAbi(join(src, "jaal", "public", "jaal_engine.h")) : undefined;
if (abi) rmSync(abiPath, { force: true });
if (!compileOnly) rmSync(join(out, BUILD_INFO), { force: true });

// The engine loads its built-in uBlock Origin from beside chrome.exe. Fetch
// it before the compile so a failed download costs seconds, not the build.
if (!compileOnly && windows) {
  try {
    console.log(`uBlock Origin in ${await installUblock(out)}`);
  } catch (error) {
    console.error(`uBlock Origin: ${error instanceof Error ? error.message : String(error)}`);
    finish(1);
  }
}
const batches = compileOnly
  ? targetBatches([...jaalObjects(src, out, headerCount), ...patchedChromiumObjects(src, out)], 6000)
  : [["chrome"]];
// A Depot run spends half an hour reaching the compile check, so there it
// reports every error at once. The laptop stops at the first.
const stopAtFirst = compileOnly && local;
let code = 0;
for (const targets of batches) {
  const exit = await runLogged(["autoninja", "-C", out, "-j", jobs, "-k", stopAtFirst ? "1" : "0", ...targets]);
  if (exit !== 0) code = exit;
  if (exit !== 0 && stopAtFirst) break;
}
if (code === 0 && abi) {
  // Tie the compiled ABI to this DLL, even if the source tree changes later.
  const chromeSha256 = await hashFile(join(out, "chrome.dll"));
  writeFileSync(abiPath, `${JSON.stringify({ abi, chromeSha256 })}\n`);
}
if (code === 0 && local && windows) {
  if (!compileOnly) {
    console.log(`saved the engine in ${saveEngine(out, argsName)}`);
  } else if (head && cleanHead() === head) {
    mkdirSync(dirname(compileStamp), { recursive: true });
    writeFileSync(compileStamp, `${head}\n`);
    console.log(`Recorded compile check for ${head}.`);
  } else {
    console.log("Compile check passed. A clean, unchanged commit is required to record it for Depot.");
  }
}
finish(code);
