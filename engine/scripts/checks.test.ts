// `bun test ./engine/scripts`: rules every check-*.ts script follows.

import { expect, test } from "bun:test";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { devToolsFlag, devToolsPort, refuseScreenCommand } from "./accept";
import { machineJobs, suites } from "./checks";

const checks = readdirSync(import.meta.dir).filter((name) => /^check-.+\.ts$/.test(name));

test("every browser check parses before it is scheduled", () => {
  const transpiler = new Bun.Transpiler({ loader: "ts" });
  const invalid = checks.filter((name) => {
    try {
      transpiler.transformSync(readFileSync(join(import.meta.dir, name), "utf8"));
      return false;
    } catch {
      return true;
    }
  });
  expect(invalid).toEqual([]);
});

// The checks run on the laptop while it is in use. A browser they start in
// front of everything covered the user's work and caught their typing.
test("every check that starts the browser starts it in the background", () => {
  const starting = checks.filter((name) => /Bun\.spawn\(\s*\[\s*EXE/.test(readFileSync(join(import.meta.dir, name), "utf8")));
  expect(starting.length).toBeGreaterThan(0);
  const inFront = starting.filter((name) => !readFileSync(join(import.meta.dir, name), "utf8").includes("...inBackground("));
  expect(inFront).toEqual([]);
  // And proves it: each records whether the browser ever had the
  // foreground window.
  const unwatched = starting.filter((name) => !readFileSync(join(import.meta.dir, name), "utf8").includes("watchForeground("));
  expect(unwatched).toEqual([]);
});

// A UI log left from the last run answers every wait at once, before this
// run's browser has done anything: a check that reads one clears it first.
test("every check that reads the UI's log clears it before starting", () => {
  const stale = checks.filter((name) => {
    const text = readFileSync(join(import.meta.dir, name), "utf8");
    return text.includes("JAAL_UI_LOG") && !text.includes("rmSync(log");
  });
  expect(stale).toEqual([]);
});

// On a runner every check shares one desktop, so one that clicked, typed or
// read the screen would steer or read another check's browser.
test("a browser check may not act on the whole screen", () => {
  for (const command of ["click", "key", "type", "front", "pixel", "row", "span", "shot", "foreground"]) {
    expect(() => refuseScreenCommand("check-x.ts", command)).toThrow(`check-x.ts used win-input ${command}, which acts on the whole screen.`);
  }
  for (const command of ["postclick", "postkey", "postchars", "print", "client", "close", "hittest"]) {
    expect(() => refuseScreenCommand("check-x.ts", command)).not.toThrow();
  }
});

test("the laptop keeps to its shared slots and a runner sizes the suite to its cores and memory", () => {
  const gib = 1024 ** 3;
  expect(machineJobs(false, 16, 16 * gib)).toBe(3);
  expect(machineJobs(false, 8, 16 * gib)).toBe(2);
  expect(machineJobs(false, 4, 16 * gib)).toBe(1);
  // GitHub's windows-2025: 4 cores, 16 GiB.
  expect(machineJobs(true, 4, 16 * gib)).toBe(2);
  expect(machineJobs(true, 8, 32 * gib)).toBe(4);
  expect(machineJobs(true, 32, 128 * gib)).toBe(8);
  expect(machineJobs(true, 32, 6 * gib)).toBe(4);
  expect(machineJobs(true, 2, gib)).toBe(1);
});

test("the release suite names real checks", () => {
  const names = checks.map((name) => name.slice("check-".length, -".ts".length));
  expect(suites.release.filter((name) => !names.includes(name))).toEqual([]);
  expect(suites.release).not.toContain("daily");
});

test("a browser restart waits for its own DevTools port", () => {
  const profile = mkdtempSync(join(tmpdir(), "jaal-devtools-"));
  const file = join(profile, "DevToolsActivePort");
  try {
    writeFileSync(file, "50123\r\n/devtools/browser/first\r\n");
    expect(devToolsPort(profile)).toBe(50123);
    expect(devToolsFlag(profile)).toBe("--remote-debugging-port=0");
    expect(devToolsPort(profile)).toBeUndefined();
    writeFileSync(file, "50124\n/devtools/browser/second\n");
    expect(devToolsPort(profile)).toBe(50124);
  } finally {
    rmSync(profile, { recursive: true, force: true });
  }
});

test.skipIf(process.platform !== "win32")("a locked DevTools port file is not ready", async () => {
  const profile = mkdtempSync(join(tmpdir(), "jaal-devtools-lock-"));
  const file = join(profile, "DevToolsActivePort");
  writeFileSync(file, "50123\r\n/devtools/browser/test\r\n");
  const lock = Bun.spawn([
    "powershell", "-NoProfile", "-NonInteractive", "-Command",
    `$ErrorActionPreference = 'Stop'
     $file = [IO.File]::Open($env:JAAL_TEST_PORT_FILE, 'Open', 'ReadWrite', 'None')
     try {
       [Console]::Out.Write('locked')
       [Console]::Out.Flush()
       [void][Console]::ReadLine()
     } finally { $file.Dispose() }`,
  ], { env: { ...process.env, JAAL_TEST_PORT_FILE: file }, stdin: "pipe", stdout: "pipe", stderr: "inherit" });
  const reader = lock.stdout.getReader();
  try {
    const { value } = await reader.read();
    expect(new TextDecoder().decode(value)).toBe("locked");
    expect(devToolsPort(profile)).toBeUndefined();
    lock.stdin.end();
    expect(await lock.exited).toBe(0);
    expect(devToolsPort(profile)).toBe(50123);
  } finally {
    reader.releaseLock();
    if (lock.exitCode === null) lock.kill();
    await lock.exited;
    rmSync(profile, { recursive: true, force: true });
  }
}, 15_000);
