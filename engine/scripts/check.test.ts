import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { REPO, matchesPatchedFile, patchedFiles } from "./lib";

test("a binary icon patch requires byte equality", () => {
  const files = patchedFiles("jaal/app-icon-jaal.patch");
  expect(files).toEqual([{ path: "chrome/app/theme/chromium/win/chromium.ico", binary: true }]);
  const icon = readFileSync(join(REPO, "docs", "brand", "icon", "jaal.ico"));
  const changed = Buffer.from(icon);
  changed[14] = 217;
  expect(icon[14]).toBe(216);
  expect(matchesPatchedFile(icon, Buffer.from(icon), files[0].binary)).toBe(true);
  expect(matchesPatchedFile(icon, changed, files[0].binary)).toBe(false);
  expect(matchesPatchedFile(Buffer.from("a\n"), Buffer.from("a\r\n"), true)).toBe(false);
});

test("only valid text gets line ending normalization", () => {
  expect(matchesPatchedFile(Buffer.from("jaal\n"), Buffer.from("jaal\r\n"), false)).toBe(true);
  expect(matchesPatchedFile(Buffer.from("jaal\n"), Buffer.from("Jaal\r\n"), false)).toBe(false);
  expect(matchesPatchedFile(Buffer.from([216]), Buffer.from([217]), false)).toBe(false);
});
