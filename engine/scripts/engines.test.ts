import { expect, test } from "bun:test";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ENGINE } from "./lib";

const root = mkdtempSync(join(tmpdir(), "jaal-engines-"));
process.env.JAAL_ENGINES = join(root, "engines");
const { buildInfo, engineKey, findEngine, linkEngine, saveEngine } = await import("./engines");

test("the key follows the engine's sources, not its scripts or line endings", () => {
  const engine = join(root, "engine");
  try {
    for (const part of ["src", "public", "patches", "args", "chromium.lock"]) cpSync(join(ENGINE, part), join(engine, part), { recursive: true });
    mkdirSync(join(engine, "scripts"));
    const key = engineKey("windows-x64-dev", engine);
    expect(key).toMatch(/^[0-9a-f]{16}$/);
    writeFileSync(join(engine, "scripts", "new.ts"), "// not an engine input\n");
    expect(engineKey("windows-x64-dev", engine)).toBe(key);
    const header = join(engine, "public", "jaal_engine.h");
    writeFileSync(header, readFileSync(header, "utf8").replaceAll("\n", "\r\n"));
    expect(engineKey("windows-x64-dev", engine)).toBe(key);
    writeFileSync(header, `${readFileSync(header, "utf8")}// 1.99\n`);
    expect(engineKey("windows-x64-dev", engine)).not.toBe(key);
  } finally {
    rmSync(engine, { recursive: true, force: true });
  }
});

test("a saved engine is a copy that later builds can't change, and mirrors link it", () => {
  const out = join(root, "out");
  mkdirSync(join(out, "locales"), { recursive: true });
  writeFileSync(join(out, "chrome.exe"), "exe v1");
  writeFileSync(join(out, "resources.pak"), "pak v1");
  writeFileSync(join(out, "locales", "en-US.pak"), "en");
  writeFileSync(join(out, "mksnapshot.exe"), "build tool");
  writeFileSync(join(out, "chrome.old-1.dll"), "backup");
  writeFileSync(join(out, ".siso_deps"), "deps");
  writeFileSync(join(out, "First Run"), "sentinel");
  writeFileSync(join(out, "chrome.dll.pdb"), "symbols");

  const saved = saveEngine(out, "windows-x64-dev", { key: "00000000000000aa", branch: "main", commit: "abc" });
  expect(findEngine("00000000000000aa")).toBe(saved);
  expect(buildInfo(saved)?.branch).toBe("main");
  for (const skipped of ["mksnapshot.exe", "chrome.old-1.dll", ".siso_deps", "chrome.dll.pdb"]) expect(existsSync(join(saved, skipped))).toBe(false);
  // Without it the browser runs its first-run flow.
  expect(readFileSync(join(saved, "First Run"), "utf8")).toBe("sentinel");

  // The build rewrites these in place.
  writeFileSync(join(out, "resources.pak"), "pak v2");
  expect(readFileSync(join(saved, "resources.pak"), "utf8")).toBe("pak v1");

  if (process.platform === "win32") {
    // The sandbox needs it, or the browser dies at startup.
    const acl = Bun.spawnSync(["icacls", join(saved, "chrome.exe")], { stdout: "pipe" }).stdout.toString();
    expect(acl).toContain("ALL RESTRICTED APPLICATION PACKAGES:(I)(RX)");
  }

  const mirror = join(root, "mirror");
  expect(linkEngine(saved, mirror, new Set(["jaal_ui.dll"]))).toBe(5);
  expect(statSync(join(mirror, "chrome.exe")).ino).toBe(statSync(join(saved, "chrome.exe")).ino);
  expect(readFileSync(join(mirror, "locales", "en-US.pak"), "utf8")).toBe("en");
});

process.on("exit", () => rmSync(root, { recursive: true, force: true }));
