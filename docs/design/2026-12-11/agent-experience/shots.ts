// Renders every frame in story.js to shots/, then writes README.md from the same captions.
// Playwright's chrome-headless-shell never opens a window.
// Run: bun docs/design/2026-12-11/agent-experience/shots.ts [light|dark] [1366|1920] [frame id]
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

type Frame = { id: string; key?: boolean; title: string; caption: string; from: string; stricter: string; needs?: string };
type Section = { name: string; frames: Frame[] };
await import("./story.js");
const story = (globalThis as unknown as { STORY: Section[] }).STORY;

const cache = join(homedir(), process.platform === "win32" ? "AppData/Local/ms-playwright" : "Library/Caches/ms-playwright");
const shell = readdirSync(cache)
  .filter((dir) => dir.startsWith("chromium_headless_shell-"))
  .flatMap((dir) => readdirSync(join(cache, dir)).map((sub) => join(cache, dir, sub, process.platform === "win32" ? "chrome-headless-shell.exe" : "chrome-headless-shell")))
  .findLast(existsSync);
if (!shell) throw new Error("chrome-headless-shell not found; run `bunx playwright install chromium-headless-shell`");

const here = import.meta.dir;
const page = pathToFileURL(join(here, "index.html")).href;
const name = (index: number, id: string, theme: string, width: number) =>
  `${String(index + 1).padStart(2, "0")}-${id}-${theme}${width === 1920 ? "-1920" : ""}.png`;

const [onlyTheme, onlyWidth, onlyId] = process.argv.slice(2);
const frames = story.flatMap((section) => section.frames);
mkdirSync(join(here, "shots"), { recursive: true });

const jobs = frames.flatMap((frame, index) =>
  ["light", "dark"].flatMap((theme) =>
    [1366, 1920]
      .filter((width) => width === 1366 || frame.key)
      .filter((width) => (!onlyTheme || onlyTheme === theme) && (!onlyWidth || Number(onlyWidth) === width) && (!onlyId || onlyId === frame.id))
      .map((width) => ({ id: frame.id, theme, width, file: name(index, frame.id, theme, width) })),
  ),
);
const render = ({ id, theme, width, file }: (typeof jobs)[number]) =>
  new Promise<void>((done, fail) => {
    const child = spawn(shell, [
      "--hide-scrollbars", "--force-device-scale-factor=1", "--allow-file-access-from-files", "--virtual-time-budget=2000",
      `--window-size=${width},${width === 1920 ? 1080 : 768}`, `--screenshot=${join(here, "shots", file)}`, `${page}?frame=${id}&theme=${theme}&w=${width}`,
    ], { stdio: "ignore" });
    child.on("exit", (code) => (code === 0 ? done() : fail(new Error(`${file}: exit ${code}`))));
  });
while (jobs.length) await Promise.all(jobs.splice(0, 4).map(render));

let index = 0;
const lines = story.flatMap((section, s) => [
  `## ${s + 1}. ${section.name}`,
  ...section.frames.flatMap((frame) => {
    const i = index++;
    const extra = frame.key ? ` · 1920 [light](shots/${name(i, frame.id, "light", 1920)}), [dark](shots/${name(i, frame.id, "dark", 1920)})` : "";
    return [
      `### ${i + 1}. ${frame.title}`, frame.caption, `![${frame.title}](shots/${name(i, frame.id, "light", 1366)})`,
      [`- **Taken from:** ${frame.from}`, `- **Where jaal is stricter:** ${frame.stricter}`, ...(frame.needs ? [`- **Not planned yet:** ${frame.needs}`] : []), `- [Dark](shots/${name(i, frame.id, "dark", 1366)})${extra}`].join("\n"),
    ];
  }),
]);
const intro = (globalThis as unknown as { INTRO: string }).INTRO;
writeFileSync(join(here, "README.md"), `${intro.trim()}\n\n${lines.join("\n\n")}\n`);
console.log(`${frames.length} frames`);
