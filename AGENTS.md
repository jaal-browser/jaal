# jaal

jaal is an Arc-style browser on Chromium. Chromium owns the process, windows and tabs. The Rust GPUI library draws the sidebar, command bar and setup. Build and check the browser on Windows first.

- Before changing scope, read the [current plan](docs/plan.md).
- Before changing Chromium integration, patches or the C API, read the [engine guide](docs/engine.md).
- Before starting the Apple Silicon port, read the [Mac port plan](docs/engine-mac.md).
- Before packaging or starting a cloud build, read the [Depot runbook](docs/depot.md).
- Before any AI, agent, MCP or browser-use work, read the [AI plan](docs/ai.md).

## Map

| Path | Contents |
|---|---|
| `engine/` | Chromium lock, jaal's C++ layer, public C header, patches, build and browser checks |
| `crates/jaal-engine-sys`, `crates/jaal-engine` | Generated C bindings and safe Rust API |
| `crates/jaal-ui` | GPUI library. Start with `shell.rs`, `command_bar.rs`, `theme.rs` or `onboarding/` |
| `crates/jaal-ui-hello`, `crates/jaal-shared` | M1 test UI, address parsing and benchmark helpers |
| `third_party/gpui` | Vendored GPUI. Read the [patch notes](third_party/gpui/JAAL.md) before editing |
| [Browser design](docs/design/jaal.html) | CSS color tokens and design reference |
| `docs/brand/icon` | Icon assets. Regenerate with `bun run icons` |
| `bakeoff/pages` | Local benchmark fixtures. Regenerate with `bun run pages` |
| `target/acceptance/m2/screens` | Optional M2 screenshot export from `--save-screens` |
| `tools/board` | Work board. `bun tools/board/board.ts --watch` writes `target/board/index.html` from `work.json`, GitHub and this laptop. The manager keeps `work.json` current; its schema is at the top of `board.ts` |

## Worktrees

- For a manual worktree, run `bun engine/scripts/worktree.ts new <branch>` and follow the printed commands. It fetches `origin/main` and creates the checkout without building it. For a T3 thread, use its worktree from `origin/main`.
- Install [sccache 0.21 or newer](https://github.com/mozilla/sccache/releases) on PATH once per machine. Cargo shares its per-user cache across worktrees, capped at 20 GiB. If your cache server predates this config, restart it once when no builds are running with `sccache --stop-server`. The next Cargo command starts it with the new settings.
- Run standalone builds with `bun engine/scripts/heavy.ts -- cargo build -p jaal-ui --release`. Use the same prefix for standalone `cargo test`. The queue sets Cargo's job count and lowers the build's process priority.
- After pushing, run `bun engine/scripts/worktree.ts done` to remove the worktree and local branch. It requires a clean worktree and checks the commit against the remote. If a Windows terminal holds the directory open, close it and run `bun engine/scripts/worktree.ts done <path>` from another jaal checkout.

## Where work runs

- **Mac mini for UI and mock tests.** Run `cargo run -p jaal-ui --features mock --bin jaal-mock` to open the UI and `bun run test:mock` to test it.
- **Windows laptop for Chromium and real-browser checks.** Run `bun engine/scripts/build.ts --apply` to apply, check and build engine changes in one slot. Build the Rust UI with `bun engine/scripts/heavy.ts -- cargo build -p jaal-ui --release`, then follow the [mirror and browser check commands](docs/engine.md#running-the-browser-checks). For Windows packaging, follow the [Depot runbook](docs/depot.md).
- **Either machine for docs and research.** Use `git diff --check` for documentation edits.

## Checks

- Run `bun run check` for formatting, Clippy, Rust tests, mock tests and engine script tests. Local builds and browser checks share a queue across worktrees.
- Use `cargo run -p jaal-ui --features mock --bin jaal-mock` for UI work without Chromium. On Windows, append `-- --jaal-background` to open behind other windows.
- For live checks, follow [Running the browser checks](docs/engine.md#running-the-browser-checks). For visual changes, inspect screenshots from the real browser.
- Use `inBackground()` from `engine/scripts/accept.ts` in every `check-*.ts` browser launch. Leave the developer's foreground alone. Keep foreground acceptance runs and benchmarks separate from the browser suite.
- Test the behavior callers see. Never edit or delete a test to make it pass. Report skipped checks.
- For performance comparisons, use `benchmark-checklist`. Run five times on the same idle machine and report the median and spread.

## Working with me

- Update board status in the gitignored `tools/board/work.local.json`. Copy `tools/board/work.json` to create it.
- Answer questions directly. When I ask for a plan, wait for my go before implementing.
- Extend existing code with the smallest change that solves the problem. Explain unusual Chromium or GPUI behavior next to the code.
- When I correct you for the same thing twice, add the rule here and enforce it with `/correct`.

## Safety

- Keep test profiles and caches under `target/profiles/`. Leave the developer's profiles alone.
- Keep `~/Documents`, `~/Desktop` and `~/Downloads` on the Mac mini untouched. A permission prompt can hang the run.
- Quit each app you launch on the Mac mini. Never leave a dialog waiting for input. Stop only processes you started, by the PID you captured.
- Depot costs money. Start a build only with my go and keep both workflows manual.
- Open a PR and wait for CI and my review.
