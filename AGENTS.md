# jaal

jaal is an Arc-style Chromium browser. Chromium owns the browser process, native windows and tabs. The engine loads the Rust GPUI library to draw the sidebar, command bar and setup. Build and check the browser on Windows first. The Mac port follows the Windows milestones.

Read [the project plan](docs/plan.md) before changing scope and [the engine plan](docs/engine.md) before changing the Chromium integration or C API.

## Words we use

- **User** means the person using the browser. **Developer** means the person directing this work.
- **Engine** means the pinned Chromium build with jaal's C API and patches.
- **UI library** means `jaal_ui.dll` on Windows. The engine loads it and places its GPUI windows.
- **Helium** is a browser we compare with jaal for performance and content blocking.

## Map

| Where | What lives there |
|---|---|
| `engine/` | Chromium lock, jaal's layer in `src/jaal`, patches, `public/jaal_engine.h`, and build and browser check scripts |
| `crates/jaal-engine-sys`, `crates/jaal-engine` | Generated C bindings and the safe Rust API |
| `crates/jaal-ui` | GPUI library. Start in `shell.rs` for the sidebar, `command_bar.rs` for the command bar, `theme.rs` for colors, and `onboarding/` for setup |
| `crates/jaal-ui-hello` | One-window, one-tab UI library for the M1 acceptance check |
| `crates/jaal-shared` | Address parsing and benchmark helpers used by the UI |
| `third_party/gpui` | Vendored GPUI with Chromium message loop and child window support. See [patch notes](third_party/gpui/JAAL.md) before editing |
| `docs/design/jaal.html` | Browser design reference. Its CSS variables are the color tokens |
| `docs/brand/icon` | App icon masters and generated platform icons. Regenerate with `bun run icons` |
| `bakeoff/pages` | Static fixtures for the engine benchmark. Regenerate with `bun run pages` |
| `bakeoff/results` | Historical measurements and engine acceptance screenshots |

## Commands

- Run `bun run check` for workspace formatting, Clippy, Rust tests and engine script tests. On Windows it runs at idle priority and limits Cargo jobs based on available CPU and memory.
- Run `cargo test -p <crate>` for one crate. Format with `cargo fmt -p <crate>` and lint with `cargo clippy -p <crate> --all-targets -- -D warnings`.
- Run `cargo build -p jaal-ui --release` to build `target/release/jaal_ui.dll` for a prebuilt engine.
- Run the UI with the mock engine on Windows or macOS using `cargo run -p jaal-ui --features mock --bin jaal-mock`. It opens sample tabs in memory. Use `JAAL_UI_THEME` to pick `light` or `dark`. On Windows, pass `-- --jaal-background` to open behind your windows.
- Run `bun run test:mock` for the mock engine tests and the headless GPUI command bar check.
- Engine, Windows only for now. The Chromium checkout lives outside the repo (`C:\src\chromium\src`, or `JAAL_CHROMIUM_SRC`) at `engine/chromium.lock`'s commit.
  - `bun engine/scripts/apply.ts` copies `engine/src` into the checkout and applies `engine/patches/series`. Edit in the repo, never in the checkout.
  - `bun engine/scripts/check.ts` fails if the checkout differs from what the repo says. Run it before every engine PR.
  - `bun engine/scripts/build.ts` builds `out/Release` (about 2 to 4 minutes after a change to `//jaal`; a first build takes hours).
  - `cargo build -p jaal-ui-hello --release`, plus `--features wrong-abi --target-dir target/wrong-abi`, then `bun engine/scripts/acceptance.ts` runs M1's checks against the real engine. It takes the foreground for a few seconds.
  - `cargo build -p jaal-ui --release`, then `bun engine/scripts/acceptance-m2.ts` runs M2's checks: it drives the real window with mouse and keys for about three minutes, so don't touch the laptop meanwhile. For its stack-sample check, also build the UI with symbols: `cargo build -p jaal-ui --release --target-dir target/symbols --config "profile.release.debug='line-tables-only'"`. `--save-screens` refreshes `bakeoff/results/screens/m2-*.png`.
  - `bun engine/scripts/bench.ts --runs 5` measures jaal on the engine: start, memory, idle CPU and the sidebar scroll run (about 8 minutes; leave the laptop alone). What each number means is at the top of the script.
  - To look at the browser yourself, run the mirror's `chrome.exe --user-data-dir=<a folder under target/profiles>`. When you own `out\Release`, you can copy `target/release/jaal_ui.dll` there and launch its `chrome.exe` with the same profile flag. `crates/jaal-ui/src/lib.rs` lists the `JAAL_UI_*` settings.
  - Use `inBackground()` from `accept.ts` in every `check-*.ts` browser launch. The checks use fresh profiles, leave the developer's foreground alone and print PASS or FAIL. `engine/scripts/checks.test.ts` enforces the background launch and foreground monitoring.
  - Run `bun engine/scripts/checks.ts` for the native browser suite. Use `--only address-bar,sidebar` to select checks or `--jobs 1` to run them serially. The runner gives each check its own Windows desktop, profile and ports. See [Running the browser checks](docs/engine.md#running-the-browser-checks) for logs, retries and resource limits.
  - Run the nightly soak on its own with `bun engine/scripts/check-daily.ts`. It needs Windows, internet access, a built engine and UI DLL, and at least 3 GiB of available RAM. It writes its timeline, memory chart and screenshots to `target/daily/`.
  - A fresh profile opens jaal's setup window before the browser window (`crates/jaal-ui/src/onboarding/`). `inBackground()` and `launch()` pass `--jaal-skip-setup` so other checks get the browser at once. `check-onboarding.ts` leaves it out and writes screenshots to `shots/` in the printed artifact directory. `JAAL_UI_FAKE_IMPORT=1` gives setup the design's fake browsers until the engine imports.
  - While another agent owns `out/Release`, run `bun engine/scripts/mirror-engine.ts` and set `JAAL_ENGINE_OUT` to `target/engine-mirror` for checks. The script copies the UI DLL and hardlinks the other engine files. Verify the DLL is a separate file with `fsutil hardlink list` before replacing it by hand.
  - `engine/scripts/win-input.ps1` is the input and screenshot helper both acceptance runs use. A running screen saver blocks input and screenshots; `win-input.ps1 wake` closes it.
  - The day-to-day build, fast enough to use as a browser: `bun engine/scripts/build.ts --release` builds `out\Daily` with `engine/args/windows-x64-release.gn` (official build and Chrome's PGO profile, without ThinLTO, which needs more memory than the laptop has). A first build takes most of a day; run it detached, not as a background task with a time limit. It needs Chrome's and V8's PGO profiles in the checkout, once per Chromium commit: `python3 tools/update_pgo_profiles.py --target=win64 update --gs-url-base=chromium-optimization-profiles/pgo_profiles` and `python3 v8/tools/builtins-pgo/download_profiles.py download --depot-tools C:\src\depot_tools`, both from the checkout with depot_tools on PATH. Then `cargo build -p jaal-ui --release` and `bun engine/scripts/install.ts` put it in `%LOCALAPPDATA%\jaal\Application` with Start menu and desktop shortcuts and its own profile.
  - Depot builds the engine in the cloud: `.github/workflows/engine-windows.yml` (ThinLTO official build, `engine/args/windows-x64-official.gn`) and `engine-macos.yml` (`macos-arm64-*.gn`; fails at `//jaal` until the Mac port). Both start only by hand and cost money, so only start one with my go, and never give them a push or pull_request trigger. Setup, cost and known failures: `docs/depot.md`. They use `bun engine/scripts/sync.ts` (a checkout at the lock's commit, with PGO profiles), `build.ts --args <file> --out <dir>`, and `bun engine/scripts/package.ts` (the `jaal-engine-<chromium>-<n>-<os>-<arch>` archive with a hash per file).
  - jaal's version is `VERSION` at the repo's root (`0.1.0-alpha.1`: MAJOR.MINOR.PATCH, with `-alpha.N` or `-beta.N` before a release), separate from Chromium's in `engine/chromium.lock`. Bump it for each build people install. `package.ts --ui <jaal_ui.dll>` packs that build as `jaal-<VERSION>-windows-x64.zip` with `install.ps1` (`engine/scripts/install-app.ps1`), which the Windows Depot workflow uploads.
  - Windows auto-update uses Velopack. With .NET SDK 10, install the packer with `dotnet tool install -g vpk --version 1.2.161`. Build `cargo build --release -p jaal-ui -p jaal-launcher`, mirror the engine with `bun engine/scripts/mirror-engine.ts`, and set `JAAL_ENGINE_OUT` to the mirror. Run `bun engine/scripts/acceptance-update.ts` with at least 3 GB of RAM available and the desktop free. It installs two versions under a fake app identity, clicks the sidebar restart item, checks that the browser restores its tab, and uninstalls. Logs and a screenshot stay under `target/profiles/engine-update-*/`. See [the Windows update feed](docs/depot.md#windows-update-feed) for packaging and hosting.
  - After changing `jaal_engine.h`, run `bun engine/scripts/bindgen.ts` (needs `bindgen-cli` and libclang; `--check` tells you if the committed bindings are stale).

## Proving a change works

- Run the relevant browser check against the built UI library. For visual changes, inspect the screenshot from the real Windows browser.
- The Mac mini has no one at its screen. Never leave a dialog waiting for a click. Quit every app you launch, by the PID you started.
- A test calls the code the way its users do and asserts the exact result.
- Never edit or delete a test to make it pass. If the test is wrong, say so and explain why.
- A skipped check is not a pass. Report what you ran, what you saw, and what you did not check.
- Benchmark numbers: follow the `benchmark-checklist` skill. Same machine, nothing else heavy running, 5 runs, report median and spread.

## Working with me

- A question gets an answer, not an action.
- When I ask for a plan, plan. Don't start building until I say go.
- Extend what exists. Propose a rewrite only in a plan, and wait.

## How we write code

- Boring and explicit over clever. Names you can grep.
- Put the reason for unusual Chromium or GPUI code next to the code.
- Smallest change that solves the real problem.

## Rules and what enforces them

| Rule | Enforced by |
|---|---|
| Code is formatted and clippy-clean | `bun run lint` |
| Address parsing and benchmark helpers behave as expected | `cargo test -p jaal-shared` |
| Benchmark pages exist | `every_test_page_exists` test |

When I correct you for the same thing twice, add the rule here and make something enforce it (`/correct`).

## Safety

- Keep test browser profiles and caches under `target/profiles/`. Leave the developer's browser profiles alone.
- Never read, list or write `~/Documents`, `~/Desktop` or `~/Downloads` on the Mac mini: the permission prompt hangs forever.
- Cloud builds (Depot) need my go.
- Stop only processes you started, by the PID you captured.
- Git: open a PR and wait for CI and my review.
