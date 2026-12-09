import { expect, test } from "bun:test";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { run } from "./lib";

// A one-commit Chromium stand-in, an engine folder with apply.ts and
// check.ts, and helpers to run them against it.
function fixture(files: string[]) {
  const root = mkdtempSync(join(tmpdir(), "jaal-apply-test-"));
  const checkout = join(root, "chromium");
  const engine = join(root, "engine");
  const patches = join(engine, "patches");
  mkdirSync(checkout);
  run(["git", "init", "-q"], checkout);
  run(["git", "config", "core.autocrlf", "false"], checkout);
  for (const path of files) writeFileSync(join(checkout, path), "stock\n");
  run(["git", "add", "."], checkout);
  run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--no-gpg-sign", "-m", "stock"], checkout);

  const scripts = join(engine, "scripts");
  mkdirSync(scripts, { recursive: true });
  mkdirSync(patches);
  mkdirSync(join(engine, "src", "jaal"), { recursive: true });
  mkdirSync(join(engine, "public"));
  for (const name of ["apply.ts", "check.ts", "lib.ts", "slot.ts"]) copyFileSync(join(import.meta.dir, name), join(scripts, name));
  const commit = run(["git", "rev-parse", "HEAD"], checkout).out.trim();
  writeFileSync(join(engine, "chromium.lock"), `version = "1.0"\ncommit = "${commit}"\n`);
  writeFileSync(join(engine, "public", "jaal_engine.h"), "// fixture header\n");
  writeFileSync(join(engine, "src", "jaal", "own.cc"), "// jaal's own file\n");

  const script = (name: string) => Bun.spawnSync([process.execPath, join(scripts, name)], {
    cwd: root, env: { ...process.env, JAAL_CHROMIUM_SRC: checkout },
  });
  return {
    root,
    checkout,
    series: join(patches, "series"),
    writePatch(name: string, path: string, before: string, after: string) {
      writeFileSync(join(patches, name), `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -1 +1 @@\n-${before}\n+${after}\n`);
    },
    createPatch(name: string, path: string, text: string) {
      writeFileSync(join(patches, name), `diff --git a/${path} b/${path}\nnew file mode 100644\n--- /dev/null\n+++ b/${path}\n@@ -0,0 +1 @@\n+${text}\n`);
    },
    apply() {
      const result = script("apply.ts");
      if (result.exitCode !== 0) throw new Error(result.stderr.toString());
    },
    check: () => script("check.ts"),
    contents: (path: string) => readFileSync(join(checkout, path), "utf8"),
  };
}

test("apply reapplies overlapping patches and restores files dropped from the series", () => {
  const tree = fixture(["shared.cc", "branch.cc", "other.cc"]);
  const { checkout, series, contents } = tree;
  try {
    tree.writePatch("first.patch", "shared.cc", "stock", "first");
    tree.writePatch("second.patch", "shared.cc", "first", "second");
    tree.writePatch("branch.patch", "branch.cc", "stock", "branch");
    const branchSeries = "first.patch\nsecond.patch\nbranch.patch\n";

    writeFileSync(series, branchSeries);
    tree.apply();
    expect(contents("shared.cc")).toBe("second\n");
    expect(contents("branch.cc")).toBe("branch\n");
    tree.apply();
    expect(contents("shared.cc")).toBe("second\n");

    writeFileSync(join(checkout, "shared.cc"), "first\n");
    writeFileSync(join(checkout, "other.cc"), "local edit\n");
    run(["git", "add", "shared.cc", "other.cc"], checkout);
    writeFileSync(series, "first.patch\n");
    tree.apply();
    expect(contents("shared.cc")).toBe("first\n");
    expect(contents("branch.cc")).toBe("stock\n");
    expect(contents("other.cc")).toBe("local edit\n");
    expect(run(["git", "diff", "--cached", "--name-only"], checkout).out.trim()).toBe("other.cc");

    writeFileSync(series, branchSeries);
    tree.apply();
    expect(contents("shared.cc")).toBe("second\n");
    expect(contents("branch.cc")).toBe("branch\n");
  } finally {
    rmSync(tree.root, { recursive: true, force: true });
  }
});

test("reapplying an unchanged series leaves every file's mtime alone", () => {
  const tree = fixture(["shared.cc", "branch.cc"]);
  try {
    tree.writePatch("first.patch", "shared.cc", "stock", "first");
    tree.writePatch("second.patch", "shared.cc", "first", "second");
    tree.writePatch("branch.patch", "branch.cc", "stock", "branch");
    tree.createPatch("create.patch", "created.cc", "created");
    writeFileSync(tree.series, "first.patch\nsecond.patch\nbranch.patch\ncreate.patch\n");
    tree.apply();

    // Every file apply.ts writes: patched, created and jaal's own.
    const written = ["shared.cc", "branch.cc", "created.cc", "jaal/own.cc", "jaal/public/jaal_engine.h"];
    const built = new Date("2026-01-01T00:00:00Z");
    for (const path of written) utimesSync(join(tree.checkout, path), built, built);
    tree.apply();
    for (const path of written) expect([path, statSync(join(tree.checkout, path)).mtime]).toEqual([path, built]);

    // A changed patch still rewrites its file.
    tree.writePatch("branch.patch", "branch.cc", "stock", "branch v2");
    tree.apply();
    expect(tree.contents("branch.cc")).toBe("branch v2\n");
    expect(statSync(join(tree.checkout, "branch.cc")).mtime > built).toBe(true);
    expect(statSync(join(tree.checkout, "shared.cc")).mtime).toEqual(built);
  } finally {
    rmSync(tree.root, { recursive: true, force: true });
  }
});

test("a file a patch creates applies twice, checks ok and goes away with its patch", () => {
  const tree = fixture(["shared.cc"]);
  try {
    tree.writePatch("first.patch", "shared.cc", "stock", "first");
    tree.createPatch("create.patch", "created.cc", "created");
    writeFileSync(tree.series, "first.patch\ncreate.patch\n");
    tree.apply();
    tree.apply();
    expect(tree.contents("created.cc")).toBe("created\n");
    const check = tree.check();
    expect([check.exitCode, check.stderr.toString()]).toEqual([0, ""]);
    expect(check.stdout.toString()).toContain("ok: 2 patches");

    writeFileSync(tree.series, "first.patch\n");
    tree.apply();
    expect(existsSync(join(tree.checkout, "created.cc"))).toBe(false);
    expect(tree.check().exitCode).toBe(0);
  } finally {
    rmSync(tree.root, { recursive: true, force: true });
  }
});

test("a patch that fails leaves the tree as it was", () => {
  const tree = fixture(["shared.cc", "branch.cc"]);
  try {
    tree.writePatch("first.patch", "shared.cc", "stock", "first");
    tree.writePatch("broken.patch", "branch.cc", "not in the file", "broken");
    writeFileSync(tree.series, "first.patch\nbroken.patch\n");
    expect(() => tree.apply()).toThrow("broken.patch");
    expect(tree.contents("shared.cc")).toBe("stock\n");
    expect(tree.contents("branch.cc")).toBe("stock\n");
  } finally {
    rmSync(tree.root, { recursive: true, force: true });
  }
});

test("apply resets the index for more patched files than fit on a Windows command line", () => {
  const files = Array.from({ length: 400 }, (_, index) => `${"long-chromium-source-path-".repeat(4)}${index}.cc`);
  const tree = fixture(files);
  try {
    const diff = files.map((path) => `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -1 +1 @@\n-stock\n+patched\n`);
    writeFileSync(join(tree.checkout, "..", "engine", "patches", "many.patch"), diff.join(""));
    writeFileSync(tree.series, "many.patch\n");
    run(["git", "add", "."], tree.checkout);
    tree.apply();
    expect(files.every((path) => tree.contents(path) === "patched\n")).toBe(true);
    expect(run(["git", "diff", "--cached", "--name-only"], tree.checkout).out.trim()).toBe("");
  } finally {
    rmSync(tree.root, { recursive: true, force: true });
  }
});
