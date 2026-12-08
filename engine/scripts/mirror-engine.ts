// `bun engine/scripts/mirror-engine.ts [--ui <jaal_ui.dll>]`: this worktree's
// engine under target/engine-mirror, with this worktree's UI library in it.
// Point the checks at it with JAAL_ENGINE_OUT=<mirror>.
//
// The engine comes from a saved build (engines.ts): the one built from this
// worktree's engine sources, or else the newest one whose ABI covers this
// worktree's header, which is right for UI-only work. With no saved build
// yet, it saves out/Release first, unless a build is writing to it.
// Engine files are hardlinks to the saved build and take no disk; the UI DLL
// and the AI sidecar are copies.

import { copyFileSync, existsSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { BUILD_INFO, ENGINES, buildInfo, describe, engineKey, findEngine, linkEngine, saveEngine } from "./engines";
import { ENGINE, ENGINE_ABI_FILE, REPO, chromiumSrc, readEngineAbi } from "./lib";
import { outsideBuilds, tickets } from "./slot";
import { requireSandboxAccess } from "./windows-sandbox";

const mirror = join(REPO, "target", "engine-mirror");
const uiArg = process.argv.indexOf("--ui");
const ui = uiArg > 0 ? process.argv[uiArg + 1] : join(REPO, "target", "release", "jaal_ui.dll");
if (!existsSync(ui)) {
  console.error(`no UI library at ${ui} (cargo build -p jaal-ui --release)`);
  process.exit(1);
}

const want = readEngineAbi(join(ENGINE, "public", "jaal_engine.h"));
function abiOf(folder: string) {
  const path = join(folder, ENGINE_ABI_FILE);
  return existsSync(path) ? (JSON.parse(readFileSync(path, "utf8")).abi as { major: number; minor: number }) : undefined;
}
const covers = (folder: string) => {
  const abi = abiOf(folder);
  return abi !== undefined && abi.major === want.major && abi.minor >= want.minor;
};

function savedEngines() {
  if (!existsSync(ENGINES)) return [];
  return readdirSync(ENGINES)
    .flatMap((key) => findEngine(key) ?? [])
    .map((folder) => ({ folder, info: buildInfo(folder)! }))
    .sort((a, b) => b.info.builtAt.localeCompare(a.info.builtAt));
}

function pick() {
  const exact = findEngine(engineKey());
  if (exact) return { folder: exact, exact: true };
  const near = savedEngines().find(({ folder }) => covers(folder));
  return near && { folder: near.folder, exact: false };
}

let chosen = pick();
if (!chosen) {
  // First run on this machine, or every saved build is older than this
  // header: save what out/Release holds now, if nothing is rebuilding it.
  const out = join(chromiumSrc(), "out", "Release");
  const busy = [...tickets().map((t) => `${t.branch} (${t.task})`), ...outsideBuilds()];
  if (!existsSync(join(out, "chrome.exe"))) {
    console.error(`no saved engine and no build at ${out}. Run bun engine/scripts/build.ts.`);
    process.exit(1);
  }
  if (busy.length) {
    console.error(`no saved engine covers ABI ${want.major}.${want.minor}, and out/Release is being rebuilt by ${busy.join(", ")}.`);
    console.error("Wait for it (bun engine/scripts/build.ts --status) or run bun engine/scripts/build.ts to queue your own build.");
    process.exit(1);
  }
  const recorded = buildInfo(out);
  const key = recorded?.key ?? `0000${(await Bun.file(join(out, "chrome.dll")).lastModified).toString(16).padStart(12, "0")}`.slice(-16);
  saveEngine(out, "windows-x64-dev", recorded ?? { key, branch: "out/Release (sources not recorded)", commit: "unknown" });
  chosen = pick();
  if (!chosen) {
    const abi = abiOf(out);
    console.error(`out/Release has ABI ${abi ? `${abi.major}.${abi.minor}` : "unknown"}; this worktree needs ${want.major}.${want.minor}. Run bun engine/scripts/build.ts.`);
    process.exit(1);
  }
}

const ai = join(REPO, "target", "release", "jaal-ai.exe");
try {
  requireSandboxAccess(chosen.folder);
} catch (error) {
  console.error(error instanceof Error ? error.message : error);
  process.exit(1);
}
const copies = new Map([["jaal_ui.dll", ui]]);
if (existsSync(ai)) copies.set("jaal-ai.exe", ai);

rmSync(mirror, { recursive: true, force: true });
const linked = linkEngine(chosen.folder, mirror, new Set([...copies.keys(), BUILD_INFO]));
for (const [name, path] of copies) copyFileSync(path, join(mirror, name));
const info = buildInfo(chosen.folder);
console.log(`mirrored ${linked} engine files from ${describe(info)}, with ${ui}`);
if (!chosen.exact) {
  console.log("That engine was built from other engine sources than this worktree's. That is fine for UI-only work;");
  console.log("after changing engine/, run bun engine/scripts/build.ts.");
}
console.log(`run checks with JAAL_ENGINE_OUT=${mirror}`);
