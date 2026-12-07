// `bun engine/scripts/heavy.ts -- cargo build -p jaal-ui --release`
import { mkdirSync, readFileSync, readdirSync, renameSync, rmSync, rmdirSync, writeFileSync } from "node:fs";
import { availableParallelism, freemem, homedir, setPriority } from "node:os";
import { join } from "node:path";

type Kind = "regular" | "engine" | "bench";
const gib = 1024 ** 3;
const queue = process.env.JAAL_HEAVY_QUEUE_DIR ?? join(homedir(), ".cache", "jaal-heavy");
const lock = join(queue, "lock");
const ticketPattern = /^\d+-(\d+)-(regular|engine|bench)-[\da-f-]+$/;

export function heavyLimits(memory: number, cores: number) {
  const freeCores = Math.max(1, cores - 2);
  const slots = memory < 4 * gib ? 1 : Math.min(2, freeCores);
  const jobs = Math.max(1, Math.floor(Math.min(freeCores, (memory - 2 * gib) / gib) / slots));
  return { slots, jobs };
}

function errorCode(error: unknown) {
  return (error as NodeJS.ErrnoException).code;
}

function read(path: string) {
  try {
    return readFileSync(path, "utf8");
  } catch (error) {
    if (errorCode(error) !== "ENOENT") throw error;
  }
}

function alive(ticket: string) {
  const match = ticketPattern.exec(ticket);
  if (!match) return false;
  try {
    process.kill(Number(match[1]), 0);
    return true;
  } catch (error) {
    if (errorCode(error) === "ESRCH") return false;
    if (errorCode(error) === "EPERM") return true;
    throw error;
  }
}

function removeClaim(directory: string, owner: string) {
  rmSync(join(directory, owner), { force: true });
  // A stale-lock reaper can race with another one. Delete only the old
  // owner's marker, then let rmdir refuse to touch a new owner's directory.
  try {
    rmdirSync(directory);
  } catch (error) {
    if (!["ENOENT", "ENOTEMPTY", "EEXIST"].includes(errorCode(error) ?? "")) throw error;
  }
}

function claimLock(proposal: string) {
  try {
    // Publish the lock directory with its owner already inside it. A live
    // lock is never empty, so rename can't replace it on either platform.
    renameSync(proposal, lock);
    return true;
  } catch (error) {
    if (!["EEXIST", "ENOTEMPTY", "EPERM", "EACCES"].includes(errorCode(error) ?? "")) throw error;
  }

  let owners: string[];
  try {
    owners = readdirSync(lock);
  } catch (error) {
    if (errorCode(error) === "ENOENT") return false;
    throw error;
  }
  // An empty directory can remain if the owner dies during release.
  const owner = owners[0];
  if (!owner || (ticketPattern.test(owner) && !alive(owner))) removeClaim(lock, owner ?? "unused");
  return false;
}

// The browser suite holds one slot for its children. Direct checks, engine
// builds and benchmarks take their own slots. CI runners have their own limits.
export async function heavyJob(kind: Kind = "regular"): Promise<number | undefined> {
  if (process.env.CI === "true") return;
  const inherited = process.env.JAAL_HEAVY_TICKET;
  if (inherited && alive(inherited)) {
    const jobs = read(join(queue, `ticket-${inherited}`));
    if (jobs) {
      const inheritedKind = ticketPattern.exec(inherited)![2];
      if (kind !== "regular" && kind !== inheritedKind) {
        throw new Error("Run the engine build or benchmark directly so it can acquire the right slot.");
      }
      return Number(jobs);
    }
  }

  mkdirSync(queue, { recursive: true });
  const id = `${Date.now()}-${process.pid}-${kind}-${crypto.randomUUID()}`;
  const ticket = join(queue, `ticket-${id}`);
  const proposal = join(queue, `claim-${id}`);
  writeFileSync(ticket, "", { flag: "wx" });
  const release = () => rmSync(ticket, { force: true });
  process.once("exit", release);

  try {
    let previouslyAhead = -1;
    for (;;) {
      mkdirSync(proposal);
      writeFileSync(join(proposal, id), "");
      if (!claimLock(proposal)) {
        removeClaim(proposal, id);
        await Bun.sleep(50);
        continue;
      }

      let jobs: number | undefined;
      let ahead: number;
      try {
        const active: Kind[] = [];
        const waiting: string[] = [];
        for (const entry of readdirSync(queue).sort()) {
          const other = entry.slice(entry.indexOf("-") + 1);
          const match = ticketPattern.exec(other);
          if (!match) continue;
          const path = join(queue, entry);
          if (entry.startsWith("claim-") && !alive(other)) removeClaim(path, other);
          if (!entry.startsWith("ticket-")) continue;
          if (!alive(other)) {
            rmSync(path, { force: true });
            continue;
          }
          const state = read(path);
          if (state === "") waiting.push(other);
          else if (state !== undefined) active.push(match[2] as Kind);
        }

        ahead = active.length + waiting.indexOf(id);
        const limits = heavyLimits(freemem(), availableParallelism());
        // Chromium builds share one checkout. Benchmarks need the host to
        // themselves so another governed command can't skew their samples.
        const blocked = active.includes("bench") || (kind === "bench" && active.length > 0)
          || (kind === "engine" && active.includes("engine"));
        if (waiting[0] === id && active.length < limits.slots && !blocked) {
          jobs = limits.jobs;
          writeFileSync(ticket, String(jobs));
        }
      } finally {
        removeClaim(lock, id);
      }

      if (jobs !== undefined) {
        // Windows gives children their parent's Idle priority. Unix children
        // inherit the niceness too.
        setPriority(19);
        process.env.JAAL_HEAVY_TICKET = id;
        const requested = Number(process.env.CARGO_BUILD_JOBS);
        process.env.CARGO_BUILD_JOBS = String(Math.min(jobs, requested > 0 ? requested : jobs, 4));
        console.log(`heavy job slot acquired (up to ${jobs} workers)`);
        return jobs;
      }
      if (ahead !== previouslyAhead) {
        console.log(`waiting for a slot (${ahead} ahead)`);
        previouslyAhead = ahead;
      }
      await Bun.sleep(500);
    }
  } catch (error) {
    removeClaim(proposal, id);
    release();
    throw error;
  }
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const command = args[0] === "--" ? args.slice(1) : args;
  if (command.length === 0) {
    console.error("Usage: bun engine/scripts/heavy.ts -- <command> [args...]");
    process.exit(1);
  }
  await heavyJob();
  const child = Bun.spawn(command, { env: { ...process.env }, stdin: "inherit", stdout: "inherit", stderr: "inherit" });
  process.once("SIGINT", () => child.kill("SIGINT"));
  process.once("SIGTERM", () => child.kill("SIGTERM"));
  const code = await child.exited;
  process.exitCode = code;
}
