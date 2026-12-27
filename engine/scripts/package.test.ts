// `bun test ./engine/scripts`: the manifest package.ts writes into every
// engine archive.

import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { displayVersion, jaalVersion } from "./lib";
import { appName, archiveName, copyWindowsEngine, listFiles } from "./package";

test("the archive name follows docs/engine.md", () => {
  expect(archiveName("156.0.8078.88", "3", "windows", "x64")).toBe("jaal-engine-156.0.8078.88-3-windows-x64");
});

test("the app's name carries jaal's own version", () => {
  expect(appName("0.1.0-alpha.1", "windows", "x64")).toBe("jaal-0.1.0-alpha.1-windows-x64");
});

test("versions read as people say them", () => {
  expect(displayVersion("0.1.0-alpha.1")).toBe("0.1 Alpha 1");
  expect(displayVersion("0.2.1-beta.3")).toBe("0.2.1 Beta 3");
  expect(displayVersion("1.0.0")).toBe("1.0");
});

test("VERSION holds a version jaal can ship", () => {
  expect(jaalVersion()).toMatch(/^\d+\.\d+\.\d+(-(alpha|beta)\.\d+)?$/);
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

test("Windows packaging preserves VMP signatures when present", () => {
  const dir = mkdtempSync(join(tmpdir(), "jaal-package-vmp-"));
  try {
    const out = join(dir, "out");
    const stage = join(dir, "stage");
    mkdirSync(out);
    mkdirSync(stage);
    for (const name of ["chrome.exe", "chrome.dll", "chrome_elf.dll"]) {
      writeFileSync(join(out, name), name);
    }
    const unsigned = copyWindowsEngine(out, stage);
    expect(unsigned).not.toContain("chrome.exe.sig");
    expect(unsigned).not.toContain("chrome.dll.sig");
    for (const name of ["chrome.exe.sig", "chrome.dll.sig"]) {
      writeFileSync(join(out, name), name);
    }
    copyWindowsEngine(out, stage);
    expect(readFileSync(join(stage, "chrome.exe.sig"), "utf8")).toBe("chrome.exe.sig");
    expect(readFileSync(join(stage, "chrome.dll.sig"), "utf8")).toBe("chrome.dll.sig");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
