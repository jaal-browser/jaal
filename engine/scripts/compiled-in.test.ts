import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { compiledInProblem, cppTokens, engineChanges } from "./compiled-in";
import { run } from "./lib";

test("C++ tokens ignore comments and whitespace but keep literals", () => {
  const before = 'int a = 1; // old note\nconst char* u = "https://x"; /* block */ char q = \'"\';\n';
  const after = 'int a = 1;\n// a new, longer note\n// over two lines\nconst char* u = "https://x";  char q = \'"\';\n';
  expect(cppTokens(after)).toBe(cppTokens(before));
  expect(cppTokens('const char* u = "https://y";')).not.toBe(cppTokens('const char* u = "https://x";'));
  expect(cppTokens("int a = 1;")).not.toBe(cppTokens("int a = 2;"));
  expect(cppTokens('auto s = R"(// kept)";')).toBe('auto s = R"(// kept)";');
  expect(cppTokens("int n = 1'000; // x")).toBe("int n = 1'000;");
});

test("C++ tokens keep what the preprocessor and prefixed literals see", () => {
  expect(cppTokens("#define A 1\nint b;")).not.toBe(cppTokens("#define A 1 int b;"));
  expect(cppTokens("// path out\\\nint x = 1;\n")).toBe("");
  expect(cppTokens("// path out\nint x = 1;\n")).toBe("int x = 1;");
  expect(cppTokens('auto s = LR"(\nfoo // bar\n)";')).not.toBe(cppTokens('auto s = LR"(\nfoo // baz\n)";'));
  expect(cppTokens("char c = u8'/'; // x")).toBe("char c = u8'/';");
});

test("engine changes skip non-compile scripts and comment-only C++ edits", () => {
  const repo = mkdtempSync(join(tmpdir(), "jaal-compiled-in-"));
  const git = (...args: string[]) => run(["git", "-c", "user.name=t", "-c", "user.email=t@t", ...args], repo).out.trim();
  const write = (path: string, text: string) => {
    mkdirSync(dirname(join(repo, path)), { recursive: true });
    writeFileSync(join(repo, path), text);
  };
  const commit = () => { git("add", "-A"); git("commit", "-qm", "c"); return git("rev-parse", "HEAD"); };
  try {
    git("init", "-q");
    write("engine/src/jaal/engine.cc", "// why\nint a = 1;\n");
    write("engine/patches/jaal/0001.patch", "a\n");
    write("engine/scripts/check-sidebar.ts", "1\n");
    write("engine/scripts/compile-check.ts", "1\n");
    const base = commit();
    write("engine/src/jaal/engine.cc", "// shorter why,\n// reworded\nint a = 1;\n");
    write("engine/scripts/check-sidebar.ts", "2\n");
    write("crates/x.rs", "fn main() {}\n");
    const comments = commit();
    expect(engineChanges(base, comments, repo)).toEqual([]);

    write("engine/src/jaal/engine.cc", "int a = 2;\n");
    write("engine/patches/jaal/0001.patch", "b\n");
    write("engine/src/jaal/new.h", "#pragma once\n");
    write("engine/scripts/compile-check.ts", "2\n");
    const code = commit();
    expect(engineChanges(base, code, repo).sort()).toEqual([
      "engine/patches/jaal/0001.patch", "engine/scripts/compile-check.ts", "engine/src/jaal/engine.cc", "engine/src/jaal/new.h",
    ]);
  } finally {
    rmSync(repo, { recursive: true, force: true });
  }
});

test("a run stands in for the compile check only when it compiled the same args", () => {
  const steps = (conclusion: string) => [
    { name: "Compile jaal sources and standalone headers", conclusion: "success" },
    { name: "Build the engine", conclusion },
    { name: "Check the optimized browser", conclusion: "failure" },
  ];
  const view = {
    headSha: "a".repeat(40), workflowName: "Engine (Windows)", args: "windows-x64-release",
    jobs: [{ name: "build", steps: steps("success") }],
  };
  const head = "b".repeat(40);
  const release = "windows-x64-release";
  const none = () => [];
  expect(compiledInProblem(view, head, release, none)).toBeUndefined();
  expect(compiledInProblem(view, head, release, () => ["engine/src/jaal/engine.cc"]))
    .toBe("Compile inputs changed since aaaaaaaaaaaa: engine/src/jaal/engine.cc.");
  expect(compiledInProblem(view, head, "windows-x64-official", none))
    .toBe("The run built windows-x64-release, not windows-x64-official.");
  expect(compiledInProblem({ ...view, args: "" }, head, release, none))
    .toBe("The run built unknown args, not windows-x64-release.");
  expect(compiledInProblem({ ...view, jobs: [{ name: "build", steps: steps("cancelled") }] }, head, release, none))
    .toBe("The run did not pass: Build the engine.");
  expect(compiledInProblem({ ...view, jobs: [] }, head, release, none))
    .toBe("The run did not pass: Compile jaal sources and standalone headers, Build the engine.");
  expect(compiledInProblem({ ...view, workflowName: "CI" }, head, release, none))
    .toBe("Run CI is not the Windows engine workflow.");
});
