import { expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { rustInput } from "./ci-scope";

const REPO = join(import.meta.dir, "..");

test("Rust, AI and check-runner changes need the Rust checks; docs and scripts don't", () => {
  expect(rustInput(["docs/plan.md", "crates/jaal-ui/src/lib.rs"])).toBe("crates/jaal-ui/src/lib.rs");
  expect(rustInput(["Cargo.lock"])).toBe("Cargo.lock");
  expect(rustInput(["ai/fake.ts"])).toBe("ai/fake.ts");
  expect(rustInput(["VERSION"])).toBe("VERSION");
  expect(rustInput(["scripts/check.ts"])).toBe("scripts/check.ts");
  expect(rustInput([".github/workflows/checks.yml"])).toBe(".github/workflows/checks.yml");
  expect(rustInput(["docs/plan.md", "engine/scripts/depot.ts", "tools/board/board.ts", "scripts/version.ts"])).toBeUndefined();
  expect(rustInput(["VERSION.md", "crates.md", "engine/chromium.lock.bak"])).toBeUndefined();
  expect(rustInput([])).toBeUndefined();
});

test("every repo file Rust code reads outside crates/ counts as a Rust input", () => {
  const files = Bun.spawnSync(["git", "ls-files", "crates/*.rs"], { cwd: REPO }).stdout.toString().split("\n").filter(Boolean);
  expect(files.length).toBeGreaterThan(0);
  const outside: string[] = [];
  for (const file of files) {
    const crate = file.split("/").slice(0, 2).join("/");
    for (const [, literal] of readFileSync(join(REPO, file), "utf8").matchAll(/"((?:\.\.\/)+[^"]+)"/g)) {
      // include_str! resolves against the file, Path joins against the crate.
      for (const from of [dirname(file), crate]) {
        // Git and rustInput name paths with "/", which Windows' relative() doesn't.
        const path = relative(REPO, join(REPO, from, literal)).replaceAll("\\", "/");
        if (!path.startsWith("crates/") && !path.startsWith("target/") && existsSync(join(REPO, path))) outside.push(path);
      }
    }
  }
  expect(outside.length).toBeGreaterThan(0);
  expect(outside.filter((path) => rustInput([path]) === undefined)).toEqual([]);
});
