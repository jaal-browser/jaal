// Shares the machine's sccache between worktrees through an untracked
// .cargo/config.toml. Untracked, so CI and machines without sccache build
// as before. Paths under the worktree are hashed relative to it, so the same
// crate in two worktrees is one cache entry. jaal-shared's fixtures and
// GPUI's debug shaders open files at the verbatim manifest paths.
//
// The first build after the config appears recompiles once, because Cargo
// rebuilds everything when the rustc wrapper changes; later ones hit the
// cache another worktree filled.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { REPO } from "../engine/scripts/lib";

export const CONFIG = join(REPO, ".cargo", "config.toml");
export const WANT = `# Written by scripts/cargo-cache.ts (untracked).
[build]
rustc-wrapper = "sccache"

[env]
SCCACHE_BASEDIRS = { value = ".", relative = true }
SCCACHE_CACHE_SIZE = "20G"
SCCACHE_BASEDIRS_VERBATIM_ENV_DEPS = "CARGO_MANIFEST_DIR,CARGO_MANIFEST_PATH"
`;

/// Writes the config when sccache is installed and the worktree has none.
/// Returns a line for setup to print.
export function shareCargoCache(write = true): { ok: boolean; wrote?: boolean; line: string } {
  const have = existsSync(CONFIG) ? readFileSync(CONFIG, "utf8") : undefined;
  if (process.env.GITHUB_ACTIONS === "true" || process.env.CI === "true") return { ok: true, line: "Rust: CI builds without sccache." };
  if (!Bun.which("sccache")) {
    return { ok: false, line: "Rust: sccache is not on PATH, so this worktree compiles every dependency itself. Install it with `cargo install sccache --locked`." };
  }
  // Comments aside: worktrees set up before this file have another header.
  const settings = (text: string) => text.replace(/^#.*\r?\n/gm, "");
  if (have !== undefined && settings(have) === settings(WANT)) return { ok: true, line: "Rust: this worktree shares the machine's sccache." };
  if (have !== undefined) return { ok: false, line: `Rust: ${CONFIG} has local edits; leaving it. Compare it with WANT in scripts/cargo-cache.ts.` };
  if (!write) return { ok: false, line: "Rust: run bun run setup to share the machine's sccache." };
  mkdirSync(dirname(CONFIG), { recursive: true });
  writeFileSync(CONFIG, WANT);
  return { ok: true, wrote: true, line: `Rust: wrote ${CONFIG}; this worktree shares the machine's sccache.` };
}
