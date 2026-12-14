import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { devProfile } from "./dev-install";
import { REPO } from "./lib";

test("Dev starts isolated, remembers sharing on upgrade and accepts an explicit switch back", () => {
  const root = join(REPO, "target", "profiles");
  mkdirSync(root, { recursive: true });
  const app = mkdtempSync(join(root, "dev-choice-"));
  try {
    expect(devProfile(app, [])).toBe("dev");
    const choice = devProfile(app, ["--profile", "jaal"]);
    expect(choice).toBe("jaal");
    const marker = join(app, "dev-profile.txt");
    writeFileSync(marker, choice + "\n");
    expect(devProfile(app, [])).toBe("jaal");
    expect(devProfile(app, ["--profile", "dev"])).toBe("dev");
    writeFileSync(marker, "../other");
    expect(devProfile(app, [])).toBe("dev");
    for (const args of [["--profile"], ["--profile", "other"], ["--profile", "jaal", "extra"]]) {
      expect(() => devProfile(app, args)).toThrow("dev-install.ts");
    }
  } finally {
    rmSync(app, { recursive: true, force: true });
  }
});
