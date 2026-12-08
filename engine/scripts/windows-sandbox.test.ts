import { expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

test.skipIf(process.platform !== "win32")("a browser check names the missing sandbox grants before launching Chromium", () => {
  const engine = mkdtempSync(join(tmpdir(), "jaal-unprepared-engine-"));
  try {
    writeFileSync(join(engine, "chrome.exe"), "");
    writeFileSync(join(engine, "jaal_ui.dll"), "");
    for (const args of [["check-library.ts"], ["checks.ts", "--only", "library"]]) {
      const check = Bun.spawnSync([process.execPath, `engine/scripts/${args[0]}`, ...args.slice(1)], {
        env: { ...process.env, JAAL_ENGINE_OUT: engine, JAAL_HEAVY_SLOT: "test" },
        stdout: "pipe",
        stderr: "pipe",
      });
      expect(check.exitCode).toBe(1);
      expect(check.stderr.toString().trim()).toBe(
        `Chromium sandbox permissions are missing in ${engine}. Run bun engine/scripts/windows-sandbox.ts "${engine}". For hard links, repair the source folder and mirror again.`,
      );
    }
    const repair = Bun.spawnSync([process.execPath, "engine/scripts/windows-sandbox.ts", engine]);
    expect(repair.stderr.toString()).toBe("");
    expect(repair.exitCode).toBe(0);
  } finally {
    rmSync(engine, { recursive: true, force: true });
  }
});
