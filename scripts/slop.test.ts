import { expect, test } from "bun:test";
import { checkAllowlist, countExceptions, deadRust, MAX_LINES, scanText, shrink, unusedExports } from "./slop";

const rules = (path: string, text: string) => scanText(path, text).map(({ line, rule }) => `${line} ${rule.split(":")[0]}`);

test("flags leftover markers, commented-out code and narrating comments", () => {
  const source = [
    "fn open() {",
    "    // TODO: handle the error",
    "    // let tab = engine.open(url);",
    "    // engine.close(tab);",
    "    // Now we open the tab.",
    "    /// This function opens a tab.",
    "    // Chrome sends the event twice on Windows, so the second one is dropped.",
    "}",
  ].join("\n");
  expect(rules("crates/x/src/lib.rs", source)).toEqual([
    "2 leftover marker",
    "3 commented-out code",
    "4 commented-out code",
    "5 narrating comment",
    "6 narrating comment",
  ]);
});

test("flags type escapes only in TypeScript", () => {
  const source = [
    "const a = JSON.parse(text) as any;",
    "function b(value: any) {}",
    "const c: Promise<any> = d;",
    "// @ts-ignore",
    "const e: Company = f;",
  ].join("\n");
  expect(rules("engine/scripts/x.ts", source)).toEqual(["1 type escape", "2 type escape", "3 type escape", "4 type escape"]);
  expect(rules("crates/x/src/lib.rs", "let any = 1; // as any")).toEqual([]);
  expect(rules("engine/scripts/x.ts", 'record("onboarding: any browser (any kind)", ok); // first match (any kind)')).toEqual([]);
});

test("markers count only in comments", () => {
  expect(rules("engine/scripts/x.ts", 'const url = "https://example.com/HACK"; // fetch it')).toEqual([]);
  expect(rules("engine/src/x.cc", "int x = 1;  // FIXME: overflow")).toEqual(["1 leftover marker"]);
});

test("a slop-ok exception needs a reason and is counted", () => {
  const text = "type Frame = Record<string, any>; // slop-ok: untyped wire data\nconst g = h as any; // slop-ok: because";
  expect(rules("ai/x.ts", text)).toEqual(["2 type escape"]);
  expect(countExceptions([text])).toBe(1);
});

test("files over the cap fail unless allowlisted, and the allowlist only shrinks", () => {
  const big = MAX_LINES + 100;
  expect(checkAllowlist({ "a.rs": MAX_LINES, "b.rs": big }, 0, { files: {}, exceptions: 0 }).map((f) => f.rule)).toEqual([
    `file over ${MAX_LINES} lines: split it or cut it`,
  ]);
  expect(checkAllowlist({ "b.rs": big }, 0, { files: { "b.rs": big }, exceptions: 0 })).toEqual([]);
  expect(checkAllowlist({ "b.rs": big + 1 }, 0, { files: { "b.rs": big }, exceptions: 0 }).map((f) => f.rule)).toEqual([
    `file over ${big} lines: split it or cut it`,
  ]);
  expect(checkAllowlist({ "b.rs": big - 1, "c.rs": 10 }, 2, { files: { "b.rs": big, "c.rs": big }, exceptions: 1 }).map((f) => f.rule)).toEqual([
    `lower b.rs to ${big - 1} (bun scripts/slop.ts --shrink)`,
    "remove c.rs, it fits now",
    "2 slop-ok exceptions, 1 allowed: fix the code instead",
  ]);
  expect(shrink({ "b.rs": big - 1, "c.rs": 10 }, 0, { files: { "b.rs": big, "c.rs": big }, exceptions: 1 })).toEqual({
    files: { "b.rs": big - 1 },
    exceptions: 0,
  });
});

test("flags exports no other file uses", () => {
  const files = {
    "engine/scripts/lib.ts": [
      "export function used() {}",
      "export function unused() {}",
      "export type Shape = { a: number };",
      "export function make(): Shape { return { a: 1 }; }",
      "export type Orphan = string;",
    ].join("\n"),
    "engine/scripts/check-x.ts": 'import { used, make } from "./lib";',
  };
  expect(unusedExports(files, "").map((f) => f.text)).toEqual(["unused", "Orphan"]);
  expect(unusedExports(files, "lib.unused()").map((f) => f.text)).toEqual(["Orphan"]);
});

test("flags public Rust functions and constants only tests use", () => {
  const files = {
    "crates/a/src/lib.rs": [
      "pub fn used() {}",
      "pub fn only_tested() {}",
      "pub const LIMIT: u32 = 3;",
      '#[unsafe(no_mangle)] pub extern "C" fn jaal_entry() {}',
      "#[cfg(test)]",
      "mod tests {",
      "    fn t() { only_tested(); }",
      "}",
    ].join("\n"),
    "crates/a/src/tests.rs": "fn t() { super::LIMIT; }",
    "crates/a/tests/design.rs": "pub fn scan() { a::only_tested(); }",
    "crates/c/src/lib.rs": [
      "pub fn helper() {}",
      "#[cfg(test)]",
      "mod tests {",
      "    fn t() { if true { helper(); } }",
      "}",
      "pub fn caller() { helper(); }",
    ].join("\n"),
    "crates/b/src/lib.rs": "fn run() { a::used(); c::caller(); }",
  };
  expect(deadRust(files).map((f) => f.text)).toEqual(["only_tested", "LIMIT"]);
});
