// `bun scripts/pr-checks.ts --pr <n> --checks a,b [--runner ...]`: runs a PR's
// Windows browser checks in pr-checks-windows.yml instead of on the laptop,
// waits for them, downloads the logs to target/pr-checks/<n>/<run ID>/ and
// prints a result per check. Exits 0 only when every check passed.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";

const usage = "bun scripts/pr-checks.ts --pr <n> --checks <suite | a,b> [--runner depot-windows-2025-8|depot-windows-2025-32|windows-2025] [--engine-run <id> | --engine-release <tag>] [--engine-artifact <name>] [--run <id>]";
const workflow = "pr-checks-windows.yml";
const runners = ["depot-windows-2025-8", "depot-windows-2025-32", "windows-2025"];
// The Depot plan ends on Dec 11. The free runner takes about twice as long.
const defaultRunner = Date.now() < Date.parse("2026-12-11T00:00:00-05:00") ? runners[0] : "windows-2025";
const repo = join(import.meta.dir, "..");
const poll = 30_000;
// The job itself may run 150 minutes.
const deadline = 160 * 60_000;
const pollFailures = 5;

type Step = { name: string; status: string; conclusion: string | null };
type Job = { name: string; status: string; conclusion: string | null; startedAt: string; completedAt: string; steps: Step[] };
type Run = { status: string; conclusion: string; url: string; displayTitle: string; jobs: Job[] };
export type CheckResult = { name: string; result: "PASS" | "FLAKY" | "FAIL" };

function gh(args: string[]): string {
  const result = Bun.spawnSync(["gh", ...args], { cwd: repo, stdout: "pipe", stderr: "pipe" });
  if (result.exitCode !== 0) throw new Error(`gh ${args.join(" ")} failed: ${result.stderr.toString().trim()}`);
  return result.stdout.toString();
}

// The table checks.ts prints after a suite: `name  PASS  12.3s (pass)  ...`.
export function parseCheckTable(text: string): CheckResult[] {
  return text.split(/\r?\n/).flatMap((line) => {
    const match = /^(\S+)\s+(PASS|FLAKY|FAIL)\s/.exec(line);
    return match ? [{ name: match[1], result: match[2] as CheckResult["result"] }] : [];
  });
}

function findFile(dir: string, name: string): string | undefined {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isFile() && entry.name === name) return path;
    if (entry.isDirectory()) {
      const found = findFile(path, name);
      if (found) return found;
    }
  }
  return undefined;
}

type Options = { checks?: string; runner: string; "engine-run"?: string; "engine-release"?: string; "engine-artifact"?: string; "workflow-ref"?: string };

function dispatch(values: Options, ref: string, request: string): string {
  const fields = { ref, checks: values.checks, runner: values.runner, engine_run: values["engine-run"], engine_release: values["engine-release"], engine_artifact: values["engine-artifact"], request };
  const args = ["workflow", "run", workflow, "--ref", values["workflow-ref"] ?? "main"];
  for (const [key, value] of Object.entries(fields)) if (value) args.push("-f", `${key}=${value}`);
  const printed = /\/actions\/runs\/(\d+)/.exec(gh(args))?.[1];
  if (printed) return printed;
  // Older gh prints no run URL; the request tag in the run name finds it.
  for (let tries = 0; tries < 20; tries++) {
    Bun.sleepSync(3000);
    const runs = JSON.parse(gh(["run", "list", "--workflow", workflow, "--event", "workflow_dispatch", "--limit", "30", "--json", "databaseId,displayTitle"])) as { databaseId: number; displayTitle: string }[];
    const found = runs.find((run) => run.displayTitle.endsWith(` ${request}`));
    if (found) return String(found.databaseId);
  }
  throw new Error(`dispatched ${workflow} but found no run named for ${request} within a minute`);
}

function minutes(job: Job): number {
  return Math.max(0, (Date.parse(job.completedAt) - Date.parse(job.startedAt)) / 60_000);
}

async function wait(id: string): Promise<Run> {
  const started = Date.now();
  let last = "";
  let failures = 0;
  for (;;) {
    let view: Run;
    try {
      view = JSON.parse(gh(["run", "view", id, "--json", "status,conclusion,url,displayTitle,jobs"])) as Run;
      failures = 0;
    } catch (error) {
      if (++failures >= pollFailures) throw error;
      await Bun.sleep(poll);
      continue;
    }
    if (view.status === "completed") return view;
    const job = view.jobs.find((j) => j.status === "in_progress");
    const step = job?.steps.find((s) => s.status === "in_progress")?.name ?? view.status;
    if (step !== last) console.log(`${new Date().toLocaleTimeString()}  ${step}`);
    last = step;
    if (Date.now() - started > deadline) throw new Error(`run ${id} is still ${view.status} after ${deadline / 60_000} minutes: ${view.url}`);
    await Bun.sleep(poll);
  }
}

async function main() {
  const { values } = parseArgs({
    options: {
      pr: { type: "string" },
      checks: { type: "string" },
      runner: { type: "string", default: defaultRunner },
      "engine-run": { type: "string" },
      "engine-release": { type: "string" },
      "engine-artifact": { type: "string" },
      "workflow-ref": { type: "string" },
      run: { type: "string" },
      help: { type: "boolean" },
    },
  });
  if (values.help) return console.log(usage);
  if (!values.pr || !/^\d+$/.test(values.pr)) throw new Error("--pr <number> is required");
  if (!runners.includes(values.runner)) throw new Error(`--runner is one of ${runners.join(", ")}`);
  if (values.run !== undefined && !/^\d+$/.test(values.run)) throw new Error("--run takes a run ID");
  if (values["engine-run"] && values["engine-release"]) throw new Error("name --engine-run or --engine-release, not both");
  if (Boolean(values["engine-run"] || values["engine-release"]) !== Boolean(values["engine-artifact"])) {
    throw new Error("--engine-artifact goes with --engine-run or --engine-release");
  }

  let id = values.run;
  if (!id) {
    if (!values.checks) throw new Error("--checks is required");
    const pr = JSON.parse(gh(["pr", "view", values.pr, "--json", "headRefOid,isCrossRepository,state"])) as { headRefOid: string; isCrossRepository: boolean; state: string };
    // A fork's code would run on a paid runner with this repository's token.
    if (pr.isCrossRepository) throw new Error(`PR ${values.pr} comes from a fork; check it locally`);
    if (pr.state !== "OPEN") throw new Error(`PR ${values.pr} is ${pr.state.toLowerCase()}`);
    const request = `pr${values.pr}-${crypto.randomUUID().slice(0, 8)}`;
    id = dispatch(values, pr.headRefOid, request);
    console.log(`Checking ${values.checks} on PR ${values.pr} at ${pr.headRefOid.slice(0, 10)} on ${values.runner}: run ${id}`);
    console.log(`Resume with --pr ${values.pr} --run ${id} if this stops.`);
  }

  const run = await wait(id).catch((error: unknown) => {
    throw new Error(`${error instanceof Error ? error.message : error}\nThe run goes on; resume with --pr ${values.pr} --run ${id}.`);
  });
  const dir = join(repo, "target", "pr-checks", values.pr, id);
  // gh run download refuses to overwrite, and a resumed run downloads again.
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const download = Bun.spawnSync(["gh", "run", "download", id, "--dir", dir], { cwd: repo, stdout: "pipe", stderr: "pipe" });
  const table = existsSync(dir) ? findFile(dir, "checks.txt") : undefined;
  const results = table ? parseCheckTable(readFileSync(table, "utf8")) : [];

  console.log(`\n${run.displayTitle}: ${run.conclusion}\n${run.url}`);
  for (const job of run.jobs) {
    const failed = job.steps.filter((step) => step.conclusion === "failure").map((step) => step.name);
    console.log(`  ${job.name}: ${job.conclusion} in ${minutes(job).toFixed(1)} min${failed.length ? `, failed at: ${failed.join(", ")}` : ""}`);
  }
  if (results.length) {
    const width = Math.max(...results.map((r) => r.name.length));
    console.log("");
    for (const r of results) console.log(`  ${r.name.padEnd(width)}  ${r.result}`);
  } else if (download.exitCode === 0) {
    console.log("\nNo check results: the run stopped before the checks finished. Read the failed step's log on the run page.");
  }
  console.log(download.exitCode === 0 ? `\nLogs and screenshots: ${dir}` : `\nCould not download the artifacts: ${download.stderr.toString().trim()}`);
  if (run.conclusion !== "success" || results.some((r) => r.result !== "PASS")) process.exitCode = 1;
}

if (import.meta.main) {
  try {
    await main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    console.error(usage);
    process.exitCode = 1;
  }
}
