// `bun engine/scripts/mock-live-view.ts [state...]`: screenshots the A4c
// live view from jaal-mock in each scripted agent state, light and dark, at
// the design's two window sizes, into target/screens/a4c/ next to the
// mockup's shots in docs/design/2026-12-08/a4c-live-view/shots/.
// With no states it takes all of them. Pass --no-build to reuse the binary.

import { copyFileSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import { inBackground, readLog, stopTree, waitFor } from "./accept";

const REPO = join(import.meta.dir, "..", "..");
const STATES = ["working", "approval", "paused", "giveback", "finished", "failed", "background", "thread"];
const SIZES = [
  [1366, 768],
  [1920, 1080],
];
const args = process.argv.slice(2);
const states = args.filter((arg) => !arg.startsWith("--"));
const out = join(REPO, "target", "screens", "a4c");
const profiles = join(REPO, "target", "profiles", "a4c-mock");
const exe = join(REPO, "target", "debug", process.platform === "win32" ? "jaal-mock.exe" : "jaal-mock");

if (!args.includes("--no-build")) {
  const build = Bun.spawnSync(
    ["bun", "scripts/heavy.ts", "cargo", "build", "-p", "jaal-ui", "--features", "mock", "--bin", "jaal-mock"],
    { cwd: REPO, stdout: "inherit", stderr: "inherit" },
  );
  if (build.exitCode !== 0) process.exit(build.exitCode ?? 1);
}
mkdirSync(out, { recursive: true });

let failed = 0;
for (const state of states.length ? states : STATES) {
  for (const theme of ["light", "dark"]) {
    for (const [w, h] of SIZES) {
      const name = `${state}-${theme}-${w}`;
      try {
        await shoot(state, theme, w, h, join(out, `${name}.png`));
        console.log(`saved ${join(out, `${name}.png`)}`);
      } catch (error) {
        failed++;
        console.error(`${name}: ${error instanceof Error ? error.message : String(error)}`);
      }
    }
  }
}
process.exit(failed ? 1 : 0);

async function shoot(state: string, theme: string, w: number, h: number, file: string) {
  const profile = join(profiles, `${state}-${theme}-${w}`);
  rmSync(profile, { recursive: true, force: true });
  mkdirSync(profile, { recursive: true });
  const log = join(profile, "ui.log");
  const child = Bun.spawn([exe, `--user-data-dir=${profile}`, ...inBackground()], {
    env: {
      ...process.env,
      JAAL_UI_LOG: log,
      JAAL_UI_THEME: theme,
      JAAL_UI_MOCK_AGENT: state,
      JAAL_UI_MOCK_SIZE: `${w}x${h}`,
      // PrintWindow returns black for a GPUI window behind others, so GPUI
      // writes its own frames (third_party/gpui/JAAL.md).
      JAAL_GPUI_CAPTURE_DIR: profile,
    },
    stdout: "ignore",
    stderr: "ignore",
  });
  try {
    // The mock draws again once every fade is done and logs that; a debug
    // build then takes most of a second to write the frame.
    await waitFor(`${state} settled`, 30_000, () => readLog(log).includes(`ui: live view mock ${state} settled`));
    const settled = Date.now() - 100;
    const frames = () =>
      readdirSync(profile)
        .filter((name) => /^frame-\d+\.png$/.test(name))
        .map((name) => join(profile, name))
        .sort((a, b) => statSync(b).size - statSync(a).size);
    await waitFor(`${state} frame`, 15_000, () => frames().some((frame) => statSync(frame).mtimeMs >= settled));
    const frame = frames().find((frame) => statSync(frame).mtimeMs >= settled);
    if (!frame) throw new Error("jaal-mock wrote no settled frame");
    copyFileSync(frame, file);
  } finally {
    stopTree(child.pid);
  }
}
