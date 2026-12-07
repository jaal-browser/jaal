# Building the engine in GitHub Actions

The [Windows](../.github/workflows/engine-windows.yml) and [macOS](../.github/workflows/engine-macos.yml) workflows run only on `workflow_dispatch`. Get the developer's go before each paid run. The Mac workflow is build wiring for the [Mac port](engine-mac.md). The jaal layer still has Windows-only dependencies.

## One-time setup

1. In Depot, open **GitHub Actions → Connect to GitHub**. Install the [Depot Managed Runners app](https://github.com/apps/depot-managed-runners) on `jaal-browser` with access to `jaal`. [Depot quickstart](https://depot.dev/docs/github-actions/quickstart)
2. In GitHub's runner group settings, allow this public repository and both workflows. Require approval for all outside-collaborator fork workflows so they cannot start paid jobs. [Depot runner setup](https://depot.dev/docs/github-actions/overview)
3. Set a cache retention and size limit in Depot. Check [runner sizes](https://depot.dev/docs/github-actions/runner-types) and [pricing](https://depot.dev/pricing) before choosing a runner.
4. Use the workflows on `main`. GitHub provides the default token and the Windows release job has permission to create drafts.

## Start a build

Pick the engine workflow in GitHub Actions and choose **Run workflow**, or run one of these after approval.

```sh
gh workflow run engine-windows.yml -f args=windows-x64-official -f runner=depot-windows-2025-64
gh workflow run engine-macos.yml -f args=macos-arm64-release
```

The Windows workflow also accepts `windows-x64-release` and the 32-core Windows runner. The Mac workflow uses the Apple Silicon runner, selects Xcode, and defaults to `macos-arm64-release`. The official GN files add ThinLTO. Keep ThinLTO off for the first Mac build. See the workflow files for inputs.

The workflows build the Rust UI, sync Chromium at [the locked commit](../engine/chromium.lock) with Chrome and V8 PGO data, apply and check the patch series, then build and package the engine. They cache the Chromium checkout by commit and the build folder by commit and args. Leave `reuse_out` on for an incremental build. Windows installs the required Visual Studio and SDK if the image lacks them. The Mac job fetches the Metal toolchain if missing.

Download the build log even when a run fails. Check the selected toolchain and available disk space before retrying a cold build. If Mac build logs fail in `//jaal`, check the platform guards and bundle work in the [Mac port plan](engine-mac.md).

## Blacksmith

Install the [Blacksmith GitHub App](https://app.blacksmith.sh) for `jaal-browser/jaal`. Start with a runner preflight to measure actual free space before downloading Chromium.

```sh
gh workflow run engine-windows.yml -f runner=blacksmith-32vcpu-windows-2025 -f preflight_only=true
gh workflow run engine-macos.yml -f runner=blacksmith-12vcpu-macos-26 -f preflight_only=true
```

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

For local packaging, use [package.ts](../engine/scripts/package.ts). On Windows `--ui <jaal_ui.dll>` includes the installer ZIP. Bump [VERSION](../VERSION) for each build people install. The Chromium pin is separate.

## Windows update feed

Velopack installs under `%LOCALAPPDATA%\jaal-browser`. The fallback ZIP uses `%LOCALAPPDATA%\jaal\Application`. Both use the profile at `%LOCALAPPDATA%\jaal\User Data`. Run the old ZIP's `install.ps1 -Uninstall` before switching to Velopack. The uninstall keeps the profile.

`jaal-launcher.exe` handles registration and starts Chromium. File and URL handlers point to the launcher in the install root so they survive an update. [pack-update.ts](../engine/scripts/pack-update.ts) reads `VERSION`, uses the `alpha` channel for prereleases and `stable` for final releases. Set `delta_from_run` to an earlier Windows workflow run on the same channel to seed a delta.

The default feed is [jaal's GitHub Releases](https://github.com/jaal-browser/jaal/releases). Set the repository variable `JAAL_UPDATE_URL` to bake in another HTTPS feed. A process environment value takes precedence. Use an absolute folder for a local feed or an empty value to disable remote checks.

After a successful Windows build, review the draft named for `VERSION` with its Velopack assets, fallback ZIP and checksum. Publish the draft only when approved. For an existing version, fetch the artifacts from Actions. Alpha Windows installers are unsigned.

To test updates locally, install the pinned packer with .NET SDK 10 and `dotnet tool install -g vpk --version 1.2.161`. Build `cargo build --release -p jaal-ui -p jaal-launcher` and use an [engine mirror](engine.md#running-the-browser-checks). With the desktop free and at least 3 GB available RAM, run `bun engine/scripts/acceptance-update.ts`. It installs two versions under a fake app identity, uses the restart control, verifies tab restore and uninstalls.
