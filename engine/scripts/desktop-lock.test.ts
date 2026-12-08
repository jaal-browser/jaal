// `bun test ./engine/scripts`: the desktop lock waits for free memory, not
// the other way round.

import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { holdDesktopWhenFree } from "./accept";

const GIB = 1024 ** 3;

// screens.ts waited for memory while it held the lock, and kept every
// other browser check out for an hour.
test("the desktop lock is free while a run waits for memory, and taken after", async () => {
  const folder = mkdtempSync(join(tmpdir(), "jaal-lock-test-"));
  const lock = join(folder, "jaal-checks.lock");
  try {
    const readings = [1 * GIB, 2 * GIB, 4 * GIB];
    const heldWhileWaiting: boolean[] = [];
    const release = await holdDesktopWhenFree(3 * GIB, {
      lock,
      free: () => readings[0],
      wait: async () => {
        heldWhileWaiting.push(existsSync(lock));
        readings.shift();
      },
    });

    expect(heldWhileWaiting).toEqual([false, false]);
    expect(readFileSync(join(lock, "pid"), "utf8")).toBe(String(process.pid));

    release();
    expect(existsSync(lock)).toBe(false);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("screens.ts takes the desktop lock only through the memory gate", () => {
  const accept = readFileSync(join(import.meta.dir, "accept.ts"), "utf8");
  const screens = readFileSync(join(import.meta.dir, "screens.ts"), "utf8");
  expect(accept).not.toContain('entry === "screens.ts"');
  expect(screens).toContain("holdDesktopWhenFree(");
  expect(screens).not.toContain("freemem(");
});
