// Run the native Windows browser checks. Each child owns its browser process
// tree and profile. The runner keeps the output of both attempts on failure.
import { closeSync, mkdirSync, mkdtempSync, openSync, readdirSync } from "node:fs";
import { availableParallelism, freemem, totalmem } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { checkEngineFiles, sleep } from "./accept";
import { REPO } from "./lib";
import { holdHeavy } from "./slot";

const usage = "bun engine/scripts/checks.ts [--only address-bar,sidebar | --suite release] [--jobs N|auto] [--timeout SECONDS] [--runner-desktop]";
const scripts = readdirSync(import.meta.dir)
  // The nightly soak runs separately and exceeds the suite's timeout.
  .filter((file) => file !== "check-daily.ts")
  .flatMap((file) => /^check-(.+)\.ts$/.exec(file)?.[1] ?? [])
  .sort();
const gib = 1024 ** 3;
const reservedMemory = 2 * gib;
const memoryPerCheck = gib;
// A UI-only release runs these instead of the whole suite: the installed
// app's launch, the address bar, sidebar, AI on and off, Settings, the
// Library and restore. A full engine build runs everything.
export const suites: Record<string, string[]> = {
  release: ["shell-launch", "address-bar", "sidebar", "ai-thread", "ai-off", "settings", "library", "restore"],
};

// How many checks run at once. The laptop shares its cores and its check
// slots with other worktrees and the developer, so it keeps to a quarter of
// its cores and three slots. A CI runner is the suite's own machine: half its
// cores, and as many checks as fit in its memory at memoryPerCheck each.
export function machineJobs(runner: boolean, cores = availableParallelism(), memory = totalmem()): number {
  if (!runner) return Math.min(3, Math.max(1, Math.floor(cores / 4)));
  const fit = Math.floor((memory - reservedMemory) / memoryPerCheck);
  return Math.max(1, Math.min(8, Math.floor(cores / 2), fit));
}

function positiveInteger(value: string, flag: string): number {
  const number = Number(value);
  if (!/^\d+$/.test(value) || !Number.isSafeInteger(number) || number < 1 || number > 10_000) {
    throw new Error(`${flag} must be an integer from 1 to 10000`);
  }
  return number;
}

async function main() {
  const { values } = parseArgs({
    options: {
      only: { type: "string" },
      suite: { type: "string" },
      jobs: { type: "string", default: "3" },
      timeout: { type: "string", default: "180" },
      "runner-desktop": { type: "boolean" },
      help: { type: "boolean" },
    },
  });
  if (values.help) {
    console.log(usage);
    console.log(`Checks: ${scripts.join(", ")}`);
    for (const [name, list] of Object.entries(suites)) console.log(`Suite ${name}: ${list.join(", ")}`);
    return;
  }

  if (values.only !== undefined && values.suite !== undefined) throw new Error("pass --only or --suite, not both");
  const suite = values.suite === undefined ? undefined : suites[values.suite];
  if (values.suite !== undefined && !suite) throw new Error(`unknown suite ${JSON.stringify(values.suite)}. Suites: ${Object.keys(suites).join(", ")}`);
  const names = suite ?? (values.only === undefined ? scripts : [...new Set(values.only.split(",").map((name) => name.trim()))]);
  for (const name of names) {
    if (!scripts.includes(name)) throw new Error(`unknown check ${JSON.stringify(name)}. Run with --help to list the checks.`);
  }
  const runner = Boolean(values["runner-desktop"]);
  const capacity = machineJobs(runner);
  const asked = values.jobs === "auto" ? capacity : positiveInteger(values.jobs, "--jobs");
  const jobs = Math.min(names.length, asked, capacity);
  const timeout = positiveInteger(values.timeout, "--timeout") * 1000;
  if (runner && process.env.GITHUB_ACTIONS !== "true") {
    throw new Error("--runner-desktop requires a GitHub Actions runner");
  }
  if (process.platform !== "win32") throw new Error("the native browser checks run on Windows");
  checkEngineFiles();

  // One ticket for the whole suite; its checks share it.
  await holdHeavy(`browser checks: ${values.suite ?? values.only ?? "all"}`);
  const root = join(REPO, "target", "profiles", "check-runs");
  mkdirSync(root, { recursive: true });
  const logs = mkdtempSync(join(root, "run-"));
  const active = new Set<ReturnType<typeof Bun.spawn>>();
  const stop = (code: number) => {
    for (const child of active) {
      if (child.exitCode === null) child.kill();
    }
    process.exit(code);
  };
  process.once("SIGINT", () => stop(130));
  process.once("SIGTERM", () => stop(143));

  async function run(name: string, attempt: number) {
    // Count checks already starting against the budget. Chromium may not
    // have committed their memory by the time another worker gets here.
    const started = performance.now();
    let told = false;
    while (freemem() < reservedMemory + memoryPerCheck * (active.size + 1)) {
      if (!told && active.size === 0) {
        console.log(`Waiting for 3 GiB of available memory (${(freemem() / gib).toFixed(1)} GiB free).`);
        told = true;
      }
      if (performance.now() - started > 60_000 && active.size === 0) {
        throw new Error(`only ${(freemem() / gib).toFixed(1)} GiB available. The checks need 3 GiB to start.`);
      }
      await sleep(1000);
    }
    const log = join(logs, `${name}-${attempt}.log`);
    const launched = performance.now();
    let timedOut = false;
    let status = "spawn failed";
    const fd = openSync(log, "w");
    try {
      const child = Bun.spawn([
        "powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File",
        join(import.meta.dir, "check-desktop.ps1"), process.execPath, join(import.meta.dir, `check-${name}.ts`),
        ...(runner ? ["-UseRunnerDesktop", "-Slots", String(jobs)] : []),
      ], { env: { ...process.env }, stdout: fd, stderr: fd });
      active.add(child);
      const timer = setTimeout(() => {
        if (child.exitCode === null) {
          timedOut = true;
          // Closing the launcher's job handle terminates its browser tree.
          child.kill();
        }
      }, timeout);
      try {
        const code = await child.exited;
        status = timedOut ? "timeout" : code === 0 ? "pass" : code === 75 ? "host busy" : `exit ${code}`;
      } finally {
        clearTimeout(timer);
        active.delete(child);
      }
    } catch (error) {
      console.error(`${name}: ${error}`);
    } finally {
      closeSync(fd);
    }
    const seconds = ((performance.now() - launched) / 1000).toFixed(1);
    console.log(`${name} attempt ${attempt}: ${status} (${seconds}s)`);
    return { status, seconds };
  }

  console.log(`Running ${names.length} checks with up to ${jobs} jobs (${availableParallelism()} cores, ${(totalmem() / gib).toFixed(0)} GiB). Logs: ${logs}`);
  const started = performance.now();
  const results = new Map<string, Awaited<ReturnType<typeof run>>>();
  const retries = new Map<string, Awaited<ReturnType<typeof run>>>();
  const queue = names.values();
  const workers = await Promise.allSettled(Array.from({ length: jobs }, async () => {
    for (const name of queue) results.set(name, await run(name, 1));
  }));
  for (const worker of workers) {
    if (worker.status === "rejected") throw worker.reason;
  }
  // Retry alone so failures due to contention are visible in the summary.
  for (const name of names) {
    if (results.get(name)!.status !== "pass") retries.set(name, await run(name, 2));
  }

  const width = Math.max(5, ...names.map((name) => name.length));
  console.log(`\n${"Check".padEnd(width)}  Result  First attempt     Retry`);
  let flakes = 0;
  let failures = 0;
  for (const name of names) {
    const first = results.get(name)!;
    const retry = retries.get(name);
    const label = first.status === "pass" ? "PASS" : retry?.status === "pass" ? "FLAKY" : "FAIL";
    if (label === "FLAKY") flakes++;
    if (label === "FAIL") failures++;
    const describe = (attempt: typeof first) => `${attempt.seconds}s (${attempt.status})`;
    console.log(`${name.padEnd(width)}  ${label.padEnd(6)}  ${describe(first).padEnd(16)}  ${retry ? describe(retry) : ""}`);
  }
  console.log(`\n${names.length - flakes - failures} passed, ${flakes} flaky, ${failures} failed in ${((performance.now() - started) / 1000).toFixed(1)}s`);
  console.log(`Logs: ${logs}`);
  if (flakes || failures) process.exitCode = 1;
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
