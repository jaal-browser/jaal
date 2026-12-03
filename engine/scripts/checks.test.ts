// `bun test ./engine/scripts`: rules every check-*.ts script follows.

import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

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
