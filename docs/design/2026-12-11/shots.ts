// Renders each state of thread.html to shots/ at 1366x768, light and dark,
// with Playwright's chrome-headless-shell, which never opens a window.
// Run: bun docs/design/2026-12-11/shots.ts [state]
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync } from "node:fs";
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
const page = pathToFileURL(resolve(here, "thread.html")).href;
const states = ["new", "run", "typing", "mention", "slash", "picker", "queued"];
const only = process.argv[2];
mkdirSync(join(here, "shots"), { recursive: true });
for (const state of states) {
  if (only && state !== only) continue;
  for (const theme of ["light", "dark"]) {
    const out = join(here, "shots", `thread-${state}-${theme}.png`);
    const r = spawnSync(shell, [
      "--hide-scrollbars", "--force-device-scale-factor=1", "--allow-file-access-from-files",
      "--virtual-time-budget=3000", "--window-size=1366,768", `--screenshot=${out}`, `${page}?state=${state}&theme=${theme}`,
    ], { stdio: "pipe" });
    if (r.status !== 0) throw new Error(`${state} ${theme}: ${r.stderr}`);
    console.log(out);
  }
}
