import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ENGINE, engineBuildSettings } from "./lib";

test("Apple Silicon development and release builds use separate arm64 recipes and outputs", () => {
  for (const release of [false, true]) {
    const { argsName, outName } = engineBuildSettings("darwin", release);
    expect(outName).toBe(release ? "macos-arm64-release" : "macos-arm64-dev");
    const gn = readFileSync(join(ENGINE, "args", argsName + ".gn"), "utf8");
    expect(gn).toContain('target_cpu = "arm64"');
    expect(gn).toContain(release ? "chrome_pgo_phase = 2" : "chrome_pgo_phase = 0");
  }
});

test("Windows mirrors and explicit workflow build paths stay unchanged", () => {
  expect(engineBuildSettings("win32", false)).toEqual({ argsName: "windows-x64-dev", outName: "Release" });
  expect(engineBuildSettings("win32", true)).toEqual({ argsName: "windows-x64-release", outName: "Daily" });
  expect(engineBuildSettings("darwin", false, "macos-arm64-official", "custom"))
    .toEqual({ argsName: "macos-arm64-official", outName: "custom" });
});
