import { expect, test } from "bun:test";
import { lock } from "../engine/scripts/lib";
import { macChecks } from "./mac-doctor";

const src = "/work/chromium/src";
const mac = {
  platform: "darwin" as const, arch: "arm64" as const,
  output: (...cmd: string[]) => {
    if (cmd[0] === "rustc") return "rustc\nhost: aarch64-apple-darwin\nrelease: stable";
    if (cmd[0] === "git") return lock().commit;
    if (cmd.includes("--show-sdk-version")) return "26.5";
    return "ok";
  },
  freeGiB: () => 120,
  exists: (_path: string) => false,
  gclient: () => "/tools/gclient",
};

test("a Windows or translated Bun process stops before invoking Apple tools", () => {
  const output = () => { throw new Error("unexpected probe"); };
  expect(macChecks(src, { ...mac, output, platform: "win32" }).join()).toContain("win32");
  expect(macChecks(src, { ...mac, output, arch: "x64" }).join()).toContain("x64");
});

test("the mock needs native Rust, Cargo and a Mac SDK, independent of Chromium", () => {
  const output = (...cmd: string[]) => cmd[0] === "xcrun" ? "26.4" : mac.output(...cmd);
  const ui = { ...mac, output, gclient: () => null, freeGiB: () => 40 };
  expect(macChecks(undefined, ui)).toEqual([]);
  expect(macChecks(src, ui)).toHaveLength(3);
  expect(macChecks(undefined, { ...mac, output: () => undefined })).toHaveLength(3);
});

test("engine preparation checks Metal and a dedicated checkout before sync", () => {
  expect(macChecks(src, mac)).toEqual([]);
  const output = (...cmd: string[]) => cmd.includes("metal") ? undefined : mac.output(...cmd);
  expect(macChecks(src, { ...mac, output }).join()).toContain("Metal");
  expect(macChecks("/work/other", mac).join()).toContain("/src");
  for (const path of [src, "/work/chromium/.gclient"]) {
    expect(macChecks(src, { ...mac, exists: p => p === path }).join()).toContain("fresh directory");
  }
});

test("an existing checkout must match the lock and needs no second checkout budget", () => {
  const existing = { ...mac, exists: (p: string) => p === src + "/.git", freeGiB: () => 20 };
  expect(macChecks(src, existing)).toEqual([]);
  const output = (...cmd: string[]) => cmd[0] === "git" ? "another-commit" : mac.output(...cmd);
  expect(macChecks(src, { ...existing, output }).join()).toContain(lock().commit);
});
