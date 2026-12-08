import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { checkVendored, splitPatch } from "./helium";

const commits = { helium: "a".repeat(40), "helium-windows": "b".repeat(40), "helium-macos": "c".repeat(40) };

// An engine folder with two taken patches, one skipped and one rewritten,
// vendored and listed in the series as refresh would leave them.
function fixture() {
  const engine = mkdtempSync(join(tmpdir(), "jaal-helium-test-"));
  const helium = join(engine, "patches", "helium");
  const write = (path: string, text: string) => {
    mkdirSync(dirname(join(engine, path)), { recursive: true });
    writeFileSync(join(engine, path), text);
  };
  write("patches/helium/decisions.tsv", [
    "repo\tpatch\tdecision\treason\tdrop",
    "helium\tcore/first.patch\ttake\tfirst\t",
    "helium\tcore/skipped.patch\tskip\tno use\t",
    "helium\tcore/ublock.patch\trewrite\tRewritten as jaal/ublock-component.patch\t",
    "helium-windows\twin/second.patch\tadapt\tsecond\tdrop/me.cc",
  ].join("\n") + "\n");
  write("patches/helium/patches/helium/core/first.patch", "diff\n");
  write("patches/helium/patches/helium-windows/win/second.patch", "diff\n");
  write("patches/helium/helium.lock", Object.entries(commits).map(([repo, commit]) => `${repo}.commit = "${commit}"`).join("\n") + "\n");
  write("patches/helium/NOTICE", Object.values(commits).join("\n") + "\n");
  write("patches/jaal/ublock-component.patch", "diff\n");
  const series = (entries: string[]) => write("patches/series", [
    "# helium:begin", ...entries, "# helium:end", "jaal/ublock-component.patch", "",
  ].join("\n"));
  series(["helium/patches/helium/core/first.patch", "helium/patches/helium-windows/win/second.patch"]);
  return { engine, helium, series, cleanup: () => rmSync(engine, { recursive: true, force: true }) };
}

test("check passes when the vendored patches, series and NOTICE agree", () => {
  const { engine, cleanup } = fixture();
  try {
    expect(checkVendored(engine)).toEqual([]);
  } finally {
    cleanup();
  }
});

test("check fails when a taken patch has no vendored file", () => {
  const { engine, helium, cleanup } = fixture();
  try {
    unlinkSync(join(helium, "patches", "helium", "core", "first.patch"));
    expect(checkVendored(engine)).toEqual([
      "helium/core/first.patch is take or adapt but has no file under patches/helium/patches",
    ]);
  } finally {
    cleanup();
  }
});

test("check fails on a vendored file with no take or adapt row", () => {
  const { engine, helium, cleanup } = fixture();
  try {
    writeFileSync(join(helium, "patches", "helium", "core", "skipped.patch"), "diff\n");
    expect(checkVendored(engine)).toEqual([
      "patches/helium/patches/helium/core/skipped.patch has no take or adapt row",
    ]);
  } finally {
    cleanup();
  }
});

test("check fails when the series block is out of decisions.tsv's order", () => {
  const { engine, series, cleanup } = fixture();
  try {
    series(["helium/patches/helium-windows/win/second.patch", "helium/patches/helium/core/first.patch"]);
    expect(checkVendored(engine)).toEqual([
      "the series block differs from decisions.tsv's take and adapt rows in order; run helium.ts refresh",
    ]);
  } finally {
    cleanup();
  }
});

test("check fails when NOTICE doesn't name a locked commit", () => {
  const { engine, helium, cleanup } = fixture();
  try {
    writeFileSync(join(helium, "NOTICE"), `${commits.helium}\n${commits["helium-windows"]}\n`);
    expect(checkVendored(engine)).toEqual([`NOTICE doesn't name helium-macos at ${commits["helium-macos"]}`]);
  } finally {
    cleanup();
  }
});

test("splitPatch ends a hunk by its line counts, not at a removed line that looks like a header", () => {
  const patch = [
    "Preamble text",
    "--- a/one.sql",
    "+++ b/one.sql",
    "@@ -1 +1 @@",
    "--- a comment",
    "+++ kept",
    "--- a/two.cc",
    "+++ b/two.cc",
    "@@ -1 +1 @@",
    "-old",
    "+new",
    "",
  ].join("\n");
  expect(splitPatch(patch).map((section) => section.path)).toEqual(["one.sql", "two.cc"]);
});
