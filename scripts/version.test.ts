import { expect, test } from "bun:test";
import { nextVersion, versionOrder } from "./version";

test("the next version follows the current stage", () => {
  expect(nextVersion("0.1.0-alpha.3")).toBe("0.1.0-alpha.4");
  expect(nextVersion("0.1.0-beta.9")).toBe("0.1.0-beta.10");
  expect(nextVersion("0.1.0")).toBe("0.1.1");
});

test("a named stage moves the version along it", () => {
  expect(nextVersion("0.1.0-alpha.3", "alpha")).toBe("0.1.0-alpha.4");
  expect(nextVersion("0.1.0-alpha.3", "beta")).toBe("0.1.0-beta.1");
  expect(nextVersion("0.1.0-beta.2", "beta")).toBe("0.1.0-beta.3");
  expect(nextVersion("0.1.0-beta.2", "stable")).toBe("0.1.0");
  expect(nextVersion("0.1.0", "alpha")).toBe("0.2.0-alpha.1");
  expect(nextVersion("0.1.0", "beta")).toBe("0.2.0-beta.1");
  expect(nextVersion("0.1.0", "stable")).toBe("0.1.1");
  expect(nextVersion("0.1.0-alpha.3", "0.2.0-alpha.1")).toBe("0.2.0-alpha.1");
});

test("a bump that goes backwards or names no version is refused", () => {
  expect(() => nextVersion("0.1.0-beta.2", "alpha")).toThrow("0.1.0-beta.2 is past alpha. Name the version to go back.");
  expect(() => nextVersion("0.1.0-alpha.3", "0.1.0-alpha.3")).toThrow("VERSION is already 0.1.0-alpha.3.");
  expect(() => nextVersion("0.1.0-alpha.3", "next")).toThrow(
    'Name alpha, beta, stable or a version such as 0.2.0-alpha.1, not "next".',
  );
});

test("versions order by number, then alpha before beta before stable", () => {
  const sorted = ["0.1.1-alpha.1", "0.1.0", "0.1.0-alpha.10", "0.1.0-beta.1", "0.1.0-alpha.9", "0.2.0"].sort(versionOrder);
  expect(sorted).toEqual(["0.1.0-alpha.9", "0.1.0-alpha.10", "0.1.0-beta.1", "0.1.0", "0.1.1-alpha.1", "0.2.0"]);
  expect(versionOrder("0.1.0-alpha.4", "0.1.0-alpha.4")).toBe(0);
  expect(() => versionOrder("private-alpha-1", "0.1.0")).toThrow();
});
