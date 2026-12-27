# Building the engine in GitHub Actions

The [Windows](../.github/workflows/engine-windows.yml) and [macOS](../.github/workflows/engine-macos.yml) workflows run only on `workflow_dispatch`. Get the developer's go before each paid run. The Mac workflow is build wiring for the [Mac port](engine-mac.md). The jaal layer still has Windows-only dependencies.

## One-time setup

1. In Depot, open **GitHub Actions → Connect to GitHub**. Install the [Depot Managed Runners app](https://github.com/apps/depot-managed-runners) on `jaal-browser` with access to `jaal`. [Depot quickstart](https://depot.dev/docs/github-actions/quickstart)
2. In GitHub's runner group settings, allow this public repository and both workflows. Require approval for all outside-collaborator fork workflows so they cannot start paid jobs. [Depot runner setup](https://depot.dev/docs/github-actions/overview)
3. Set a cache retention and size limit in Depot. The build uses the 32-core Windows runner.
4. GitHub provides the default token and the Windows release job has permission to create drafts for builds from `main`.

## Start a build

From a clean, pushed Windows checkout, run the queued compile check. After the developer approves the paid run, dispatch from the same commit.

```sh
bun engine/scripts/build.ts --compile-check
bun engine/scripts/depot.ts
```

The compile check uses the local `out/Release` configuration. It compiles jaal sources, standalone jaal headers, and the Chromium translation units modified by the patch series for that platform. It records the commit in `target/jaal-compile-check.sha`. The dispatch script verifies the pushed branch and stamp, reapplies and checks the Chromium patches under the build lock, and checks the Rust bindings. Use `bun engine/scripts/depot.ts --dry-run` to run the dispatch checks without starting a workflow. This script always selects `depot-windows-2025-32`.

The script also builds the UI library and launcher in the heavy-job queue, as the workflow does before it starts on Chromium. When an earlier Windows run already compiled the same engine, `--compiled-in <run ID>` replaces the local stamp. It accepts the run only if its "Compile jaal sources and standalone headers" and "Build the engine" steps passed with the same `--args`. Since the run's commit, nothing may have changed under `engine/` outside `engine/scripts/`, in the scripts that build the tree (`apply.ts`, `check.ts`, `compile-check.ts`, `lib.ts`, `sync.ts`) or in the workflow, apart from C++ comments and whitespace. A later browser check failure in that run doesn't matter.

When the laptop's `out/Release` is too stale for a local compile check (a patch that edits widely included headers can take hours there), `--compile-on-depot` skips only the stamp. Every other dispatch check still runs: the pushed clean branch, the UI and launcher build, `apply.ts`, `check.ts` and `bindgen.ts --check`. The workflow's "Compile jaal sources and standalone headers" step then does the compile check about 35 minutes into the run: jaal's sources, its standalone headers and every Chromium source a patch touches. An error there costs that much of a paid run. An error in an unpatched Chromium file that includes a patched header still shows only in "Build the engine". It can't be combined with `--compiled-in`.

A GitHub-hosted job checks that the dispatch resolved to the same SHA before it allocates a Windows runner. The local stamp is checked by the dispatch script.

The compile check asks Ninja for jaal's object files. Chromium may still need to build tools and generated inputs before it can compile those objects, especially with an empty output cache.

Windows defaults to `windows-x64-release`. Use `--args windows-x64-official` for ThinLTO, `--preflight-only` for a disk check, `--fresh-out` to skip the output cache, or `--delta-from-run <run ID>` to seed an update delta. The Mac workflow uses the Apple Silicon runner and defaults to `macos-arm64-release`.

The workflows build the Rust UI, sync Chromium at [the locked commit](../engine/chromium.lock) with Chrome and V8 PGO data, and apply and check the patch series. They run the same compile check with the selected GN args before starting the full engine build. The workflows cache the Chromium checkout by commit and the build folder by commit and args. Windows installs the required Visual Studio and SDK if the image lacks them. The Mac job fetches the Metal toolchain if missing.

Download the build log even when a run fails. Check the selected toolchain and available disk space before retrying a cold build. If Mac build logs fail in `//jaal`, check the platform guards and bundle work in the [Mac port plan](engine-mac.md).

## UI-only releases

When nothing that builds the engine has changed, a release can ship new `jaal-ui`, `jaal-launcher` and `jaal-ai` builds on an engine an earlier build made. [release-windows.yml](../.github/workflows/release-windows.yml) skips the Chromium checkout and build. It downloads the engine, builds the Rust side, packs with Velopack, runs "Check the optimized browser" and drafts the release from `main`. The build and check steps live in [windows-app.yml](../.github/workflows/windows-app.yml), which the [PR checks](engine.md#running-the-browser-checks) also run. The checks live in [ui-dispatch.ts](../engine/scripts/ui-dispatch.ts) and [ui-release.ts](../engine/scripts/ui-release.ts).

```sh
bun run version:next      # bumps VERSION and starts docs/releases/<version>.md
bun engine/scripts/depot.ts --ui-only --engine-release <published version>
bun engine/scripts/depot.ts --ui-only --engine-run <Engine (Windows) run ID>
```

Every release the UI-only workflow drafts carries the engine archive, its SHA-256, manifest and symbols as assets: 198 MB and 81 MB for Chromium 156, under GitHub's 2 GiB asset limit. Release assets don't expire, so `--engine-release` works for as long as the release exists. The Windows engine workflow's drafts don't carry the engine yet, so the first UI-only release after a full build names that build's run with `--engine-run`, and its own draft then carries the engine. The workflow token can't read draft releases, so name an unpublished build's run with `--engine-run` too. Actions artifacts last 90 days, the most a public repository allows.

`engine-windows.yml` counts as an engine input, so any edit to it rules out every older engine. Make edits to it, such as moving its drafts to `draft-release.sh` or its browser checks to `--jobs auto`, in the same PR as an engine change that needs a full build anyway.

The dispatch is refused in these cases:

- The engine's commit and HEAD differ in an engine input. This is the `--compiled-in` comparison (`engine/` outside `engine/scripts/`, the scripts that build the tree, and `engine-windows.yml`) plus `build.ts`. C++ comment and whitespace edits don't count. Any change to `engine-windows.yml` or `build.ts` rules out every older engine, so the next release needs a full build.
- An engine run did not pass "Compile jaal sources and standalone headers" and "Build the engine" with the same `--args`, or its engine or symbols artifact is missing or expired.
- An engine release is a draft, lacks the engine assets, or its manifest's Chromium or ABI differs from HEAD.
- `docs/releases/<VERSION>.md` has no list items, a GitHub release for `VERSION` already exists, or the delta source shipped the same `VERSION` or lacks its update feed.

The workflow checks the engine again before the Rust build. `ui-release.ts` checks the archive against its SHA-256, every file against the manifest, the manifest's Chromium and ABI against `chromium.lock` and `jaal_engine.h`, and the engine inputs between the manifest's commit and HEAD.

The workflow runs on GitHub's `windows-2025` runner by default, which costs nothing for a public repository. `--runner depot-windows-2025-8` uses Depot at $0.032 a minute, a quarter of the 32-core rate. The UI build and the browser checks don't need 32 cores. The workflow runs the release suite (`checks.ts --suite release`: launch from the installer's handler, address bar, sidebar, AI thread, AI off, Settings, Library and restore) side by side with `--jobs auto`. On `windows-2025` it took 78 seconds. The whole suite runs only on full engine builds, since `check-import` reads a file from the Chromium checkout. Add `--daily` for the 30-minute daily-use check, which is off by default. Run it on the first release of a new engine. The engine workflow skips it unless `daily_check` is on, because its 32-core runner costs four times as much. By default the delta comes from the newest published release, since clients update from it, or from the engine's run or release before any is published. The delta source must be older than `VERSION`. Pass `--delta-from-run` or `--delta-from-release` to name another.

## PR browser checks

Helpers run their PR's Windows browser checks on Depot instead of queueing them on the laptop. Push the branch, then run `bun scripts/pr-checks.ts --pr <n> --checks <the checks the change affects>` from its worktree. It prints PASS, FLAKY or FAIL per check; [Running the browser checks](engine.md#running-the-browser-checks) has the options.

Until the Depot plan ends on Dec 11 the script uses `depot-windows-2025-8`. From Dec 11 it defaults to GitHub's free `windows-2025`, which takes about twice as long, mostly building the UI on 4 cores. After the plan ends, `--runner depot-windows-2025-8` costs money and needs the developer's go. These are single runs, not medians: Depot took 8.4 minutes with 2.8 building the UI (run 48439018839, $0.27). The free runner took 18.0 minutes with 11 building the UI and 3.4 installing the SDK that PR checks now skip (run 48414368438), so about 15 minutes is an estimate. A PR that changes the engine can't use it until a new engine is published.

## Blacksmith

The Windows release build needs about 60 GiB free; the workflow builds on the runner drive with the most room. Ask Blacksmith about more Windows storage if the preflight fails. To build the Windows daily driver, leave `preflight_only` off and use `windows-x64-release`. The workflow uploads the packages, installs the fallback ZIP, then runs the native checks against the copy installed by Velopack Setup.exe. It runs those checks one at a time on the runner desktop because Chromium's network service can fail to start on an inactive desktop. Builds from a branch leave their packages in Actions. A successful build from `main` creates a draft release.

The macOS workflow can also stage and ad-hoc sign the app with `-f package_app=true`. That mode requires the native UI library to export both entry points before the workflow downloads Chromium. The hosted sidebar and native browser checks still need the [Mac port](engine-mac.md).

## Widevine VMP signing on Windows

The Windows engine enables Widevine support and lets Chromium's component updater fetch the CDM into the browser's data directory. The first scheduled update starts about a minute after launch. Reload the player if it checked for Widevine before the download finished. Review Widevine licensing with Google before distributing a build that uses the CDM. [Google Widevine overview](https://developers.google.com/widevine/drm/overview)

Some services require Verified Media Path (VMP) before their license server will authorize playback. Castlabs reserves free EVS signing for its Electron releases. Custom Chromium builds like jaal need a commercial Third Party Labs (3PL) audit. [Castlabs EVS documentation](https://github.com/castlabs/electron-releases/wiki/EVS#3pl)

1. Contact `3pl@castlabs.com` for the custom Chromium audit. Give Castlabs the jaal repository, Chromium pin, and the intended Windows distribution. Complete the audit and accept the applicable agreements with Castlabs. [Castlabs Widevine certification](https://castlabs.com/security/widevine-certification/)
2. Install the EVS client with `python -m pip install castlabs-evs==1.3.3`. If you need an account, run `python -m castlabs_evs.account signup` and enter the code sent to your email. Give Castlabs the account name so it can enable 3PL access. Once enabled, run `python -m castlabs_evs.account reauth` to refresh your authorization. [EVS account and 3PL setup](https://github.com/castlabs/electron-releases/wiki/EVS)
3. In the repository's **Settings → Secrets and variables → Actions**, add `EVS_ACCOUNT_NAME` and `EVS_PASSWD` as repository secrets. Use the approved EVS account name and password.
4. Start **Engine (Windows)** by hand with `vmp_sign` checked. The CLI equivalent is `gh workflow run engine-windows.yml --repo jaal-browser/jaal -f vmp_sign=true`. The build enables CDM host verification, then uses `python -m castlabs_evs.vmp --no-ask sign --streaming <binary>` on `chrome.exe` and `chrome.dll`. If we Authenticode-sign those binaries in the future, do that before VMP signing. Keep `chrome.exe.sig` and `chrome.dll.sig` in the directory with `chrome.dll`. Both Windows installers carry those files. [EVS signing for custom builds](https://github.com/castlabs/electron-releases/wiki/EVS#signing-a-3pl-application)
5. Install the signed artifact in a test profile. In the Castlabs lab, select the Production backend and click **Load Content**. Check the log for `PLATFORM_SOFTWARE_VERIFIED`, then test an authorized stream on the service you want to support. [Castlabs VMP Lab](https://castlabs.github.io/wv-vmp-lab/)

## Artifacts

- `jaal-engine-<chromium>-<n>-<os>-<arch>` has the engine archive, SHA-256 and manifest. The manifest records source commits, ABI, args, UI library slot and per-file hashes.
- `jaal-ui-<n>-<os>-<arch>` has the UI library from the same commit. Windows also uploads PDBs with public symbols.
- `jaal-<VERSION>-windows-x64` contains the fallback app ZIP, checksum and `install.ps1`. Extract before running the installer.
- `jaal-updates-windows-x64` contains the Velopack installer and update feed. `build-log-<n>-<os>-<arch>` contains the build output.

For local packaging, use [package.ts](../engine/scripts/package.ts). On Windows `--ui <jaal_ui.dll>` includes the installer ZIP, and `--engine-dir <extracted engine archive>` packs the app from an earlier engine instead of a build folder. Bump [VERSION](../VERSION) with `bun run version:next` for each build people install. The Chromium pin is separate.

## Windows update feed

Velopack installs under `%LOCALAPPDATA%\jaal-browser`. The fallback ZIP uses `%LOCALAPPDATA%\jaal\Application`. Both use the profile at `%LOCALAPPDATA%\jaal\User Data`. Run the old ZIP's `install.ps1 -Uninstall` before switching to Velopack. The uninstall keeps the profile.

`jaal-launcher.exe` handles registration and starts Chromium. File and URL handlers point to the launcher in the install root so they survive an update. [pack-update.ts](../engine/scripts/pack-update.ts) reads `VERSION`, uses the `alpha` channel for prereleases and `stable` for final releases. Set `delta_from_run` to an earlier Windows workflow run on the same channel to seed a delta.

The default feed is [jaal's GitHub Releases](https://github.com/jaal-browser/jaal/releases). Set the repository variable `JAAL_UPDATE_URL` to bake in another HTTPS feed. A process environment value takes precedence. Use an absolute folder for a local feed or an empty value to disable remote checks.

After a successful Windows build, review the draft named for `VERSION` with its Velopack assets, fallback ZIP and checksum. Publish the draft only when approved. For an existing version, fetch the artifacts from Actions. Alpha Windows installers are unsigned.

To test updates locally, install the pinned packer with .NET SDK 10 and `dotnet tool install -g vpk --version 1.2.161`. Build `cargo build --release -p jaal-ui -p jaal-launcher -p jaal-cli` and use an [engine mirror](engine.md#running-the-browser-checks). With the desktop free and at least 3 GB available RAM, run `bun engine/scripts/acceptance-update.ts`. It installs two versions under a fake app identity, uses the restart control, verifies tab restore and uninstalls.
