// Renders every view of ../ai-tools.html to shots/, light and dark, at 1366
// (and the overview and Tools at 1920). Uses Playwright's chrome-headless-shell,
// which never opens a window. Run: bun docs/design/2026-12-11/ai-tools/shots.ts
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
mkdirSync(join(here, "shots"), { recursive: true });
const page = pathToFileURL(resolve(here, "../ai-tools.html")).href;
const views = ["overview", "tools", "tools-open", "add", "skills", "skills-add", "thread", "thread-signin"];
const only = process.argv[2];
for (const w of [1366, 1920]) {
  const h = w === 1920 ? 1080 : 768;
  for (const theme of ["light", "dark"]) {
    for (const view of views) {
      if (only && view !== only) continue;
      if (w === 1920 && !["overview", "tools-open"].includes(view)) continue;
      const out = join(here, "shots", `${view}-${theme}${w === 1920 ? "-1920" : ""}.png`);
      const url = `${page}?view=${view}&theme=${theme}&w=${w}`;
      const r = spawnSync(shell, [
        "--hide-scrollbars", "--force-device-scale-factor=1", "--allow-file-access-from-files",
        "--virtual-time-budget=2000", `--window-size=${w},${h}`, `--screenshot=${out}`, url,
      ], { stdio: "pipe" });
      if (r.status !== 0) throw new Error(`${view} ${theme} ${w}: ${r.stderr}`);
      console.log(out);
    }
  }
}
