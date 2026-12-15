# Start the Mac port

**Target an Apple Silicon Mac first.** Windows has a working browser. The first Mac milestone is to open the standalone UI with sample tabs. The full Mac browser still needs native work and testing. You can do the first milestone without Chromium, Depot, a signing account or a real profile.

## First contribution

Use native arm64 Bun, Git, stable Rust with Cargo, and Xcode with a selected macOS SDK. The preparation branch includes the current Windows Dev changes. Start here while those changes are under review.

```sh
git clone --branch mac/port-prep https://github.com/jaal-browser/jaal.git
cd jaal
git switch -c mac/ui-smoke
bun run mac:doctor
```

Resolve any reported problems, then run the mock in a logged-in Mac desktop session. This compiles Rust dependencies on the first run.

```sh
bun install --frozen-lockfile
bun run setup
mkdir -p target/profiles
profile="$(mktemp -d "$PWD/target/profiles/mac-ui.XXXXXX")" &&
  JAAL_UI_MOCK_PROFILE="$profile" JAAL_UI_SOUND=off \
  bun scripts/heavy.ts cargo run --locked -p jaal-ui --features mock --bin jaal-mock
```

Open the new tab composer, type a query, switch between Browser and Ask with Tab, then resize the window and quit. Check that the query survives each switch and that the sidebar stays usable. The mock uses sample data. It cannot verify page rendering, real sign-in or agent control.

**Report back** with `git rev-parse HEAD`, `sw_vers -productVersion`, `uname -m`, `xcrun --sdk macosx --show-sdk-version`, the doctor result and either a screenshot of the sample UI or the first compiler error. Remove personal paths and account details. If you hit a build error, keep the first PR focused on making this command work. Use a fork if you lack write access and target the preparation branch while it is open.

## Native browser work

Keep Chromium's launcher, Views window, AppKit loop and tab model. Reuse the Windows UI and engine interfaces. Split work at these boundaries so fixes to the composer, threads and browser services reach both systems.

| Already in the tree | Next proof on a Mac |
|---|---|
| [Chromium loader](../engine/src/jaal/main_delegate.cc) and [hello library](../crates/jaal-ui-hello/src/lib.rs) | Load the hello library in the browser process, check the ABI and exit cleanly. |
| [GPUI embedded startup](../third_party/gpui/src/platform/mac/platform.rs) and [Rust UI](../crates/jaal-ui/src/lib.rs) | Enable the Windows-only `jaal_ui_abi_major` and `jaal_ui_main` exports and their dependencies on Mac. Verify both symbols with `nm -gU target/release/libjaal_ui.dylib` after `bun run ui`. |
| [NSWindow handle](../engine/src/jaal/browser_window_mac.mm) and Rust's AppKit view handle | Attach one sidebar to a real Chromium window. Check input, resize, detach and close before tackling overlays. |
| [Mac package staging](../engine/scripts/package.ts) | Verify the app bundle on a fresh Mac. Check CLI, MCP, agent and password support separately before promising parity. |

## Port the engine and GPUI

- Check the [jaal engine layer](../engine/src/jaal) for remaining Aura, HWND and DWM dependencies. Add AppKit or Remote Cocoa dependencies to the Mac target as the adapter grows.
- Keep `views::WebView` and its native page view under Chromium. Attach GPUI's `NSView` to the browser's `NSWindow`. Start with a sidebar beside the page, then reuse the [shared overlay](engine.md#windows-overlays) views in a transparent GPUI host. Use AppKit points and the window's backing scale. Return `nil` from overlay hit testing over bare page pixels. Keep focus in the responder chain. Verify page blur and use an owned `NSPanel` where UI crosses the window edge. [Ardia's host view][window-host] and [Remote Cocoa patch][host-patch] show the embedding points.
- Keep Chromium in charge of `NSApp` and its delegate. Run embedded GPUI on the main thread and bridge activation, URL opens, Dock reopen and quit through Chromium's controller. Defer focus and geometry work that would re-enter GPUI. Use [Ardia's attached mode][gpui-mac] and [lifetime hooks][lifetime] as references.
- Keep the existing C function table and borrowed handle lifetimes. Implement Mac native handles, attach/update/detach, focus and window drag in the platform adapter. Recheck ABI sizes and the Rust wrapper on arm64.
- Reuse Chromium's tab, download, autocomplete, extension and prompt services. Verify AppKit popup anchors, modal sheets and default-browser registration. Add Mac import discovery under `~/Library/Application Support` with bundle IDs and Launch Services. Use fixture profiles and CSV for locked passwords.
- Review individual Ardia hunks for provenance before copying. Attribute Apache-2.0 excerpts and their exact source SHAs in [third_party/ardia/NOTICE](../third_party/ardia/NOTICE), with the required license and notices. Helium's patches and uBlock Origin are part of jaal under GPL-3.0; the [Helium plan](engine-helium.md) says which patches and how uBO loads on the Mac. [Ardia's NOTICE][notice]

## Prepare Chromium later

The [Mac workflow](../.github/workflows/engine-macos.yml) currently checks for macOS SDK 26.5, the Metal compiler and 120 GiB free for a new checkout and build. Chromium's [depot_tools](https://chromium.googlesource.com/chromium/tools/depot_tools.git) supplies `gclient` locally. It needs no paid Depot account. Set the paths for this shell, adjusting the tools path if needed.

```sh
export DEPOT_TOOLS="$HOME/depot_tools"
export PATH="$DEPOT_TOOLS:$PATH"
export JAAL_CHROMIUM_SRC="$HOME/jaal-chromium/src"
bun run mac:doctor --engine
```

The check reads local state only. Use a dedicated directory outside the repo. [Sync](../engine/scripts/sync.ts) writes `.gclient` next to `src` and downloads the [pinned Chromium revision](../engine/chromium.lock) and dependencies. Never point it at another project's checkout.

When ready for that download, run `bun engine/scripts/sync.ts` and repeat the engine check. For the first native compile, run `bun engine/scripts/build.ts --compile-check`. It applies the patches and checks the selected objects without linking Chrome. The [development configuration](../engine/args/macos-arm64-dev.gn) uses `out/macos-arm64-dev`. A full local build uses the same command without `--compile-check`. Record the first failing source and compiler diagnostic, or the resulting commit and output path.

## Package after native checks

For a release candidate use [macos-arm64-release.gn](../engine/args/macos-arm64-release.gn), which uses PGO without ThinLTO. Any paid [Depot build](depot.md) needs the developer's go. [package.ts](../engine/scripts/package.ts) stages `jaal.app/Contents/Frameworks/libjaal_ui.dylib` and checks its architecture and exports. Verify permissions, symlinks and library loading after extracting the archive.

Choose the bundle ID and Safe Storage service and account before storing tester data. Distribute an ad-hoc-signed tester ZIP with the Chromium sandbox enabled. Sign nested code before the outer bundle, keep helper entitlements, and verify the final app with `codesign --verify --deep --strict`. Check Gatekeeper on a fresh download. For Velopack, use a separate arm64 Mac channel in the same GitHub Releases feed and verify the app and helper signatures after packaging.

## Acceptance gates

Run in a logged-in WindowServer session with temporary profiles under `target/profiles/`. Keep other apps in the foreground for background checks. Track each process PID and quit all apps the check starts.

| Gate | Evidence |
|---|---|
| Stock Chromium and build wiring | Build at the lock, load a local page with the sandbox on, exit cleanly, then show that jaal's apply and check scripts agree. |
| Hello UI and lifecycle | Adapt [M1](../engine/scripts/acceptance.ts). Open one window and tab. Missing and wrong-ABI dylibs fail before profile creation. Helpers skip the UI dylib. Check beforeunload, Cmd+Q and reopen from the Dock. |
| Hosted GPUI | Adapt [M2](../engine/scripts/acceptance-m2.ts). Verify real page, sidebar and overlay input, keyboard focus, resize, Retina layout, fullscreen, native prompts, file pickers, VoiceOver and IME. Inspect screenshots. |
| Browser and setup | Run the Mac equivalents of the [Windows checks](engine.md#running-the-browser-checks). Cover restore, crash recovery, extension popups, import from fake data, and cold and warm OS URL opens. |
| Tester package | Verify a fresh install and update, restarted session, existing passwords and cookies, and a Web Store extension. Run Windows checks after shared changes. |

Confirm the minimum macOS release on the hardware used for the alpha. Decide any tester exceptions for the updater, extension native messaging and mixed-display checks before distribution.

[lifetime]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_lifetime.mm
[gpui-mac]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_macos/src/platform.rs
[window-host]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_window_host.mm
[host-patch]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-window-hosted-mac.patch
[notice]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/NOTICE
