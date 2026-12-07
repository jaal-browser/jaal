import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { heavyLimits } from "./heavy";

test("the governor reserves cores and RAM for other work", () => {
  const gib = 1024 ** 3;
  expect(heavyLimits(4 * gib - 1, 16)).toEqual({ slots: 1, jobs: 1 });
  expect(heavyLimits(4 * gib, 16)).toEqual({ slots: 2, jobs: 1 });
  expect(heavyLimits(8 * gib, 6)).toEqual({ slots: 2, jobs: 2 });
  expect(heavyLimits(32 * gib, 2)).toEqual({ slots: 1, jobs: 1 });
});

test("a waiting command takes over when a slot owner dies", async () => {
  const temporary = mkdtempSync(join(tmpdir(), "jaal-heavy-test-"));
  const queue = join(temporary, "queue");
  const ready = join(temporary, "ready");
  const log = join(temporary, "child.ts");
  const env = { ...process.env, CI: "false", JAAL_HEAVY_QUEUE_DIR: queue, JAAL_HEAVY_TICKET: "", CARGO_BUILD_JOBS: "1" };
  writeFileSync(log, `
    import { heavyJob } from ${JSON.stringify(join(import.meta.dir, "heavy.ts"))};
    import { writeFileSync } from "node:fs";
    import { getPriority } from "node:os";
    if (process.argv[2] === "hold") {
      await heavyJob("bench");
      writeFileSync(${JSON.stringify(ready)}, "");
      await Bun.sleep(60_000);
    } else {
      console.log("child priority", getPriority(), "cargo jobs", process.env.CARGO_BUILD_JOBS);
      process.exit(23);
    }
  `);
  const holder = Bun.spawn([process.execPath, log, "hold"], { env, stdout: "ignore" });
  let waiting: ReturnType<typeof Bun.spawn> | undefined;
  try {
    const deadline = Date.now() + 10_000;
    while (!existsSync(ready) && holder.exitCode === null && Date.now() < deadline) await Bun.sleep(20);
    expect(existsSync(ready)).toBe(true);
    const child = Bun.spawn([process.execPath, join(import.meta.dir, "heavy.ts"), "--", process.execPath, log], { env, stdout: "pipe" });
    waiting = child;
    const lines = child.stdout.getReader();
    let output = "";
    while (!output.includes("waiting for a slot")) {
      const chunk = await lines.read();
      if (chunk.done) break;
      output += new TextDecoder().decode(chunk.value);
    }
    expect(output).toContain("waiting for a slot (1 ahead)");
    holder.kill("SIGKILL");
    await holder.exited;
    for (;;) {
      const chunk = await lines.read();
      if (chunk.done) break;
      output += new TextDecoder().decode(chunk.value);
    }
    expect(await child.exited).toBe(23);
    expect(output).toContain("child priority 19 cargo jobs 1");
  } finally {
    for (const process of [waiting, holder]) {
      if (process?.exitCode === null) process.kill("SIGKILL");
      await process?.exited;
    }
    rmSync(temporary, { recursive: true, force: true });
  }
}, 20_000);
