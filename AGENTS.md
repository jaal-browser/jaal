# jaal

jaal is an Arc-style browser on Chromium. Chromium owns the process, windows and tabs. The Rust GPUI library draws the sidebar, command bar and setup. Build and check the browser on Windows first.

- Before changing scope, read the [current plan](docs/plan.md).
- Before changing Chromium integration, patches or the C API, read the [engine guide](docs/engine.md).
- Before starting the Apple Silicon port, read the [Mac port plan](docs/engine-mac.md).
- Before packaging or starting a cloud build, read the [Depot runbook](docs/depot.md).
- Before changing Helium's patches or the built-in uBlock Origin, read the [Helium plan](docs/engine-helium.md).
- Before any AI, agent, MCP or browser-use work, read the [AI plan](docs/ai.md).
- Before writing code that draws anything in `crates/jaal-ui` (a page, card, row, menu or animation) or a mockup, load [jaal-design](.agents/skills/jaal-design/SKILL.md). Mock it up to the landing page's quality bar, build from the mockup, and finish the fidelity check.

## Map

| Path | Contents |
|---|---|
| `engine/` | Chromium lock, jaal's C++ layer, public C header, patches, build and browser checks |
| `crates/jaal-engine-sys`, `crates/jaal-engine` | Generated C bindings and safe Rust API |
| `crates/jaal-ui` | GPUI library. Start with `shell.rs`, `command_bar.rs` or `onboarding/`. Design tokens in `theme.rs` and `motion.rs`, shared components in `ui.rs`, `library_view.rs` as the example page |
| `crates/jaal-ui-hello`, `crates/jaal-shared` | M1 test UI, address parsing and benchmark helpers |
| `third_party/gpui` | Vendored GPUI. Read the [patch notes](third_party/gpui/JAAL.md) before editing |
| [Browser design](docs/design/jaal.html) | CSS color tokens and design reference |
| `docs/design/reference` | The quality bar (the landing page's browser drawing) and a jaal page drawn to it |
| `docs/brand/icon` | Icon assets. Regenerate with `bun run icons` |
| `bakeoff/pages` | Local benchmark fixtures. Regenerate with `bun run pages` |
| `target/acceptance/m2/screens` | Optional M2 screenshot export from `--save-screens` |
| `tools/board` | Work board. `bun tools/board/board.ts --watch` writes `target/board/index.html` from `work.json`, GitHub and this laptop. The manager keeps `work.json` current; its schema is at the top of `board.ts` |

## Checks

- Start every worktree with the [worktree-jaal skill](.agents/skills/worktree-jaal/SKILL.md): `bun run setup`. UI-only changes never build Chromium; `bun engine/scripts/mirror-engine.ts` finds a saved engine. Engine changes build with `bun engine/scripts/build.ts`, which queues for the one Chromium checkout. Never run `apply.ts`, `gn` or `autoninja` around it.
- `bun run ui`, `bun run check`, `check:changed`, `build.ts`, `dev-install.ts`, `checks.ts` and each `check-*.ts` share one machine-wide queue for heavy jobs: two at a time, the second only with 4 GiB free, at Idle priority with sccache shared across worktrees.
- Run plain `cargo` only for something quick the queued commands don't cover; wrap anything that compiles as `bun scripts/heavy.ts cargo ...`.
- Run `bun run check` for the slop scan, TypeScript, formatting, Clippy, Rust tests, mock tests and script tests.
- Close jaal Dev before rebuilding it with `bun engine/scripts/dev-install.ts --run <Depot run ID>` or `--engine <Windows out folder built by build.ts>`.
- Save an engine build for other helpers with `bun engine/scripts/save-engine.ts target/engine-abi<N>`.
- Run `bun run check:changed` for the affected crates and script tests. Use the [verify-jaal skill](.agents/skills/verify-jaal/SKILL.md) to drive the visible feature.
- Use `cargo run -p jaal-ui --features mock --bin jaal-mock` for UI work without Chromium. On Windows, append `-- --jaal-background` to open behind other windows.
- Run a PR's browser checks on Depot with `bun scripts/pr-checks.ts --pr <n> --checks a,b` after pushing, never on the laptop. It prints a result per check and saves logs and screenshots under `target/pr-checks/`. For quick local iteration, build the UI with `bun run ui` and follow [Running the browser checks](docs/engine.md#running-the-browser-checks). For visual changes, inspect screenshots from the real browser; `bun engine/scripts/screens.ts --sections` takes the Library and sidebar in light and dark at three widths.
- Use `inBackground()` from `engine/scripts/accept.ts` in every `check-*.ts` browser launch. Leave the developer's foreground alone. Keep foreground acceptance runs and benchmarks separate from the browser suite.
- Test the behavior callers see. Never edit or delete a test to make it pass. Report skipped checks.
- For performance comparisons, use `benchmark-checklist`. Run five times on the same idle machine and report the median and spread.

## Code quality

`bun run check` and CI fail on these. Fix the code. Never loosen a gate or raise an allowlist.

| Rule | Enforced by |
|---|---|
| Rust functions stay under 100 lines | Clippy `too_many_lines` |
| Source files stay under 800 lines | `scripts/slop.ts` with `scripts/slop-allow.json`, which only shrinks |
| No `unwrap()` outside tests. Handle the error, or name the invariant with `expect` | Clippy `unwrap_used` |
| Silence a lint only with `#[expect(lint, reason = "...")]` on the item | Clippy `allow_attributes` |
| No `dbg!`, `todo!`, TODO notes, commented-out code or narrating comments | Clippy; `scripts/slop.ts` |
| Strict TypeScript, with no `any`, `as any` or `@ts-ignore` | `tsc -p .`; `scripts/slop.ts` |
| No dead code: unused locals, unused script exports, public Rust functions and constants only tests call | rustc, `tsc`; `scripts/slop.ts` |
| A test fails when the behavior it names breaks | Review |
| Comments say why, never what | Review |

CI runs on Linux, so it never lints Windows-only Rust. Run `bun run check` on Windows before merging a change to Windows code. CI prints the PR's net lines per area. A PR that changes no Rust input (`scripts/ci-scope.ts` lists them) runs only `bun run check:js` in CI; pushes to main run everything. When Rust starts reading a file outside `crates/`, add it there; `ci-scope.test.ts` fails until you do. A PR that grows the code says why in its description.

## Working with me

- Update board status in the gitignored `tools/board/work.local.json`. Copy `tools/board/work.json` to create it.
- Answer questions directly. When I ask for a plan, wait for my go before implementing.
- Extend existing code with the smallest change that solves the problem. Explain unusual Chromium or GPUI behavior next to the code.
- When I correct you for the same thing twice, add the rule here and enforce it with `/correct`.

## Safety

- Keep test profiles and caches under `target/profiles/`. Leave the developer's profiles alone.
- Keep `~/Documents`, `~/Desktop` and `~/Downloads` on the Mac mini untouched. A permission prompt can hang the run.
- Quit each app you launch on the Mac mini. Never leave a dialog waiting for input. Stop only processes you started, by the PID you captured.
- Depot costs money. Start an engine build or release only with my go and keep every Depot workflow manual. PR checks through `scripts/pr-checks.ts` are approved.
- Dispatch Windows Depot builds and releases through `bun engine/scripts/depot.ts`, and PR browser checks through `bun scripts/pr-checks.ts`. See the [Depot runbook](docs/depot.md).
- Open a PR for every change. Before merging a non-trivial one, run a fresh-context review with the `code-review` skill at high effort and fix what it confirms. Merge it yourself with `gh pr merge --merge` once CI, `bun run check` and the relevant browser checks pass; I review after. Depot engine builds and publishing a release still need my go.
