// `bun engine/scripts/mirror-engine.ts [--ui <jaal_ui.dll>]`: a copy of the
// checkout's out/Release under this worktree's target/engine-mirror, with this
// worktree's UI library in it, so checks can run while another agent owns
// out/Release. Point the checks at it with JAAL_ENGINE_OUT=<mirror>.
//
// The engine's files are hardlinks, so the mirror costs no disk and takes a
// second. Only jaal_ui.dll is a real copy; nothing else in the mirror is ever
// written, since a write through a hardlink would change out/Release too.
// Build output that isn't the browser (obj, gen, test runtime_deps) is left
// out.

import { copyFileSync, existsSync, linkSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import { REPO, chromiumSrc } from "./lib";

const source = join(chromiumSrc(), "out", "Release");
const mirror = join(REPO, "target", "engine-mirror");
const uiArg = process.argv.indexOf("--ui");
const ui = uiArg > 0 ? process.argv[uiArg + 1] : join(REPO, "target", "release", "jaal_ui.dll");

if (!existsSync(join(source, "chrome.exe"))) {
  console.error(`no engine build at ${source}`);
  process.exit(1);
}
if (!existsSync(ui)) {
  console.error(`no UI library at ${ui} (cargo build -p jaal-ui --release)`);
  process.exit(1);
}

// What the browser loads at run time: every file next to chrome.exe that a
// build of the browser writes, and the data folders it reads.
const runtimeFile = (name: string) =>
  !/\.(runtime_deps|ninja|ninja\.d|stamp|rsp|lib|exp|ilk|txt|gn|tmp\w*)$/i.test(name) && !/\.tmp/i.test(name) && name !== "jaal_ui.dll";
const FOLDERS = ["locales", "MEIPreload", "PrivacySandboxAttestationsPreloaded", "resources", "angledata"];

function linkTree(from: string, to: string) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const src = join(from, entry.name);
    const dst = join(to, entry.name);
    if (entry.isDirectory()) linkTree(src, dst);
    else if (!existsSync(dst)) linkSync(src, dst);
  }
}

rmSync(mirror, { recursive: true, force: true });
mkdirSync(mirror, { recursive: true });
let linked = 0;
for (const entry of readdirSync(source, { withFileTypes: true })) {
  const src = join(source, entry.name);
  if (entry.isDirectory()) {
    if (FOLDERS.includes(entry.name)) {
      linkTree(src, join(mirror, entry.name));
      linked++;
    }
  } else if (runtimeFile(entry.name) && statSync(src).size > 0) {
    linkSync(src, join(mirror, entry.name));
    linked++;
  }
}
copyFileSync(ui, join(mirror, "jaal_ui.dll"));
const ai = join(REPO, "target", "release", "jaal-ai.exe");
if (existsSync(ai)) copyFileSync(ai, join(mirror, "jaal-ai.exe"));
console.log(`mirrored ${linked} entries of ${source} to ${mirror}, with ${ui}`);
console.log(`run checks with JAAL_ENGINE_OUT=${mirror}`);
