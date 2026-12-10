import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { cleanHead, compileStamp } from "./compile-check";
import { checkCompiledIn } from "./compiled-in";
import { REPO, run } from "./lib";
import { holdSlot } from "./slot";
import { dispatchUiOnly } from "./ui-dispatch";

const repository = "jaal-browser/jaal";
const runner = "depot-windows-2025-32";

// A UI-only release builds no engine, so none of the checks below apply.
if (process.argv.includes("--ui-only")) process.exit(dispatchUiOnly(process.argv.slice(2), repository));

function refuse(message: string): never {
  console.error(`Depot dispatch refused. ${message}`);
  process.exit(1);
}

const { values } = parseArgs({
  args: process.argv.slice(2),
  options: {
    args: { type: "string", default: "windows-x64-release" },
    runner: { type: "string", default: runner },
    "dry-run": { type: "boolean" },
    "preflight-only": { type: "boolean" },
    "fresh-out": { type: "boolean" },
    n: { type: "string" },
    "delta-from-run": { type: "string" },
    "compiled-in": { type: "string" },
    "compile-on-depot": { type: "boolean" },
  },
});
if (values.runner !== runner) refuse(`Use ${runner}.`);
if (values["compile-on-depot"] && values["compiled-in"]) refuse("Pass --compile-on-depot or --compiled-in, not both.");
if (!["windows-x64-release", "windows-x64-official"].includes(values.args)) {
  refuse("Choose windows-x64-release or windows-x64-official for --args.");
}

const head = cleanHead() ?? refuse("Commit or remove local changes first.");
const branch = run(["git", "branch", "--show-current"], REPO).out.trim();
if (!branch) refuse("Check out a branch first.");
const compiledIn = values["compiled-in"];
let compiledInChecked = false;
function checkStamp() {
  // The workflow compiles jaal's sources and the patched Chromium files before
  // the full build, so a compile error still stops the run about 35 minutes in.
  // Use it when the laptop's out folder is too stale for a local compile check.
  if (values["compile-on-depot"]) return;
  if (compiledIn) {
    if (compiledInChecked) return;
    const problem = checkCompiledIn(compiledIn, repository, head, values.args);
    if (problem) refuse(`Run ${compiledIn} cannot stand in for a local compile check of ${head}. ${problem}`);
    compiledInChecked = true;
    return;
  }
  if (!existsSync(compileStamp) || readFileSync(compileStamp, "utf8").trim() !== head) {
    refuse(`No passing compile check for ${head}. Run bun engine/scripts/build.ts --compile-check on this commit.`);
  }
}

function checkPushedHead() {
  const remote = run(["git", "ls-remote", `https://github.com/${repository}.git`, `refs/heads/${branch}`], REPO);
  if (remote.out.split("\t")[0] !== head || cleanHead() !== head ||
      run(["git", "branch", "--show-current"], REPO).out.trim() !== branch) {
    refuse(`Push the clean branch ${branch} at ${head} to ${repository} first.`);
  }
}

checkStamp();
checkPushedHead();
if (values["compile-on-depot"]) console.log(`No local compile check for ${head}: the run's compile-check step is the first compile.`);
// The workflow builds these before Chromium. Two PRs that merged cleanly but
// did not compile together once failed a paid run at this step. A preflight
// run only checks the disk.
if (!values["preflight-only"]) {
  const ui = Bun.spawnSync([
    process.execPath, join(REPO, "scripts", "heavy.ts"),
    "cargo", "build", "--locked", "-p", "jaal-ui", "-p", "jaal-launcher", "-p", "jaal-cli", "--release",
  ], { cwd: REPO, env: { ...process.env }, stdout: "inherit", stderr: "inherit" });
  if (ui.exitCode !== 0) refuse("The UI library and launcher do not build.");
}
await holdSlot("verify Depot dispatch");
checkStamp();
for (const [script, ...flags] of [["apply.ts"], ["check.ts"], ["bindgen.ts", "--check"]]) {
  const step = Bun.spawnSync([process.execPath, join(import.meta.dir, script), ...flags], {
    cwd: REPO, env: { ...process.env }, stdout: "inherit", stderr: "inherit",
  });
  if (step.exitCode !== 0) refuse(`${script} failed.`);
}
checkPushedHead();

const command = [
  "gh", "workflow", "run", "engine-windows.yml", "--repo", repository, "--ref", branch,
  "-f", `checked_sha=${head}`, "-f", `runner=${runner}`, "-f", `args=${values.args}`,
  "-f", `preflight_only=${Boolean(values["preflight-only"])}`, "-f", `reuse_out=${!values["fresh-out"]}`,
];
if (values.n) command.push("-f", `n=${values.n}`);
if (values["delta-from-run"]) command.push("-f", `delta_from_run=${values["delta-from-run"]}`);

if (values["dry-run"]) {
  console.log(`Depot checks passed for ${head}. Dry run, no workflow dispatched.\n${command.join(" ")}`);
} else {
  const dispatch = Bun.spawnSync(command, { cwd: REPO, stdout: "inherit", stderr: "inherit" });
  process.exitCode = dispatch.exitCode ?? 1;
}
