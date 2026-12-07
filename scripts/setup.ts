// `bun run setup`: make a new jaal worktree fast, then say what it has.
//
// - Rust: writes the untracked .cargo/config.toml that makes this worktree
//   use the machine's sccache, so dependencies another worktree compiled are
//   cache hits. Existing worktrees keep their builds until they run this.
// - Engine: which saved engine mirror-engine.ts would use, and who holds
//   the Chromium build slot.
// Safe to rerun; it changes nothing that is already set up.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { freemem } from "node:os";
import { dirname, join } from "node:path";
import { buildInfo, describe, engineKey, findEngine } from "../engine/scripts/engines";
import { REPO } from "../engine/scripts/lib";
import { outsideBuilds, tickets } from "../engine/scripts/slot";

const check = process.argv.includes("--check");
const say = (ok: boolean, line: string) => console.log(`${ok ? "ok  " : "fix "} ${line}`);

const CONFIG = join(REPO, ".cargo", "config.toml");
// Paths under the worktree are hashed relative to it, so the same crate in
// two worktrees is one cache entry. jaal-shared's fixtures and GPUI's debug
// shaders open files at the verbatim manifest paths.
const WANT = `# Written by bun run setup (untracked). See scripts/setup.ts.
[build]
rustc-wrapper = "sccache"

[env]
SCCACHE_BASEDIRS = { value = ".", relative = true }
SCCACHE_CACHE_SIZE = "20G"
SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS = "CARGO_MANIFEST_DIR,CARGO_MANIFEST_PATH"
`;
const have = existsSync(CONFIG) ? readFileSync(CONFIG, "utf8") : undefined;
if (!Bun.which("sccache")) {
  say(false, "Rust: sccache is not on PATH, so this worktree compiles every dependency itself. Install it with `cargo install sccache --locked`.");
} else if (have === WANT) {
  say(true, "Rust: this worktree shares the machine's sccache.");
} else if (check) {
  say(false, "Rust: run bun run setup to share the machine's sccache.");
} else if (have !== undefined) {
  say(false, `Rust: ${CONFIG} has local edits; leaving it. Compare it with WANT in scripts/setup.ts.`);
} else {
  mkdirSync(dirname(CONFIG), { recursive: true });
  writeFileSync(CONFIG, WANT);
  say(true, `Rust: wrote ${CONFIG}; this worktree shares the machine's sccache.`);
}

if (process.platform === "win32") {
  const exact = findEngine(engineKey());
  say(true, exact
    ? `Engine: a saved build of this worktree's engine sources (${describe(buildInfo(exact))}).`
    : "Engine: none saved for these engine sources. UI-only work mirrors the newest saved engine; engine work runs bun engine/scripts/build.ts.");
  const queue = tickets();
  const outside = outsideBuilds();
  say(true, queue.length || outside.length
    ? `Build slot: ${[...queue.map((t) => `${t.branch} (${t.task})`), ...outside].join(", ")}. Details: bun engine/scripts/build.ts --status`
    : "Build slot: free.");
  const gib = freemem() / 1024 ** 3;
  say(gib >= 3, `RAM: ${gib.toFixed(1)} GiB available; browser checks need 3 GiB to start.`);
}
