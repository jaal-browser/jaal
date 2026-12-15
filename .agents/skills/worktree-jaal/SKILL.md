---
name: worktree-jaal
description: Start work in a jaal worktree and get an engine for it. Use at the start of every task in a new worktree, before building Chromium, and when a Rust build, the engine mirror or the build queue looks wrong.
---

# jaal worktrees

Every task runs in its own worktree of this repo. The laptop has one Chromium checkout (`C:\src\chromium\src`) shared by all worktrees, and about 16 GB of RAM shared with the developer's own apps.

## Start

On Apple Silicon, start with `bun run mac:doctor` and the [Mac contributor guide](../../../docs/engine-mac.md). Use `bun run mac:doctor --engine` before preparing the dedicated Chromium checkout. Local Mac builds use `out/macos-arm64-dev`. Windows mirrors and the setup steps below apply to the laptop.

1. `bun run setup`. It reports whether this worktree shares the machine's sccache (the queued cargo commands turn it on), the engine, the build slot and free RAM. Done when every line starts with `ok`, or the `fix` lines are only RAM.
2. Decide which loop you're in.
   - **UI-only** (nothing under `engine/` changes): never build Chromium. `bun run ui`, then `bun engine/scripts/mirror-engine.ts`. It uses the saved engine built from your engine sources, or the newest one whose ABI covers your header.
   - **Engine** (anything under `engine/src`, `engine/public`, `engine/patches`, `engine/args`): `bun engine/scripts/build.ts`. It waits its turn in the build queue, applies and checks the tree, builds `out/Release`, and saves the engine for every worktree. Then mirror as above.
3. Run the checks from [verify-jaal](../verify-jaal/SKILL.md).

## Rules

- Never run `gn`, `autoninja` or `siso` in the Chromium checkout yourself, and never edit files there. `build.ts` and `apply.ts` hold the build slot; a direct run rewrites the tree under someone else's compile.
- `bun engine/scripts/build.ts --status` shows who holds the slot, the queue and the build's progress. Waiting is normal. Never stop another worktree's build.
- For a Windows Depot build, use the [Depot runbook](../../../docs/depot.md). The queued `bun engine/scripts/build.ts --compile-check` compiles jaal's C++ and patched Chromium sources, then records the clean commit.
- A jaal-only engine change rebuilds in about 5 minutes plus the link. If a build recompiles hundreds of Chromium files, something rewrote a patched file. Check `out/Release/siso_explain` for the file named after "most recent input" and report it.
- Point checks at the mirror (`JAAL_ENGINE_OUT`), never at `out/Release`. Chromium rewrites some files there in place during a build.
- Build Rust through `bun run ui`, `bun run check`, `bun run check:changed` or `bun scripts/heavy.ts cargo ...`. They wait in the machine-wide heavy-job queue (two jobs, the second only with 4 GiB free) at Idle priority, so a waiting browser check isn't overtaken; plain `cargo` skips it. `build.ts --status` lists the queue. Never stop another worktree's cargo; the queue takes over as its jobs finish.
- Never copy another worktree's `target/`. sccache shares the dependencies; workspace crates compile in seconds to minutes.

## Cleanup

Stop processes you started, by the PID you captured. Remove your worktree only after its PR merges; follow the developer's worktree cleanup rules. Saved engines live in `C:\src\chromium\jaal-engines`; `build.ts` keeps the newest four, so don't delete them by hand.
