import { expect, test } from "bun:test";
import { mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { takeSlot, tickets } from "./slot";

const ticket = (dir: string, at: number, pid: number, branch: string) =>
  writeFileSync(join(dir, `${String(at).padStart(15, "0")}-${pid}.json`), JSON.stringify({
    pid, branch, worktree: "w", task: "build out/Release", queued: new Date(at).toISOString(),
  }));

test("the oldest live ticket holds the slot and dead ones are dropped", () => {
  const dir = mkdtempSync(join(tmpdir(), "jaal-slot-"));
  try {
    ticket(dir, 2, process.pid, "second");
    ticket(dir, 1, 999_999_99, "dead");
    ticket(dir, 3, process.pid, "third");
    expect(tickets(dir).map((t) => t.branch)).toEqual(["second", "third"]);
    expect(readdirSync(dir)).toHaveLength(2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a waiter gets the slot when the holder exits, then gives it back", async () => {
  const dir = mkdtempSync(join(tmpdir(), "jaal-slot-"));
  const holder = Bun.spawn([process.execPath, "-e", "setTimeout(() => {}, 30000)"]);
  try {
    ticket(dir, 1, holder.pid, "holder");
    const lines: string[] = [];
    let got = false;
    const waiting = takeSlot("build out/Release", { dir, pollMs: 20, log: (line) => lines.push(line) }).then((release) => {
      got = true;
      return release;
    });
    await Bun.sleep(200);
    expect(got).toBe(false);
    expect(lines[0]).toContain("1 ahead, holder (build out/Release");
    holder.kill();
    await holder.exited;
    const release = await waiting;
    expect(tickets(dir).map((t) => t.pid)).toEqual([process.pid]);
    release();
    expect(tickets(dir)).toEqual([]);
  } finally {
    holder.kill();
    delete process.env.JAAL_BUILD_SLOT;
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a second heavy job waits for free RAM, a third for a slot", async () => {
  const dir = mkdtempSync(join(tmpdir(), "jaal-slot-"));
  const first = Bun.spawn([process.execPath, "-e", "setTimeout(() => {}, 30000)"]);
  const second = Bun.spawn([process.execPath, "-e", "setTimeout(() => {}, 30000)"]);
  let free = 1;
  const lines: string[] = [];
  const options = { dir, capacity: 2, extraFree: 3, freeMemory: () => free, pollMs: 20, log: (line: string) => lines.push(line), envName: "JAAL_TEST_SLOT" };
  try {
    ticket(dir, 1, first.pid, "first");
    let got = false;
    const waiting = takeSlot("check", options).then((release) => {
      got = true;
      return release;
    });
    await Bun.sleep(150);
    expect(got).toBe(false);
    expect(lines.at(-1)).toBe("waiting for 0 GiB of free RAM to run beside first (build out/Release)");
    free = 4;
    (await waiting)();

    ticket(dir, 2, second.pid, "second");
    got = false;
    const third = takeSlot("check", options).then((release) => {
      got = true;
      return release;
    });
    await Bun.sleep(150);
    expect(got).toBe(false);
    expect(lines.at(-1)).toContain("2 ahead");
    first.kill();
    await first.exited;
    (await third)();
  } finally {
    first.kill();
    second.kill();
    delete process.env.JAAL_TEST_SLOT;
    rmSync(dir, { recursive: true, force: true });
  }
});

test("build and browser-check launchers forward slot tokens assigned after startup", async () => {
  const build = await Bun.file(join(import.meta.dir, "build.ts")).text();
  expect(build).toMatch(/Bun\.spawnSync\(\[process\.execPath, join\(import\.meta\.dir, script\)\],\s*\{[^}]*env:\s*\{\s*\.\.\.process\.env\s*\}/);
  const checks = await Bun.file(join(import.meta.dir, "checks.ts")).text();
  expect(checks).toMatch(/join\(import\.meta\.dir, "check-desktop\.ps1"\)[\s\S]{0,300}\],\s*\{\s*env:\s*\{\s*\.\.\.process\.env\s*\}/);
});

test("a nested process skips its parent's Chromium and heavy queues", async () => {
  const dir = mkdtempSync(join(tmpdir(), "jaal-slot-child-"));
  const buildDir = join(dir, "build");
  const heavyDir = join(dir, "heavy");
  const original = {
    JAAL_BUILD_SLOT: process.env.JAAL_BUILD_SLOT,
    JAAL_HEAVY_SLOT: process.env.JAAL_HEAVY_SLOT,
  };
  const releaseBuild = await takeSlot("parent engine build", { dir: buildDir });
  const releaseHeavy = await takeSlot("parent heavy job", {
    dir: heavyDir, envName: "JAAL_HEAVY_SLOT",
  });
  const script = join(dir, "child.ts");
  writeFileSync(script, [
    'import { holdSlot, holdHeavy } from ' + JSON.stringify(join(import.meta.dir, "slot.ts")) + ';',
    'await holdSlot("child apply", 20);',
    'await holdHeavy("child browser check");',
    'console.log("child reused both slots");',
  ].join("\n"));
  try {
    const env = {
      ...process.env, JAAL_BUILD_QUEUE: buildDir, JAAL_HEAVY_QUEUE: heavyDir,
      CI: "false", GITHUB_ACTIONS: "false", JAAL_HEAVY_JOBS: "1",
    };
    const child = Bun.spawn([process.execPath, script], {
      env, stdout: "pipe", stderr: "pipe", signal: AbortSignal.timeout(2_000),
    });
    const [output, error, code] = await Promise.all([
      new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited,
    ]);
    expect({ output: output.trim(), error, code }).toEqual({
      output: "child reused both slots", error: "", code: 0,
    });
    expect(tickets(buildDir).map((entry) => entry.pid)).toEqual([process.pid]);
    expect(tickets(heavyDir).map((entry) => entry.pid)).toEqual([process.pid]);
  } finally {
    releaseHeavy();
    releaseBuild();
    for (const [name, value] of Object.entries(original)) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
    rmSync(dir, { recursive: true, force: true });
  }
});
