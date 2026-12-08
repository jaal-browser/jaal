import { expect, test } from "bun:test";
import { join } from "node:path";

const script = join(import.meta.dir, "build.ts");

function run(...args: string[]) {
  const child = Bun.spawnSync(["bun", script, ...args], { stdout: "pipe", stderr: "pipe" });
  return { code: child.exitCode, stderr: child.stderr.toString() };
}

test("an unknown argument stops build.ts before it builds anything", () => {
  const result = run("--stauts");
  expect(result.code).toBe(2);
  expect(result.stderr).toContain("unknown argument --stauts");
});

test("a flag that takes a value refuses to run without one", () => {
  expect(run("--jobs")).toEqual({ code: 2, stderr: "build.ts: --jobs needs a value.\n" });
  expect(run("--out", "--release")).toEqual({ code: 2, stderr: "build.ts: --out needs a value.\n" });
});
