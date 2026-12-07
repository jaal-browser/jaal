// The Chromium checkout has one tree and one build at a time. build.ts and
// apply.ts take a ticket here and hold it until they exit, so another
// worktree can't swap the tree under a running compile. Tickets are files
// named by arrival; the oldest live one holds the slot.
// `bun engine/scripts/build.ts --status` prints the queue. The same queue
// with two slots orders heavy jobs (holdHeavy, scripts/heavy.ts).

import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { freemem } from "node:os";
import { dirname, join } from "node:path";
import { chromiumSrc, run } from "./lib";

export type Ticket = { name: string; pid: number; branch: string; worktree: string; task: string; queued: string };

export const QUEUE = process.env.JAAL_BUILD_QUEUE ?? join(dirname(chromiumSrc()), "jaal-build-queue");
// A holder touches its ticket every 30 s. One untouched for 10 minutes
// belongs to a process that hung or a PID Windows gave to someone else.
const STALE_MS = 10 * 60_000;

function alive(pid: number) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === "EPERM";
  }
}

/// Live tickets, oldest first. Removes dead ones.
export function tickets(dir = QUEUE): Ticket[] {
  if (!existsSync(dir)) return [];
  const live: Ticket[] = [];
  for (const name of readdirSync(dir).filter((n) => n.endsWith(".json")).sort()) {
    const path = join(dir, name);
    try {
      const ticket = { ...JSON.parse(readFileSync(path, "utf8")), name } as Ticket;
      if (alive(ticket.pid) && Date.now() - statSync(path).mtimeMs < STALE_MS) live.push(ticket);
      else rmSync(path, { force: true });
    } catch {
      // Half-written by its owner; the next poll reads it.
    }
  }
  return live;
}

function branch(worktree: string) {
  const head = run(["git", "rev-parse", "--abbrev-ref", "HEAD"], worktree, { allowFail: true });
  return head.ok ? head.out.trim() : "?";
}

type SlotOptions = {
  dir?: string;
  worktree?: string;
  pollMs?: number;
  log?: (line: string) => void;
  /// How many tickets may run at once. Past the first, a ticket also waits
  /// for `extraFree` bytes of available RAM.
  capacity?: number;
  extraFree?: number;
  freeMemory?: () => number;
  /// What the queue is for, in the waiting message.
  what?: string;
  /// Set in the environment once held, so child processes skip the queue.
  envName?: string;
};

/// Waits for a slot and holds it until the process exits or `release` runs.
/// Tickets run in arrival order; the oldest always may.
export async function takeSlot(task: string, options: SlotOptions = {}): Promise<() => void> {
  const {
    dir = QUEUE, worktree = process.cwd(), pollMs = 1000, log = console.log, capacity = 1, extraFree = 0,
    freeMemory = freemem, what = "the Chromium build slot", envName = "JAAL_BUILD_SLOT",
  } = options;
  mkdirSync(dir, { recursive: true });
  const name = `${String(Date.now()).padStart(15, "0")}-${process.pid}.json`;
  const path = join(dir, name);
  const write = () => writeFileSync(path, JSON.stringify({
    pid: process.pid, branch: branch(worktree), worktree, task, queued: new Date().toISOString(),
  }));
  write();
  const heartbeat = setInterval(() => {
    const now = new Date();
    try {
      utimesSync(path, now, now);
    } catch {}
  }, 30_000);
  heartbeat.unref();
  const release = () => {
    clearInterval(heartbeat);
    rmSync(path, { force: true });
  };
  process.once("exit", release);
  let said = "";
  for (;;) {
    const queue = tickets(dir);
    const at = queue.findIndex((t) => t.name === name);
    if (at === 0 || (at > 0 && at < capacity && freeMemory() >= extraFree)) {
      process.env[envName] = name;
      return release;
    }
    if (at < 0) write();
    else {
      const ahead = queue.slice(0, at).map((t) => `${t.branch} (${t.task})`).join(", ");
      const message = at < capacity
        ? `waiting for ${(extraFree / 1024 ** 3).toFixed(0)} GiB of free RAM to run beside ${ahead}`
        : `waiting for ${what}: ${at} ahead, ${ahead}`;
      if (message !== said) log(message);
      said = message;
    }
    await Bun.sleep(pollMs);
  }
}

// Heavy jobs: Rust builds through bun run, engine builds and the browser
// suite. On Dec 7 a dozen cargo processes, a Chromium build and test
// browsers ran at once with under 1 GiB free; links took 5x as long and no
// browser check could reach its 3 GiB gate. A FIFO with a 4 GiB test for the
// second slot keeps a waiting check from being overtaken by new builds.
export const HEAVY_QUEUE = process.env.JAAL_HEAVY_QUEUE ?? join(dirname(chromiumSrc()), "jaal-heavy-queue");
const GIB = 1024 ** 3;

/// Takes a heavy-job slot unless this process tree holds one, on CI, or with
/// JAAL_HEAVY_JOBS=0.
export async function holdHeavy(task: string) {
  const capacity = Number(process.env.JAAL_HEAVY_JOBS ?? 2);
  if (process.env.JAAL_HEAVY_SLOT || process.env.GITHUB_ACTIONS === "true" || process.env.CI === "true" || capacity < 1) return;
  await takeSlot(task, {
    dir: HEAVY_QUEUE, capacity, extraFree: 4 * GIB, pollMs: 2000, what: "a heavy-job slot", envName: "JAAL_HEAVY_SLOT",
  });
}

/// Builds that started without the queue: a siso process on any out folder
/// of the checkout. Windows only; elsewhere returns [].
export function outsideBuilds(src = chromiumSrc()): string[] {
  if (process.platform !== "win32" || !existsSync(join(src, "out"))) return [];
  const busy: string[] = [];
  for (const out of readdirSync(join(src, "out"))) {
    const pidFile = join(src, "out", out, ".siso_lock.pid");
    if (!existsSync(pidFile)) continue;
    const pid = Number(/pid=(\d+)/.exec(readFileSync(pidFile, "utf8"))?.[1]);
    if (!pid || !alive(pid)) continue;
    const task = Bun.spawnSync(["tasklist", "/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], { stdout: "pipe" });
    if (/^"siso/i.test(task.stdout.toString().trim())) busy.push(`out/${out} (siso pid ${pid})`);
  }
  return busy;
}

/// Takes the slot for a script run on its own (apply.ts), unless build.ts
/// already holds it for this process tree or a CI runner owns the checkout.
export async function holdSlot(task: string, pollMs = 5000) {
  if (process.env.JAAL_BUILD_SLOT || process.env.GITHUB_ACTIONS === "true") return;
  await takeSlot(task);
  let said = "";
  for (let busy = outsideBuilds(); busy.length; busy = outsideBuilds()) {
    const message = `waiting for a build started outside the queue: ${busy.join(", ")}`;
    if (message !== said) console.log(message);
    said = message;
    await Bun.sleep(pollMs);
  }
}
