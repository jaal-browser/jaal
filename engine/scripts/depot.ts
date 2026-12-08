import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { cleanHead, compileStamp } from "./compile-check";
import { checkCompiledIn } from "./compiled-in";
import { REPO, run } from "./lib";
import { holdSlot } from "./slot";
import { UI_RELEASE_RUNNER, checkUiOnly } from "./ui-release";

const repository = "jaal-browser/jaal";
const engineRunner = "depot-windows-2025-32";

function refuse(message: string): never {
  console.error(`Depot dispatch refused. ${message}`);
  process.exit(1);
}

const { values } = parseArgs({
  args: process.argv.slice(2),
  options: {
    args: { type: "string", default: "windows-x64-release" },
    runner: { type: "string" },
    "dry-run": { type: "boolean" },
    "preflight-only": { type: "boolean" },
    "fresh-out": { type: "boolean" },
    n: { type: "string" },
    "delta-from-run": { type: "string" },
    "compiled-in": { type: "string" },
    "ui-only": { type: "boolean" },
    "engine-run": { type: "string" },
    daily: { type: "boolean" },
  },
});
const uiOnly = Boolean(values["ui-only"]);
const runner = uiOnly ? UI_RELEASE_RUNNER : engineRunner;
if ((values.runner ?? runner) !== runner) refuse(`Use ${runner}.`);
if (!["windows-x64-release", "windows-x64-official"].includes(values.args)) {
  refuse("Choose windows-x64-release or windows-x64-official for --args.");
}
if (uiOnly) {
  if (!values["engine-run"]) refuse("--ui-only needs --engine-run <run ID>, a Windows run whose engine artifact to ship.");
  if (values["compiled-in"] || values["preflight-only"] || values["fresh-out"] || values.n) {
    refuse("--ui-only builds no engine. Leave out --compiled-in, --preflight-only, --fresh-out and --n.");
  }
} else if (values["engine-run"] || values.daily) {
  refuse("--engine-run and --daily go with --ui-only.");
}

const head = cleanHead() ?? refuse("Commit or remove local changes first.");
const branch = run(["git", "branch", "--show-current"], REPO).out.trim();
if (!branch) refuse("Check out a branch first.");
const compiledIn = values["compiled-in"];
let compiledInChecked = false;
function checkStamp() {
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

function step(script: string, ...flags: string[]) {
  const result = Bun.spawnSync([process.execPath, join(import.meta.dir, script), ...flags], {
    cwd: REPO, env: { ...process.env }, stdout: "inherit", stderr: "inherit",
  });
  if (result.exitCode !== 0) refuse(`${script} failed.`);
}

function dispatch(command: string[]) {
  if (values["dry-run"]) {
    console.log(`Depot checks passed for ${head}. Dry run, no workflow dispatched.\n${command.join(" ")}`);
    return;
  }
  const started = Bun.spawnSync(command, { cwd: REPO, stdout: "inherit", stderr: "inherit" });
  process.exitCode = started.exitCode ?? 1;
}

const release = uiOnly ? checkUiOnly(values["engine-run"] ?? "", repository, head, values.args, values["delta-from-run"]) : undefined;
if (typeof release === "string") refuse(release);
if (!uiOnly) checkStamp();
checkPushedHead();
// The workflow builds these before Chromium. Two PRs that merged cleanly but
// did not compile together once failed a paid run at this step. A preflight
// run only checks the disk.
if (!values["preflight-only"]) {
  const ui = Bun.spawnSync([
    process.execPath, join(REPO, "scripts", "heavy.ts"),
    "cargo", "build", "--locked", "-p", "jaal-ui", "-p", "jaal-launcher", "--release",
  ], { cwd: REPO, env: { ...process.env }, stdout: "inherit", stderr: "inherit" });
  if (ui.exitCode !== 0) refuse("The UI library and launcher do not build.");
}

if (release) {
  // The engine is already built, so the Chromium tree is left alone. The Rust
  // bindings still have to match the header the engine was built from.
  step("bindgen.ts", "--check");
  checkPushedHead();
  const command = [
    "gh", "workflow", "run", "release-windows.yml", "--repo", repository, "--ref", branch,
    "-f", `checked_sha=${head}`, "-f", `runner=${runner}`,
    "-f", `artifact_run=${release.artifactRun}`, "-f", `engine_run=${release.engineRun}`,
    "-f", `engine_artifact=${release.artifact}`, "-f", `daily_check=${Boolean(values.daily)}`,
  ];
  if (release.deltaFromRun) command.push("-f", `delta_from_run=${release.deltaFromRun}`);
  console.log(`Shipping ${release.artifact} from run ${release.artifactRun}` +
    `${release.deltaFromRun ? `, delta from run ${release.deltaFromRun}` : ", no delta"}.`);
  dispatch(command);
} else {
  await holdSlot("verify Depot dispatch");
  checkStamp();
  for (const script of ["apply.ts", "check.ts"]) step(script);
  step("bindgen.ts", "--check");
  checkPushedHead();

  const command = [
    "gh", "workflow", "run", "engine-windows.yml", "--repo", repository, "--ref", branch,
    "-f", `checked_sha=${head}`, "-f", `runner=${runner}`, "-f", `args=${values.args}`,
    "-f", `preflight_only=${Boolean(values["preflight-only"])}`, "-f", `reuse_out=${!values["fresh-out"]}`,
  ];
  if (values.n) command.push("-f", `n=${values.n}`);
  if (values["delta-from-run"]) command.push("-f", `delta_from_run=${values["delta-from-run"]}`);
  dispatch(command);
}
