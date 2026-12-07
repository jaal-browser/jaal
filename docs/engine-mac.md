# Mac port for the alpha

Target Apple Silicon. Keep Chromium's launcher, Views window, AppKit loop and tab model. Load `libjaal_ui.dylib` in the Chromium browser process and start GPUI on the main thread after the ABI check. The Mac engine path still needs implementation and a native build.

## Port the engine and GPUI

- Move Aura, HWND and DWM code behind Windows guards in [the jaal engine layer](../engine/src/jaal). In the Mac GN target, add an Objective-C++ window adapter and AppKit/Remote Cocoa dependencies. Fix the main delegate patch so the jaal include is visible on Mac.
- Keep `views::WebView` and its native page view under Chromium. Attach GPUI's `NSView` to the browser's `NSWindow`. Start with a sidebar beside the page, then reuse the [shared overlay](engine.md#windows-overlays) views in a transparent GPUI host. Use AppKit points and the window's backing scale. Return `nil` from overlay hit testing over bare page pixels. Keep focus in the responder chain. Verify page blur and use an owned `NSPanel` where UI crosses the window edge. [Ardia's host view][window-host] and [Remote Cocoa patch][host-patch] show the embedding points.
- Keep Chromium in charge of `NSApp` and its delegate. Port GPUI's attached-mode startup and bridge activation, URL opens, Dock reopen and quit through Chromium's controller. Defer focus and geometry work that would re-enter GPUI. Use [Ardia's attached mode][gpui-mac] and [lifetime hooks][lifetime] as references.
- Keep the existing C function table and borrowed handle lifetimes. Implement Mac native handles, attach/update/detach, focus and window drag in the platform adapter. Recheck ABI sizes and the Rust wrapper on arm64.
- Reuse Chromium's tab, download, autocomplete, extension and prompt services. Verify AppKit popup anchors, modal sheets and default-browser registration. Add Mac import discovery under `~/Library/Application Support` with bundle IDs and Launch Services. Use fixture profiles and CSV for locked passwords.
- Review individual Ardia hunks for provenance before copying. Attribute Apache-2.0 excerpts and their exact source SHAs in [third_party/ardia/NOTICE](../third_party/ardia/NOTICE), with the required license and notices. Helium's patches and uBlock Origin are part of jaal under GPL-3.0; the [Helium plan](engine-helium.md) says which patches and how uBO loads on the Mac. [Ardia's NOTICE][notice]

## Build and package

Use the Mac mini for a persistent Chromium checkout if it has space for Xcode, sources and build outputs. Set `JAAL_CHROMIUM_SRC` to a checkout outside this repo and put `depot_tools` on PATH. Use Xcode with the pinned Chromium SDK and Metal compiler. Start with stock Chromium at [the lock](../engine/chromium.lock). For a release candidate, use [macos-arm64-release.gn](../engine/args/macos-arm64-release.gn), which uses PGO without ThinLTO. Any paid [Depot build](depot.md) needs the developer's go.

Once the port builds, use `cargo build --locked --release -p jaal-ui --target aarch64-apple-darwin` for the UI. Stage it as `jaal.app/Contents/Frameworks/libjaal_ui.dylib` beside Chromium's framework and helpers. Resolve it from the bundle's absolute Frameworks directory. Update [package.ts](../engine/scripts/package.ts) to record the dylib slot and stage an installable Mac app. Preserve permissions and symlinks and verify the archive after extraction.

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
