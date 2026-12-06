# Building the engine on Depot

Two GitHub Actions workflows build the engine on Depot's runners: `.github/workflows/engine-windows.yml` for `windows-x64` and `.github/workflows/engine-macos.yml` for `macos-arm64`. Each one fetches Chromium at `engine/chromium.lock`'s commit, runs `apply.ts` and `check.ts`, builds with an `engine/args` file, builds the UI library, packs the archive `docs/engine.md` › Build and ship describes, and uploads it as a workflow artifact.

Both start only by hand (`workflow_dispatch`). Nothing runs on push or on a pull request, because a cloud build costs money and needs the developer's go (AGENTS.md › Safety). Keep it that way.

The Mac build fails today. The Mac port of `//jaal` isn't done; see [What fails](#what-fails).

## One-time setup

1. **Move the repo into a GitHub organization.** `kausthubh-coder/jaal` belongs to a personal account, and Depot's runners only serve repositories owned by an organization ("Due to a GitHub limitation, Depot GitHub Actions runners only support repositories owned by GitHub organizations", [overview][depot-overview]). A free organization works. Transfer the repo (Settings › General › Transfer ownership) and update local remotes afterwards.
2. **Make a Depot organization** at depot.dev and pick a plan ([pricing][depot-pricing]). You need the owner role in it to connect GitHub.
3. **Connect GitHub.** In the Depot dashboard, open GitHub Actions › Connect to GitHub, and install the Depot app on the organization from step 1, with access to `jaal` ([quickstart][depot-quickstart]).
4. **Let the runners serve this repo.** The repo is public, so in the GitHub organization go to Settings › Actions › Runner groups › Default and tick "Allow public repositories". On the same page, check that the allowed repositories include `jaal` and that "Selected workflows" doesn't filter these two out ([quickstart][depot-quickstart], [troubleshooting][depot-troubleshooting]).
5. **Stop strangers from spending your minutes.** Depot registers its runners in the organization's default runner group ([overview][depot-overview]), and any workflow file can ask for a `depot-*` label, including one in a pull request from a fork. In the repo, Settings › Actions › General › "Fork pull request workflows from outside collaborators", choose "Require approval for all outside collaborators".
6. **Cap the cache.** In Depot's organization settings, set the cache retention (7, 14 or 30 days) and a size limit (25 to 500 GB). The default is 14 days and no limit ([cache integration][depot-cache-gha]). Each build saves a new build-folder entry of tens of GB, so a cap of 200 to 300 GB keeps storage bounded.
7. **Merge the workflows to `main`.** GitHub only lists and starts a `workflow_dispatch` workflow that exists on the default branch.

No extra secrets are needed. GitHub provides the default `GITHUB_TOKEN` for each job. The Windows release job can create drafts, and Depot's GitHub app handles the runners.

## Start a build

From the Actions tab: pick "Engine (Windows, Depot)" or "Engine (macOS, Depot)", then Run workflow. Or from a shell:

```
gh workflow run engine-windows.yml -f args=windows-x64-official -f runner=depot-windows-2025-64
gh workflow run engine-macos.yml -f args=macos-arm64-release
```

Inputs:

| Input | Windows | macOS | What it does |
|---|---|---|---|
| `args` | `windows-x64-official` (default) or `windows-x64-release` | `macos-arm64-release` (default) or `macos-arm64-official` | The file in `engine/args`. The `-official` files add ThinLTO |
| `runner` | `depot-windows-2025-64` (default) or `-32` | always `depot-macos-26` | Runner size |
| `xcode` | | `26.6` | Xcode on the runner. Chromium 156 wants the macOS 26.5 SDK (`build/config/mac/mac_sdk.gni:51`), which Xcode 26.5 and 26.6 have |
| `n` | | | The build number in the archive name. Empty means the run number |
| `reuse_out` | on | on | Start from the last cached build folder for this Chromium commit and args file |
| `delta_from_run` | optional | | Earlier Windows workflow run whose update artifact provides the base package for a delta |

A run uploads these artifacts:

- Windows: `jaal-<VERSION>-windows-x64`, the app to install: a `.zip` and its `.sha256`. Unzip it and run `install.ps1` (right-click › Run with PowerShell). It copies jaal to `%LOCALAPPDATA%\jaal\Application` and adds Start menu and desktop shortcuts that use jaal's own profile, `%LOCALAPPDATA%\jaal\User Data`. `VERSION` at the repo's root names it.
- Windows: `jaal-updates-windows-x64`, the Velopack installer and feed. The ZIP above is available as a manual-install fallback.
- `jaal-engine-<chromium>-<n>-<os>-<arch>`: the `.tar.gz`, its `.sha256`, and `manifest.json` (Chromium version and commit, jaal commit, ABI, GN args, the UI library's slot, files the build didn't make, and a SHA-256 per file). The archive leaves the UI library out, as the plan says; the manifest names its slot.
- Windows also uploads `...-symbols`: the PDBs. At `symbol_level = 0` they hold public symbols only.
- `jaal-ui-<n>-<os>-<arch>`: `jaal_ui.dll` or `libjaal_ui.dylib` from the same commit.
- `build-log-<n>-<os>-<arch>`: `build.ts`'s log, uploaded even when the build fails.

## Windows update feed

The installer puts the app under `%LOCALAPPDATA%\jaal-browser`. It opens the same profile as the ZIP install, `%LOCALAPPDATA%\jaal\User Data`. To remove an older ZIP installation, run its `install.ps1 -Uninstall` before running the new Setup.exe. Both installers keep the profile.

Velopack creates the Desktop and Start menu shortcuts. Its hooks run in `jaal-launcher.exe`, which registers the browser in Windows Default Apps and starts Chromium with the jaal profile. Registered file and URL handlers use the launcher in the install root, so they keep working when an update replaces the app files.

`pack-update.ts` reads `VERSION` and writes the installer, full package and release index. Prereleases use the `alpha` feed. Final versions use `stable`. Reuse the previous release's feed folder to generate a delta, or set `delta_from_run` in Depot to seed it from a previous run on the same channel.

The default feed is [jaal's GitHub Releases](https://github.com/kausthubh-coder/jaal/releases). Installed copies read public releases without a token. The repository variable `JAAL_UPDATE_URL` can bake a different HTTPS feed into a build. A process environment value takes precedence. Set it to an absolute folder for local testing or to an empty string to disable remote checks.

After a successful Windows build, the workflow creates a draft release named for `VERSION` with the Velopack assets, fallback ZIP, and ZIP checksum. Review the draft in GitHub Releases and publish it there. If a release already exists for that version, the build artifacts stay available for review in Actions.

Windows installers are unsigned for now. Microsoft Defender SmartScreen may warn that the installer is unrecognized or show an unknown publisher. [Microsoft's SmartScreen documentation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)

## What a run does

1. Reads `engine/chromium.lock`.
2. Windows: picks a drive with at least 120 GB free, sets Git's line endings for Chromium, adds a Defender exclusion, and installs Visual Studio 2026 Build Tools and Windows SDK 10.0.28000 with its Debugging Tools. Chromium 156 requires those (`docs/windows_build_instructions.md` in the checkout), and GitHub's Windows Server 2025 image, which Depot follows ([runner types][depot-runner-types]), has Visual Studio 2022 17.14 and SDK 10.0.26100 ([image readme][gh-win2025]). The step skips an install that's already there. macOS: selects Xcode and downloads the Metal toolchain if `xcrun metal` is missing.
3. Clones depot_tools.
4. Builds the UI library (`cargo build -p jaal-ui --release`). On the Mac a failure here is reported and the run goes on.
5. Restores the Chromium checkout from the cache, keyed by Chromium commit. On a miss, `engine/scripts/sync.ts` fetches the locked tag one commit deep, runs `gclient sync --no-history` with `checkout_pgo_profiles`, runs the hooks, and downloads V8's builtins PGO profiles. The workflow then saves the checkout, before `apply.ts` changes it, so every jaal change reuses one entry.
6. Restores the last build folder for this commit and args file.
7. `apply.ts`, `check.ts`, then `build.ts --args <file> --out <file> --jobs <cores>`.
8. Saves the build folder, whether the build passed or failed.
9. `engine/scripts/package.ts` makes the archive; the workflow uploads it.

The engine scripts run the same way on a laptop: `bun engine/scripts/sync.ts` with `JAAL_CHROMIUM_SRC` pointing at an empty folder makes a checkout, and `bun engine/scripts/package.ts --out Daily --os windows --arch x64 --n 1 --dest dist` packs the laptop's day-to-day build.

## Runners

| Label | CPUs | Memory | Disk | Price per minute | Minutes multiplier |
|---|---|---|---|---|---|
| `depot-windows-2025-64` | 64 | 256 GB | 250 GB | $0.256 | 64x |
| `depot-windows-2025-32` | 32 | 128 GB | 200 GB | $0.128 | 32x |
| `depot-macos-26` | 9 (M4) | 17 GB | 400 GB | $0.08 | not listed |

Source: [runner types][depot-runner-types]. Depot keeps one core and 5 GB for the Mac host, and its Mac capacity "is not fully elastic", so Mac jobs can queue at busy times. The Developer plan ($20 a month) includes 2,000 runner minutes and the Startup plan ($200) 20,000; extra minutes are $0.006 for the base Linux runner, and cache storage is $0.20 per GB-month past 25 GB or 250 GB ([pricing][depot-pricing]). The pages don't say how the multiplier and the listed per-minute price combine. Read literally, one hour on the 64-core Windows runner uses 3,840 included minutes, which is most of the Developer plan's month.

Depot Cache stands in for the GitHub Actions cache API automatically, at up to 1,000 MiB/s ([overview][depot-overview], [cache integration][depot-cache-gha]). Its Bazel endpoint is an HTTPS remote cache ([Bazel][depot-bazel]). None of Depot's pages mention remote execution or Chromium's build tool, Siso, which needs a Remote Execution API server ([Siso tips][siso-tips]). So the build runs locally on the runner, and Depot speeds it up through runner size and the cache of the checkout and build folder.

## Cost and time

These are estimates, not measurements. No build has run on Depot. They scale the laptop's one data point: a dev build of Chromium 156 took about 5 h 40 min on 16 threads, and the `--no-history` fetch took 15 minutes for 29 GB, with source plus output at about 46 GB (`bakeoff/results/2026-11-09-m0-windows.md`). An official build compiles with PGO and links with ThinLTO, which is slower than a dev build.

| Build | Setup (toolchain, depot_tools, fetch or restore, save) | Build | Total | Cost at the listed price |
|---|---|---|---|---|
| Windows, 64 cores, cold | 1 to 1.5 h | 2.5 to 4 h | 3.5 to 5.5 h | $55 to $85 |
| Windows, 64 cores, warm (`//jaal` changed) | 0.7 to 1 h | 0.3 to 0.75 h | 1 to 1.75 h | $15 to $27 |
| Windows, 32 cores, cold | 1 to 1.5 h | 4.5 to 7 h | 5.5 to 8.5 h | $42 to $65 |
| Mac, cold | 1 to 1.5 h | 4 to 7 h | 5 to 8.5 h | $24 to $41 |
| Mac, warm (after the port) | 0.5 to 0.75 h | 0.3 to 0.75 h | 0.8 to 1.5 h | $4 to $7 |

"Cold" means no cached checkout or build folder: the first run, and the first run after `chromium.lock` moves. "Warm" means both caches hit and the change touches `//jaal` or a patch to a file few others include; a patch to a widely included header rebuilds much more. The Windows setup stays near an hour even when warm, because the runner installs Visual Studio 2026 and the SDK every time. When Depot offers an image with Visual Studio 2026 (GitHub already lists a `windows-2025-vs2026` label), that step finds it and skips the install.

Cache storage adds about 25 GB per OS for the checkout and 20 to 40 GB per build folder entry, at $0.20 per GB-month past the plan's included storage.

The first Mac run will fail at `//jaal`, but `build.ts` keeps going past errors (`-k 0`), so it compiles the rest of Chromium and saves that build folder. Its cost is about a cold run's, and the port's first run then starts warm.

## What fails

### The Mac build, at `//jaal`

`engine/src/jaal` is Windows code today. Read from the code, not from a build, these break the Mac build:

1. `engine/patches/jaal/chrome-main-jaal-delegate.patch` adds `#include "jaal/main_delegate.h"` inside `chrome/app/chrome_main.cc`'s `#if BUILDFLAG(IS_WIN)` block (line 59 in the patched file), but uses `jaal::JaalMainDelegate` on every OS. On the Mac `jaal` is undeclared and `chrome_main.cc` doesn't compile.
2. `engine/src/jaal/BUILD.gn` depends on `//ui/aura`, and `browser_window.cc:44` includes `ui/aura/window.h` on every OS. The Mac doesn't use aura (`use_aura = is_win || is_linux || is_chromeos || is_fuchsia` in `build/config/ui.gni`), so expect errors in `//ui/aura` itself or in that include.
3. `browser_window.cc:679` calls `widget_->GetNativeWindow()->AddPreTargetHandler(this)`, an aura call. On the Mac `gfx::NativeWindow` wraps an `NSWindow`.
4. `main_delegate.cc` names `libjaal_ui.dylib` for the Mac, but where it sits inside the bundle isn't decided ("The Mac path inside the framework comes with the Mac build"). `package.ts` writes the slot as undecided in the manifest.
5. The rest compiles to stubs on the Mac: the view calls (`AttachView`, `UpdateView`, `DetachView`) and the native window handle return `JAAL_ERR_UNSUPPORTED`, and the window paint, message filter and child-window placement are inside `IS_WIN` blocks.

The patches that change Windows-only files (`background-windows-never-activate.patch` in `ui/views/win`, and the `.ico` in `app-icon-jaal.patch`) don't affect the Mac build; the Mac app keeps Chromium's icon until the port adds one.

`jaal-ui` guards its Windows calls with `cfg(windows)` and may build on the Mac. That is untested.

### Untried, and could fail on the first run

- Installing Visual Studio 2026 Build Tools (`https://aka.ms/vs/stable/vs_buildtools.exe`, from [Microsoft's command-line install page][vs-cli]) and Windows SDK 10.0.28000.2957 (`https://go.microsoft.com/fwlink/?linkid=2382519`, from [the SDK downloads page][winsdk]) unattended on Depot's image. Microsoft can repoint either link. Chromium also needs the DIA SDK's `msdia140.dll` from the Visual Studio install (`build/vs_toolchain.py`), which this run hasn't confirmed the Build Tools include.
- The cache round trip of a checkout this size: tar and zstd over about a million files on Windows may take longer than the estimate above, and on Windows the workflow keeps the checkout on the workspace's drive because `actions/cache` across drives is untested here.
- Disk. The workflows stop early if less than 120 GB is free. The 64-core Windows runner's 250 GB disk also holds the image, and nobody has measured what's left.
- Job length. Depot's pages state no maximum job duration. The workflows set `timeout-minutes` to 720 (Windows) and 960 (Mac). If Depot enforces a shorter limit, a cold Mac build can hit it.
- ThinLTO on the Mac (`macos-arm64-official.gn`): the final link may not fit in 17 GB of memory. The default Mac args file leaves ThinLTO off for that reason.
- Full symbols. All the Depot args files set `symbol_level = 0` until a run shows how much disk the build uses. The plan wants symbols in a separate archive; today that archive has the PDBs' public symbols only, and the Mac has none.

## Sources

- [Depot runner types][depot-runner-types]
- [Depot GitHub Actions overview][depot-overview]
- [Depot quickstart][depot-quickstart]
- [Depot troubleshooting][depot-troubleshooting]
- [Depot pricing][depot-pricing]
- [Depot Cache with GitHub Actions][depot-cache-gha]
- [Depot Cache with Bazel][depot-bazel]
- [GitHub's Windows Server 2025 image][gh-win2025]
- [GitHub's macOS 26 arm64 image][gh-mac26]
- [Visual Studio command-line install][vs-cli]
- [Windows SDK downloads][winsdk]
- [Chromium's Siso tips][siso-tips]

[depot-runner-types]: https://depot.dev/docs/github-actions/runner-types
[depot-overview]: https://depot.dev/docs/github-actions/overview
[depot-quickstart]: https://depot.dev/docs/github-actions/quickstart
[depot-troubleshooting]: https://depot.dev/docs/github-actions/troubleshooting
[depot-pricing]: https://depot.dev/pricing
[depot-cache-gha]: https://depot.dev/docs/cache/integrations/github-actions
[depot-bazel]: https://depot.dev/docs/cache/integrations/bazel
[gh-win2025]: https://github.com/actions/runner-images/blob/main/images/windows/Windows2025-Readme.md
[gh-mac26]: https://github.com/actions/runner-images/blob/main/images/macos/macos-26-arm64-Readme.md
[vs-cli]: https://learn.microsoft.com/en-us/visualstudio/install/use-command-line-parameters-to-install-visual-studio
[winsdk]: https://learn.microsoft.com/en-us/windows/apps/windows-sdk/downloads
[siso-tips]: https://chromium.googlesource.com/chromium/src/+/main/docs/siso_tips.md
