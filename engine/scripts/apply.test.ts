import { expect, test } from "bun:test";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { run } from "./lib";

test("apply reapplies overlapping patches and restores files dropped from the series", () => {
  const root = mkdtempSync(join(tmpdir(), "jaal-apply-test-"));
  const checkout = join(root, "chromium");
  const engine = join(root, "engine");
  const patches = join(engine, "patches");
  try {
    mkdirSync(checkout);
    run(["git", "init", "-q"], checkout);
    run(["git", "config", "core.autocrlf", "false"], checkout);
    for (const path of ["shared.cc", "branch.cc", "other.cc"]) {
      writeFileSync(join(checkout, path), "stock\n");
    }
    run(["git", "add", "."], checkout);
    run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--no-gpg-sign", "-m", "stock"], checkout);

    const scripts = join(engine, "scripts");
    const script = join(scripts, "apply.ts");
    mkdirSync(scripts, { recursive: true });
    mkdirSync(patches);
    mkdirSync(join(engine, "src"));
    mkdirSync(join(engine, "public"));
    copyFileSync(join(import.meta.dir, "apply.ts"), script);
    copyFileSync(join(import.meta.dir, "heavy.ts"), join(scripts, "heavy.ts"));
    copyFileSync(join(import.meta.dir, "lib.ts"), join(scripts, "lib.ts"));
    const commit = run(["git", "rev-parse", "HEAD"], checkout).out.trim();
    writeFileSync(join(engine, "chromium.lock"), `version = "1.0"\ncommit = "${commit}"\n`);
    writeFileSync(join(engine, "public", "jaal_engine.h"), "// fixture header\n");

    const writePatch = (name: string, path: string, before: string, after: string) => {
      writeFileSync(join(patches, name), `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -1 +1 @@\n-${before}\n+${after}\n`);
    };
    writePatch("first.patch", "shared.cc", "stock", "first");
    writePatch("second.patch", "shared.cc", "first", "second");
    writePatch("branch.patch", "branch.cc", "stock", "branch");
    const series = join(patches, "series");
    const branchSeries = "first.patch\nsecond.patch\nbranch.patch\n";
    const apply = () => {
      const result = Bun.spawnSync([process.execPath, script], {
        cwd: root, env: { ...process.env, CI: "true", JAAL_CHROMIUM_SRC: checkout },
      });
      if (result.exitCode !== 0) throw new Error(result.stderr.toString());
    };
    const contents = (path: string) => readFileSync(join(checkout, path), "utf8");

    writeFileSync(series, branchSeries);
    apply();
    expect(contents("shared.cc")).toBe("second\n");
    expect(contents("branch.cc")).toBe("branch\n");
    apply();
    expect(contents("shared.cc")).toBe("second\n");

    writeFileSync(join(checkout, "shared.cc"), "first\n");
    writeFileSync(join(checkout, "other.cc"), "local edit\n");
    run(["git", "add", "shared.cc", "other.cc"], checkout);
    writeFileSync(series, "first.patch\n");
    apply();
    expect(contents("shared.cc")).toBe("first\n");
    expect(contents("branch.cc")).toBe("stock\n");
    expect(contents("other.cc")).toBe("local edit\n");
    expect(run(["git", "diff", "--cached", "--name-only"], checkout).out.trim()).toBe("other.cc");

    writeFileSync(series, branchSeries);
    apply();
    expect(contents("shared.cc")).toBe("second\n");
    expect(contents("branch.cc")).toBe("branch\n");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
