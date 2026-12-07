// `bun run setup`: make a new jaal worktree fast, then say what it has.
//
// - Rust: shares the machine's sccache (scripts/cargo-cache.ts). The queued
//   cargo commands do this too, so setup only reports it early.
// - Engine: which saved engine mirror-engine.ts would use, and who holds
//   the Chromium build slot.
// Safe to rerun; it changes nothing that is already set up.

import { freemem } from "node:os";
import { buildInfo, describe, engineKey, findEngine } from "../engine/scripts/engines";
import { shareCargoCache } from "./cargo-cache";
import { outsideBuilds, tickets } from "../engine/scripts/slot";

const check = process.argv.includes("--check");
const say = (ok: boolean, line: string) => console.log(`${ok ? "ok  " : "fix "} ${line}`);

const cache = shareCargoCache(!check);
say(cache.ok, cache.line);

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
