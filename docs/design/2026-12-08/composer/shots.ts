// Renders each state of ../composer.html and ../thread.html to shots/ at
// 1366x768, light. Uses Playwright's chrome-headless-shell, which never opens
// a window or takes focus. Run: bun docs/design/2026-12-08/composer/shots.ts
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
const pages: Record<string, string[]> = {
  composer: ["b", "typed", "newth"],
  thread: ["new", "plus", "mention", "picker", "picker2", "run", "scrolled", "collapsed"],
};
const only = process.argv[2];
for (const [name, states] of Object.entries(pages)) {
  const page = pathToFileURL(resolve(here, `../${name}.html`)).href;
  for (const state of states) {
    if (only && !`${name}-${state}`.includes(only)) continue;
    const out = join(here, "shots", `${name}-${state}.png`);
    const r = spawnSync(shell, [
      "--hide-scrollbars", "--force-device-scale-factor=1", "--allow-file-access-from-files",
      "--virtual-time-budget=4000", "--window-size=1366,768", `--screenshot=${out}`, `${page}?state=${state}`,
    ], { stdio: "pipe" });
    if (r.status !== 0) throw new Error(`${name} ${state}: ${r.stderr}`);
    console.log(out);
  }
}
