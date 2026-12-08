// Renders every state of ../a4c-live-view.html to shots/, light and dark, at
// 1366 and 1920. Uses Playwright's chrome-headless-shell, which never opens a
// window or takes focus. Run: bun docs/design/2026-12-08/a4c-live-view/shots.ts
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = join(homedir(), "AppData/Local/ms-playwright");
const shell = readdirSync(root)
  .filter((d) => d.startsWith("chromium_headless_shell-"))
  .sort()
  .map((d) => join(root, d, "chrome-headless-shell-win64/chrome-headless-shell.exe"))
  .findLast(existsSync);
if (!shell) throw new Error("chrome-headless-shell not found; run `bunx playwright install chromium-headless-shell`");

const here = import.meta.dir;
const page = pathToFileURL(resolve(here, "../a4c-live-view.html")).href;
const states = ["working", "approval", "paused", "giveback", "finished", "failed", "background"];
for (const w of [1366, 1920]) {
  const h = w === 1920 ? 1080 : 768;
  for (const theme of ["light", "dark"]) {
    for (const state of states) {
      const out = join(here, "shots", `${state}-${theme}-${w}.png`);
      const url = `${page}?state=${state}&theme=${theme}&w=${w}&shot`;
      const r = spawnSync(shell, [
        "--hide-scrollbars", "--force-device-scale-factor=1", "--allow-file-access-from-files",
        "--virtual-time-budget=2000", `--window-size=${w},${h}`, `--screenshot=${out}`, url,
      ], { stdio: "pipe" });
      if (r.status !== 0) throw new Error(`${state} ${theme} ${w}: ${r.stderr}`);
      console.log(out);
    }
  }
}
