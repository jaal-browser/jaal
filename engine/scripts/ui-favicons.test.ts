import { expect, test } from "bun:test";
import { join } from "node:path";
import { REPO } from "./lib";

test("jaal UI does not recreate letter icon fallbacks", async () => {
  const root = join(REPO, "crates", "jaal-ui", "src");
  const letterIcons = /\b(?:favicon_sized|browser_icon_or_initial|initial_avatar|engine_color)\b|\.child\(letter\)|\.wrapping_mul\(31\)\.wrapping_add\(/;
  for await (const file of new Bun.Glob("**/*.rs").scan(root)) {
    expect(await Bun.file(join(root, file)).text(), file).not.toMatch(letterIcons);
  }
});
