// `bun test ./engine/scripts`: the manifest package.ts writes into every
// engine archive.

import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { archiveName, listFiles } from "./package";

test("the archive name follows docs/engine.md", () => {
  expect(archiveName("156.0.8078.88", "3", "windows", "x64")).toBe("jaal-engine-156.0.8078.88-3-windows-x64");
});

test("every file is listed once, sorted, with forward slashes and its SHA-256", () => {
  const dir = mkdtempSync(join(tmpdir(), "jaal-package-test-"));
  try {
    mkdirSync(join(dir, "locales"));
    writeFileSync(join(dir, "locales", "en-US.pak"), "hello\n");
    writeFileSync(join(dir, "chrome.exe"), "");
    expect(listFiles(dir)).toEqual([
      { path: "chrome.exe", size: 0, sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855" },
      { path: "locales/en-US.pak", size: 6, sha256: "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03" },
    ]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
