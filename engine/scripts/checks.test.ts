// `bun test ./engine/scripts`: rules every check-*.ts script follows.

import { expect, test } from "bun:test";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { devToolsFlag, devToolsPort } from "./accept";

const checks = readdirSync(import.meta.dir).filter((name) => /^check-.+\.ts$/.test(name));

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
