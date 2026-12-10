import { expect, test } from "bun:test";
import { parseCheckTable } from "./pr-checks";

test("reads each check's result from the table checks.ts prints", () => {
  const output = [
    "Running 3 checks with up to 3 jobs (8 cores, 32 GiB). Logs: D:\\a\\jaal\\target\\profiles\\check-runs\\run-abc",
    "sidebar attempt 1: pass (21.4s)",
    "favicons attempt 1: exit 1 (30.2s)",
    "library attempt 1: exit 1 (12.0s)",
    "favicons attempt 2: pass (18.9s)",
    "library attempt 2: timeout (180.0s)",
    "",
    "Check     Result  First attempt     Retry",
    "sidebar   PASS    21.4s (pass)      ",
    "favicons  FLAKY   30.2s (exit 1)    18.9s (pass)",
    "library   FAIL    12.0s (exit 1)    180.0s (timeout)",
    "",
    "1 passed, 1 flaky, 1 failed in 230.1s",
  ].join("\r\n");
  expect(parseCheckTable(output)).toEqual([
    { name: "sidebar", result: "PASS" },
    { name: "favicons", result: "FLAKY" },
    { name: "library", result: "FAIL" },
  ]);
});
