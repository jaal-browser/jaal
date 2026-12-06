# Mac port for the jaal alpha

Build the alpha for Apple Silicon and Windows. Keep Chromium in charge of the Mac process, window and tabs. Port Ardia's AppKit integration to jaal's existing Views window and C API, then check the packaged app on the Mac mini. For this alpha, use ad-hoc signatures and treat the Mac download as a tester build.

This plan is based on jaal `4c94a36c3a52aabef6db098b26f7a6c2b457531d` (Chromium `156.0.8078.88`, ABI 1.13) and Ardia `40d77a2b050a7367ddbc5edd3743ee8c9907ae3f` (Chromium `158.0.8127.107`). The memory changes were inspected separately at `e53581b1ff733f94fbbca1837cbeacb024989955`. The December alpha brief updates the Windows-first ordering and the blanket Ardia license assumption in the earlier engine plan. This is source inspection. Build and runtime checks below are acceptance criteria. [jaal engine plan](engine.md) · [jaal lock](../engine/chromium.lock) · [Ardia tree][ardia] · [Ardia pin][pin] · [Memory changes][memory]

## How Ardia gets pixels on screen

1. Finder starts the Rust `Ardia.app/Contents/MacOS/ardia` executable. `crates/ardia-app/src/main.rs` calls the app runner, and `boot.rs` selects Chromium for the normal Mac app. The Mac executable contains the Rust UI and the Objective-C++ bridge that `crates/ardia-engine/build.rs` compiles. Linux and Windows have engine-hosted UI library entry points. The shipped Mac entry point runs in the opposite loading direction from jaal's Windows entry point. [Main][main] · [Boot][boot] · [Architecture guide][architecture] · [Bridge build][bridge-build]
2. `MacEngine::load` runs on the main thread, locates the bundled `Chromium Framework.framework`, checks its exports and installs the C event sink. `loader.rs` opens the framework with `RTLD_LAZY | RTLD_LOCAL | RTLD_FIRST`. The normal bundle also has a weak dylib load command so dyld can load the framework at process start. The common `//chrome/browser/ardia` layer exports `ac_engine_call`, `ac_engine_set_event_sink` and individual `ac_*` services. Mac startup and hosted-window operations also use the `ArdiaCoreEngine` Objective-C API through `crates/ardia-engine/src/macos/bridge.mm`. [Mac engine][mac-engine] · [Loader][loader] · [App build][app-build] · [C exports][ac-api] · [Mac bridge][bridge] · [API spec][api]
3. In `boot.rs`, `chromium::run` installs the input routes, AppKit event bridge and profile-acquired callback before calling `engine.launch`. The bridge calls `[ArdiaCoreEngine runWithArgc:argv:delegate:]`, which installs the browser delegate and enters Chromium's `ChromeMain`. The framework also exports `ArdiaCoreMain` for helper entry. `engine/ardiacore/apply.sh` wires `//ardia/core` into the framework and substitutes `ACMainDelegate`. The common layer's Mac export-list dependency comes from `chromium-ardia-layer.patch`. [Boot][boot] · [Bridge][bridge] · [ArdiaCore entry][core-entry] · [Mac layer hooks][core-apply] · [C export hook][ardia-layer]
4. Chromium owns `BrowserCrApplication`, `NSApp` and the main loop. `ACMainDelegate::PreSandboxStartup` installs overrides for the browser process. `ac_lifetime.mm` substitutes `ACAppControllerStandIn` for `AppController.sharedController`, and routes termination through the engine. Read it with `ac_app_urls.mm` and `crates/ardia-engine/src/macos/platform.rs` for open URLs, activation and reopen. The profile hook runs after Chromium holds the process singleton and before the Rust app starts its profile writers. `ACBrowserMainExtraParts` takes a keep-alive and posts `OnEngineStarted` from `PostBrowserStart`. [Main delegate][delegate] · [AppController][lifetime] · [URLs][app-urls] · [App events][platform] · [Profile hook][profile-hook]
5. The started event wakes `Boot::tick` on the main queue. It retains the GPUI application handle from `attached_macos_application().run_embedded(...)` and installs the hosted shell. `MacPlatform::new_attached` and `run_attached` require an existing `NSApp`. GPUI retains its own delegate object, stores its platform pointer there and invokes its finish-launch hooks without replacing Chromium's application delegate or running another AppKit loop. [Boot][boot] · [GPUI platform adapter][gpui-platform] · [Mac attached mode][gpui-mac]
6. On a normal first browser-window open, `reconcile.rs` asks the Mac engine to create a window and retains its `NSWindow` and host `NSView`. The bridge reaches `ardiacore_window.mm` and `ac_window_host.mm`. Chromium creates a Views widget, adds a host view to its content view and registers that host with `BridgedContentView`. `shell.rs` hands the pair to GPUI as an external window. `window/hosted.rs` attaches to the host and observes window changes. A conditional Remote Cocoa patch gives the host view the first hit test and provides an accessibility entry point. [Reconcile][reconcile] · [Window API][core-window] · [Window host][window-host] · [Shell][shell] · [Hosted GPUI view][gpui-host] · [Remote Cocoa patch][host-patch]
7. On Mac, Ardia passes Chromium's tab `NSView` to GPUI as a native view in the scene. GPUI places the view in a clipped AppKit container and Metal erases the matching area in its rendered layer. That exposes the native page and leaves GPUI elements above it where the scene puts them. The renderer accounts for rounded clips and opacity, and the Mac window code coordinates native-view layout with presentation. For jaal's first window, keep the existing `views::WebView` in the engine and place the GPUI sidebar beside it. At M2, test a full-client transparent GPUI host with the GPUI hit regions and return `nil` over bare page pixels, as in the current overlay proposal. The native-view erase is a reference if the scene paints a backdrop across the page. [Tab host][window-tabs] · [GPUI browser view][ui-window] · [Native-view layout and input][native-views] · [Mac window presentation][gpui-window] · [Metal erase][metal] · [jaal overlay proposal](engine.md#mac-mapping)

### Patch and license boundaries

Ardia's [engine guide][engine-guide], [build spec][build-spec], [Windows build spec][win-spec] and [CI spec][ci-spec] describe separate platform build paths. In the pinned [series][series], the Mac selector takes 27 explicitly `mac` patches and 81 unqualified patches, plus the `engine/chromium` and `engine/ardiacore` layers. This count follows `series.py` and excludes the separate Helium base step. The Linux selectors and Linux layers are out of that Mac path. The Windows tooling has its own path.

| Provenance | Treatment for jaal |
| --- | --- |
| Ardia-authored Mac integration | Candidate Apache-2.0 excerpts include the host-view registration and first hit test, AppController and event routing pieces, and Mac platform helpers below. Review the individual hunk before copying. Port against Chromium 156 with jaal's own names and lifecycle. |
| Shared Chromium patches and changes written against Helium | Inspect for the relevant behavior only. Review `chromium-window-hosted.patch`, `chromium-window-hosted-mac.patch`, `chromium-profile-acquired-hook.patch`, `chromium-session-ending-hook.patch`, `chromium-background-instance-no-default-handlers.patch`, and the Safe Storage patches against stock Chromium 156. Wire jaal's own hooks. Each patch is applied to the tree left by preceding steps in Ardia. |
| Helium and uBlock Origin | Exclude `engine/patches/build/03-helium.py` and the series it loads, every `chromium-helium-*.patch`, and all uBlock Origin code and packaging, including `packages/ardiacore/scripts/ubo.sh`. No Ardia patch bundle or prebuilt framework ships in jaal. |
| Other upstream code | CEF carryover and ungoogled-chromium patches have their own provenance. For example `chromium-ungoogled-disable-default-extensions.patch` identifies BSD-3-Clause source. Ardia's CEF carryover is likewise separately attributed in its NOTICE. The vendored GPUI tree carries Zed's license. Port independently where provenance or base dependencies are unclear. |

For the first implementation PR that copies Ardia material, add `third_party/ardia/NOTICE` with the copyright © 2026 Mantra Patel, the Apache-2.0 license and notice material, the exact source paths and SHAs, and a record of changes. Preserve upstream notices for GPUI and any Chromium material. This document cites upstream source. [Ardia NOTICE][notice] · [Apache license][apache] · [GPUI license][gpui-license] · [Patch selector][selector] · [CEF carryover][cef] · [ungoogled example][ungoogled]

## File-by-file port map

“As-is” means the source has no port-specific change identified. It still needs compilation and a browser check. “Adapt” means use the named reference and write the jaal integration. Apache candidates are called out where a small sourced excerpt is practical.

### Chromium layer and ABI

Paths in the first column are under [`engine/src/jaal/`](../engine/src/jaal) unless they name another directory.

| File | Mac disposition and source |
| --- | --- |
| `BUILD.gn` | **Adapt.** Gate `//ui/aura` on `use_aura` or the Windows sources that need it. Add Mac Objective-C++ sources and AppKit/Remote Cocoa dependencies under `is_mac`. Use [ArdiaCore BUILD][core-build] as a dependency reference. Write jaal's source list and keep the Windows DWM linkage. |
| `browser_window.cc`, `browser_window.h` | **Adapt.** Keep Views widget, `PageArea`/`WebView`, browser hooks and tab/dialog ownership. Move HWND parent, z-order, DWM backdrop, TSF focus, wheel reroute and Aura pre-target registration into the Windows path. Add a small `.mm` adapter that gets the widget's `GetNativeNSWindow()`, attaches GPUI `NSView` children to a host view, and lays out each in AppKit points. Borrow Ardia-authored embedding and input patterns from [window host][window-host], [Remote Cocoa][host-patch], [keyboard][core-keyboard] and [hosted GPUI][gpui-host]. Write jaal's view ordering, visibility, ownership and responder bridge. Convert between top-left Views coordinates and AppKit coordinates once, account for backing scale, and defer focus and geometry changes that would re-enter GPUI. Use system title-bar buttons and move behavior first. Test Chromium's background blur under the command bar first. Test in-window `NSVisualEffectView` as a fallback if it actually samples the page. Use an owned `NSPanel` for a menu or preview that crosses the window edge. |
| `engine.cc`, `engine.h` | **Adapt.** Keep the table, async events, browser and tab services and generation checks. On Mac, return the borrowed `NSWindow *` from `window_native_handle` via Objective-C++ and implement attach/update/detach/focus/drag via the window adapter. Tie keep-alive and drain to one quit path and route OS opens to the existing profile and pending URL queue. Use the [Ardia lifetime][lifetime] and [App URLs][app-urls] logic as Apache candidates for small lifecycle pieces. Write the jaal hook and preserve the Windows callback contract. |
| `main_delegate.cc`, `main_delegate.h` | **Adapt.** Keep browser-process gating, ABI checks before profile open and the posted UI start. Resolve a fixed bundle-relative dylib from an absolute `NSBundle` framework directory. Extend browser startup with the selected AppController hooks and native menu handling. Start with Chromium's controller for system duties and intercept only jaal's open, reopen and quit cases. Use [Ardia's stand-in][lifetime] as the fallback reference if stock methods assume BrowserView or refuse the lifecycle. Keep any copied stand-in pieces Apache-attributed and cover each selector Chromium actually uses at this pin. |
| `downloads.cc`, `downloads.h` | **As-is.** Chrome DownloadManager and command plumbing. Check Finder reveal/open and download confirmation against the actual Mac app. [Ardia downloads][downloads] is a behavioral reference. |
| `extensions.cc`, `extensions.h` | **As-is for service and observer code.** Check native popup anchoring, install prompts and keyboard accelerators with the hosted Mac widget. Use [Ardia popup guard][popup] and [native messaging sync][native-messaging] as references if needed. Write fixes against the 156 window and profile code. |
| `import_sources.cc`, `import_sources.h` | **Adapt.** Keep common JSON and SQLite readers and fake roots. Replace the Windows AppData/Store/ProgID discovery with `~/Library/Application Support` paths, bundle IDs and Launch Services, and Mac profile-lock reporting. Use [Ardia import definitions][import] for source locations and Arc/Firefox fixture shape. Write jaal's C++ mapping. Windows encryption labels and DPAPI logic are Windows-only. Keep CSV as the alpha password path and report unavailable reads explicitly. |
| `importer.cc`, `importer.h` | **As-is for staging, progress and import writes.** Exercise Chromium's Firefox importer and CSV services at the 156 pin. Add Mac Arc/sidebar paths through the source adapter and check Mac temp copies and profile paths with fixtures. [Ardia import readers][import-readers] are a format reference. |
| `location_bar.cc`, `location_bar.h` | **As-is.** Keep the Chromium location-bar adapter and prompt anchor. Recheck coordinate conversions and the native bubble parent. [Ardia autofill handler][autofill] is a reference if parent lookup fails. |
| `modal_dialog_host.cc`, `modal_dialog_host.h` | **As-is at the Views boundary.** Confirm the active page parents native tab-modal sheets and delivers close/cancel. [Ardia dialog host][dialogs] is the Mac reference. |
| `suggestions.cc`, `suggestions.h` | **As-is.** Autocomplete/TemplateURLService stays in Chromium. Test selection and typed input on Mac. [Ardia search services][suggest] are a reference. |
| `toolbar_button_provider.cc`, `toolbar_button_provider.h` | **As-is for synthetic Views anchors.** Verify password, autofill and extension bubble anchors on a real Mac window. [Ardia popup guard][popup] is useful if Chromium asks for a missing toolbar. |
| `hooks.h` | **Adapt only for new hooks.** Keep null defaults and typed function pointers. Write small Mac lifecycle and hosted-view hooks rather than replacing the Chrome window layer. |
| `engine/public/jaal_engine.h` | **As-is ABI; document the Mac handle semantics.** The header already describes NSWindow and NSView as opaque pointers. Preserve the function-table prefix, error codes, borrowed lifetime, UI-thread rules and deferred callbacks. Use a minor append only if a required platform capability needs a new entry. Check C size/alignment and Rust bindgen output on arm64-darwin as well as Windows. Ardia's [C exports][ac-api] are a boundary reference. |
| `crates/jaal-engine-sys/src/lib.rs`, `bindings.rs`, `crates/jaal-engine/src/lib.rs`, `tests.rs` | **As-is apart from Mac handle docs and tests as required.** Rust wraps the existing table and uses main-thread-only handles. Its `NativeView` already describes NSView. Keep jaal's existing function-table calls. Check wrong-major and short-table handling and the Mac success path for pointer-bearing calls. |
| `crates/jaal-ui-hello/src/lib.rs` | **As-is for Mac M1.** This UI calls the table without GPUI. Build the good and `wrong-abi` variants as arm64-darwin dylibs for isolated bundle tests. |

### Chromium patch series

These dispositions cover every entry in [`engine/patches/series`](../engine/patches/series). The plan keeps one ordered series and puts platform guards in the affected code.

| Patch under `engine/patches/jaal/` | Mac disposition |
| --- | --- |
| `chrome-dll-links-jaal.patch` | **As-is initially.** It already adds `//jaal` in the Mac framework dependency block as well as Windows. Check both targets after adding the platform sources. [Ardia wiring][core-apply] |
| `chrome-main-jaal-delegate.patch` | **Adapt.** Move the include out of the Windows-only block or include it for both supported hosts. Gate the delegate selection to Mac/Windows if other targets are kept. [Ardia hook][core-apply] |
| `browser-main-parts-hook.patch` | **As-is.** Common Chrome extra-parts registration. Verify Mac callback order and keep-alive at M1. [Ardia main parts][delegate] |
| `shell-launch-hook.patch` | **Keep existing Windows behavior and write the Mac counterpart.** Its caller is common, but the handler is installed only on Windows. Accept AppKit open URLs/files and Dock reopen, including cold launches, and funnel them into one jaal path. [Ardia app events][platform] · [App URLs][app-urls] |
| `webui-browser-enabled-hook.patch` | **As-is.** The common Chrome guard lets jaal use toolbar-less windows. Check it only takes effect in the browser process. |
| `browser-window-factory-hook.patch` | **As-is initially.** Verify the Mac normal-window factory reaches the hook and returns the jaal Views widget. Check that Chrome still owns other window types. |
| `webui-browser-page-flag-only.patch` | **As-is.** `chrome://webui-browser` must fail to open without crashing. |
| `skip-extension-post-install-dialog.patch` | **As-is.** Verify the installed event and the GPUI UI on Mac. |
| `skip-last-window-in-closed-tabs.patch` | **As-is.** Test close-last versus quit, reopen and session restore, including Dock reopen. |
| `discarded-tab-is-unloaded.patch` | **As-is.** Check extension status and activation/reload. Ardia's [Mac discard patch][discard] concerns separate pagehide behavior. |
| `background-windows-never-activate.patch` | **Windows-only.** HWND message handler. Use the Mac background window and activation policy path for tests. [Ardia Mac background guard][background] |
| `address-promo-without-browser-view.patch` | **As-is.** Check anchored autofill and the Mac prompt paths. |
| `branding-jaal.patch` | **As-is for shared naming.** Verify product, helper, framework and bundle names generated by GN. Set jaal-specific bundle ID and persistent Safe Storage names in the Mac work. Use [Ardia Safe Storage naming][safe-storage] as a reference only. |
| `app-icon-jaal.patch` | **Windows-only.** It patches the Windows `.ico`. Add jaal's own `.icns` with the correct plist and icon resources for the Mac bundle. |

Three source-level failures explain the workflow's `//jaal` note. The delegate include is under `BUILDFLAG(IS_WIN)` while the Mac branch instantiates the delegate. `BUILD.gn` and `browser_window.cc` pull in Aura unconditionally even though Chromium's `use_aura` excludes Mac. The unguarded `AddPreTargetHandler` takes an Aura window, whereas the Mac widget returns a wrapper around an NSWindow. Fix those before spending a Depot run. The unsupported handle and attach APIs, GPUI's default `run_embedded` panic, the unproven dylib lookup, and the packaging manifest's null slot are separate later gates. Compile both the C++ target and the Rust UI. The workflow currently lets the UI build fail and still attempts the engine. [Known failure notes](depot.md#what-fails) · [Delegate patch](../engine/patches/jaal/chrome-main-jaal-delegate.patch) · [GN target](../engine/src/jaal/BUILD.gn) · [GPUI platform trait](../third_party/gpui/src/platform.rs)

### GPUI, setup and the updater

| jaal file or patch | Mac disposition and source |
| --- | --- |
| `crates/jaal-ui/src/lib.rs`, window creation in `shell.rs`, `command_bar.rs`, `find_bar.rs`, `menu.rs` and `shell/site_panel.rs` | **Adapt the attachment path.** `native_view()` already accepts AppKit raw handles. An NSView taken from a GPUI-owned top-level window is still tied to that window's lifecycle. Add a hosted GPUI view on the engine NSWindow, using [Ardia hosted view][gpui-host] as the reference. Share the Windows-independent UI and view rectangles. Write the Mac sidebar/overlay clipping and responder lifecycle, and check close during queued resize. |
| `shell.rs`, `text_input.rs`, edit and navigation shortcuts | **Adapt.** Port both GPUI bindings and the Chromium reserved-shortcut table. Preserve Chromium's normalized key codes and convert the command modifier consistently. Use native menu equivalents and AppKit responder rules for Cmd-Q, Cmd-W, Cmd-L and copy/paste. Keep Ctrl-Tab where intended. Check Option and IME composition, mouse and trackpad scroll and text input with focus in both halves. [Hosted input][host-input] · [Mac menu][mac-menu] |
| `shell.rs` window controls, `look.rs`, `motion.rs`, `library.rs` | **Adapt platform behavior.** Use Mac traffic lights, full screen and native dragging, a Mac backdrop only where it can be composited, the system Reduce Motion preference and the user's timezone for history groups. Most data and rendering logic stays. [Ardia native window style][mac-engine] · [Reduce Motion helper][contrast] |
| `onboarding/mod.rs`, `first_run.rs`, `import.rs`, `steps.rs`, `import_hook.rs` | **Adapt.** Keep the wizard and import state. Add inactive presentation for a Mac test setup window, fix copy for default browser and Dock actions, and run the fake-import and real fixture flows. Exercise first run, completion and relaunch in one disposable profile. [Ardia background guard][background] · [Setup][system-setup] |
| `onboarding/sound.rs`, `Cargo.toml` | **As-is for synthesized sound.** It uses cpal, so the Mac output backend is Core Audio. Keep the Windows target-only dependency section and add Mac bindings only for native glue. Check first play, mute, output-device failure and silent automation. Test audible playback in a real session. |
| `onboarding/system.rs` | **Adapt.** Win32 known folders, shell execution, recycle bin and registry stay Windows-only. Use macOS Downloads lookup, Finder/NSWorkspace launch and trash, and Launch Services default-handler status. Register `http`/`https` and applicable document types in the app's plist. Route UI through the system's supported default-browser prompt. Use [Ardia system probe][system-probe], [setup][system-setup] and [platform wrapper][platform] as Apache candidates, and write jaal's wrapper and background guards. |
| `onboarding/browser_icon.rs`, `icons.rs` | **Adapt installed browser icons; keep common icon assets.** Registry and Windows shell extraction stay Windows-only. Locate installed apps by bundle ID and obtain `NSWorkspace` icons. Port the relevant [Ardia AppKit image conversion][native-ui] or [app icon lookup][app-icons] with attribution. Keep the fallback for absent apps and verify an actual installed icon. |
| `third_party/gpui/src/app.rs`, `platform.rs`, `platform/mac/platform.rs`, `platform/mac/window.rs` | **Adapt.** Replace the Mac embedded panic with attach-once support. Reuse Chromium's existing NSApp and main queue, keep GPUI state and display callbacks alive, and observe host teardown. Port the small pieces from [attached platform][gpui-mac] and [hosted window][gpui-host] into jaal's GPUI 0.2.2 layout while retaining the upstream GPUI notices. Use the version-matched native type and Objective-C crate APIs. Write any additional responder/lifetime work against jaal's ownership model. |
| `third_party/gpui/src/platform/windows/{platform,events,window,directx_renderer}.rs` | **Windows-only.** Embedded Win32 pump setup, duplicate `WM_CHAR` handling, child focus/IME/DPI/wheel, `WM_MOUSELEAVE` and DirectComposition z-order keep their current paths. Mac uses AppKit equivalents above and GPUI's own exit tracking. |
| GPUI `scene.rs`, `platform.rs`, `taffy.rs`, `Cargo.toml` and bake-off Metal code | **As-is.** Keep the common shadow clip, SVG conversion and build fixes. The Mac BGRA IOSurface path is bake-off code for offscreen pages. M2 uses native page views. Ardia's native-view erase is a separate compositing operation and can wait until a Mac layout test needs it. [jaal GPUI patch notes](../third_party/gpui/JAAL.md) |
| [PR #53][updater-pr] `crates/jaal-launcher/src/{main,windows}.rs`, `engine/scripts/pack-update.ts` and Windows release workflow | **Windows launcher stays Windows-only.** It owns Windows registration, installer events and browser process launch. Reuse the version/feed policy and updater integration that can operate in the Mac browser process. Keep the Chromium stub as the bundle's plist entry point. Write Mac lifecycle, install detection and packaging, with update restart after Chromium has committed quit. Ardia uses Sparkle, which is a packaging and restart reference. [Ardia release script][release] |

## Build and package

### Chromium and Rust

- Prove stock arm64 Chromium at the jaal lock first. Use Xcode with the pinned macOS 26.5 SDK or a compatible newer SDK and a working Metal compiler. The Depot workflow selects Xcode 26.6 and fetches the separate Metal toolchain if needed. Chromium's pinned GN file defaults to deployment target macOS 13. Treat the actual minimum supported OS as a release decision and test on it. An SDK version describes the build environment, while the deployment target and APIs determine runtime support. [Chromium Mac build instructions][chromium-mac] · [Workflow](../.github/workflows/engine-macos.yml)
- For the first Mac engine loop, add a dev args file with `target_os="mac"`, `target_cpu="arm64"`, `is_debug=false`, `is_component_build=false`, `is_official_build=false`, `chrome_pgo_phase=0`, `use_thin_lto=false`, and `symbol_level=0`, `blink_symbol_level=0`, `v8_symbol_level=0`. Use a separate build directory and add symbols selectively for diagnosis. A component build is an optional fast-link diagnostic build. Keep the single-framework build for bundle acceptance.
- Use [`macos-arm64-release.gn`](../engine/args/macos-arm64-release.gn) for alpha candidates. It selects official, non-component, PGO phase 2, Chrome codecs and no ThinLTO. [`macos-arm64-official.gn`](../engine/args/macos-arm64-official.gn) adds ThinLTO. Budget the link only after the release variant works. `sync.ts` fetches the lock and Chrome/V8 PGO data. Ardia's GN file is also official, PGO and non-component, with its own branding and service changes. Keep jaal's GN policy and review each setting independently. [Ardia GN args][gn] · [Ardia build spec][build-spec]
- Build with `cargo build --locked --release -p jaal-ui --target aarch64-apple-darwin`. This puts `libjaal_ui.dylib` under `target/aarch64-apple-darwin/release/`. The existing native runner command without `--target` uses `target/release`. Make the UI step required for an installable artifact and record source SHA, Rust target and ABI together. Check both exported UI symbols with `nm -gU`, arm64 with `file`, and dylib dependencies with `otool -L`. Build both the hello UI and production UI against the same engine lock.

### Bundle, signing and updates

Proposed jaal layout, using Chromium's generated name for the framework and helpers:

```text
jaal.app/Contents/
  Info.plist
  MacOS/jaal
  Frameworks/
    libjaal_ui.dylib
    <Chromium-generated framework>/
      Versions/Current -> <version>
      Versions/<version>/Helpers/<helper apps>
  Resources/
```

Use the Mac Chromium launcher as built. Have the browser process resolve the dylib through the outer app's Frameworks directory and keep it alive after loading. The UI receives the API table as an argument and has no framework link dependency. Update the archive manifest to record `jaal.app/Contents/Frameworks` as the slot. Stage a fresh bundle when swapping the UI. Keep tar archives for the engine and preserve modes and symlinks through extraction. The current Mac `package.ts` already uses verbatim symlinks but sets the UI slot to null and rejects `--ui` for a Mac app. Add a separate final staging/signing step and verify the staged app after extraction. [Chromium launcher][chromium-launcher] · [jaal package script](../engine/scripts/package.ts)

Ardia puts the Rust executable in `Contents/MacOS/ardia`, copies the versioned framework with helpers to `Contents/Frameworks`, and sets its rpath there. Its GPUI is built into the executable. Its dev script ad-hoc signs the staged bundle. The release scripts sign nested Mach-O code and helpers, then sign the framework and app, notarize distribution artifacts and make a `ditto` ZIP plus a drag-to-Applications DMG. Use these scripts as references for bundle layout, signing order and artifact creation. [App staging][bundle] · [Export signing][sign] · [DMG and ZIP][dmg] · [Notarize][notarize]

For jaal's alpha, “no signing” means no Developer ID or notarization. Keep the Apple Silicon linker signatures and ad-hoc sign the staged nested code and the app after modifying the bundle, inside out. Preserve Chromium helper entitlements where needed and verify them after packaging. Keep the Chromium sandbox enabled. Run `codesign --verify --deep --strict` and record Gatekeeper assessment with `spctl --assess --type execute --verbose=2`. Verify a fresh download on a separate tester account using Apple's supported local approval flow where available. Ad-hoc builds can face quarantine and Gatekeeper prompts. Set the app bundle ID and Safe Storage service/account now, and test passwords and cookies across two packaged versions on a disposable profile. A Developer ID transition needs its own seeded-profile and keychain test. [Apple distribution guidance][apple] · [Apple Gatekeeper changes][gatekeeper]

For Velopack, start from the already assembled `.app` and a pinned `vpk` on the Mac. Proposed invocation once the bundle and integration exist:

```sh
vpk pack --packId jaal --packTitle jaal --packVersion "$(cat VERSION)" \
  --packDir stage/jaal.app --runtime osx-arm64 --channel mac-arm64-alpha \
  --outputDir dist/mac-arm64
```

Confirm the runtime identifier and flags with that pinned CLI. The plist supplies the entry executable and Velopack adds its update infrastructure to the bundle. Verify the final app and all helpers in the emitted ZIP and full package. If the packaging tool adds files after the app was signed, do the final signing before producing release payloads, with a signing hook or a staged bundle workflow supported by that version. Re-signing a ZIP after generating update packages would leave the two artifacts with different contents. Velopack can produce a portable ZIP and a `.pkg` installer. Offer the ZIP first for the ad-hoc alpha and test updates from a user-writable Applications folder. Give the Mac arm64 feed its own channel and asset names so PR #53's Windows manifests cannot collide in the same GitHub Release. Before advertising updates, test full A-to-B, a restart after staged update, one live browser instance, and restored tabs, settings, cookies and keychain-backed data. Keep profiles outside the app. For the `.pkg` milestone, verify Developer ID Installer signing and notarization separately from app signing. [Velopack Mac packaging][velopack] · [Signing][velopack-sign] · [Release channels][velopack-channels]

## Milestones and pass/fail checks

Run automated Mac checks in a logged-in WindowServer session with fresh profiles under `target/profiles/`. Start the exact bundle executable and track the PID, use loopback-only CDP ports, time-bound each prompt, and quit every process the check launches. Use the Mac equivalent of `inBackground()` for noninteractive tests and confirm existing foreground windows keep focus. CDP verifies page and browser state. A small native AppKit/Accessibility or Quartz driver exercises window and input interactions that CDP cannot reach. An unlocked GUI session with permission to capture/input is required for those checks. Interactive native dialogs, VoiceOver and IME need a real GUI pass, including a second display if mixed scale is part of the claim.

| Gate | Pass/fail evidence on Mac | Estimated effort |
| --- | --- | --- |
| Mac M0. Stock Chromium and build wiring | Build stock `chrome` at the lock. Open a local fixture, record screenshot and renderer/helper processes with sandbox on, then close and verify a clean exit. On the port branch, `apply.ts` and `check.ts` agree and GN generates the Mac target. | 1–2 engineering days plus cold build time |
| Mac M1. Hello UI and lifecycle | Port the checks in [`acceptance.ts`](../engine/scripts/acceptance.ts). The good dylib opens one jaal Views window and one tab on the fixture. Missing and wrong-ABI dylibs fail before a new profile opens. Renderer/GPU helpers have no UI dylib mapping. Reject quit once through beforeunload, then accept it. Test Cmd-Q and Dock reopen after the last window closes. | 2–4 days |
| Mac M2. Hosted GPUI | Adapt [`acceptance-m2.ts`](../engine/scripts/acceptance-m2.ts). Render the sidebar and command bar, assert page, sidebar and overlay hit regions separately, type text once, and exercise reserved shortcuts from a page. Inspect real screenshots for the overlay, blur, resize, full screen and Retina placement. Test file picker and tab-modal prompt, VoiceOver, IME and page-to-sidebar focus. Sample the main-thread stack for Chromium's pump with GPUI callbacks. Check close with a pending redraw. | 4–8 days |
| Mac M3. Browser parity and setup | Port the common CDP/fixture pieces and replace Windows-only window/input helpers in `check-*.ts`. Run address, suggestions, sidebar/resize/side/compact, space swipe, site panel, find, popup close, drag, downloads, media, tools and prompts. Run restore and discard plus renderer crash recovery, then onboarding/import with fake source data and shell launch with cold/warm URL opens. Every check records a passing observable result or a named alpha exception. | 3–6 days |
| Mac M4. Extensions and release | Run extension install and shortcuts checks, a real Web Store install and action popup, and any alpha-required native messaging without touching personal profiles. Install the ZIP from a clean download and run the updater and seeded-data checks above. Run Windows checks after shared changes. Re-check first paint, scroll, idle memory and close/reopen on one machine before claiming performance. [Existing browser checks](../engine/scripts) | 2–5 days |

Plan for **12–25 engineering days for one engineer**, roughly **3–5 weeks** with build waits and Mac/Windows regression passes. This estimate assumes Apple Silicon only, the existing jaal Views window survives the port, and a tester alpha with the current feature set. As a review budget, expect roughly 1,500–3,500 added or changed lines across engine glue, GPUI, UI and packaging, and another 600–1,500 in Mac verification. These are scope estimates, with the biggest uncertainties in AppKit focus/close behavior, overlay composition and third-party signatures. Review Chromium patch churn against the [engine plan's budget](engine.md#where-the-code-lives). User-facing parity and public distribution can expand the work.

## Mac development without the laptop

**Use the Mac mini for the daily loop if it has room for one persistent Chromium checkout.** Use an approved Depot run for a release candidate or a clean build. Between engine changes, rebuild just the Rust dylib and restage it in a known-good engine bundle. This keeps both the incremental Chromium objects and the GUI test environment local.

- **Depot.** [`engine-macos.yml`](../.github/workflows/engine-macos.yml) is manual and every run needs the developer's go. The current GitHub Actions runner integration requires an organization-owned repository. Use the setup in [`docs/depot.md`](depot.md) before dispatch. The workflow restores source by Chromium commit and build objects by commit/args file, applies and checks jaal, builds, archives and uploads engine, UI and log separately. The current runner lists 9 M4 cores, 17 GB job RAM and 400 GB disk. The repo's 5–8.5 h cold and 0.8–1.5 h warm estimates include setup and are unmeasured on Depot. At the listed $0.08/minute they imply about $24–41 cold and $4–7 warm before plan/cache effects. Leave ThinLTO off at first. Pass the archive and checksum to the Mac mini and run real GUI acceptance there. [Depot runner types][depot-runners] · [Organization requirement][depot-org]
- **Mac mini.** Check free APFS space and the Xcode/SDK first. Chromium's Mac docs describe a ~30 GB optional Git cache and a fetch of at least around 30 minutes even with a fast connection. They give no full build duration or total checkout-plus-output size. Ardia records about 45 GB total and about two hours for an earlier Chromium 156 compile/link on its own build host and settings. For the 16 GB mini, budget **120 GB free** for one checkout plus Xcode, build objects, staging and headroom, and **one overnight slot** for the cold dev build. Use **5–10 hours** as an initial compile/link planning estimate, with more time if memory pressure forces lower parallelism. This estimate uses the repo's Mac Depot model and Ardia's higher-memory build as context. Treat it as a reservation until the first build is measured. [Chromium Mac build instructions][chromium-mac] · [Ardia build measurements][build-spec] · [jaal Depot estimates](depot.md#cost-and-time)
- **Local commands after M0.** Install `depot_tools` on PATH and Xcode plus Metal on the mini. Keep Chromium separate from jaal. Set `JAAL_CHROMIUM_SRC` to an empty `~/dev/chromium-jaal/src` for the first sync. Run `bun engine/scripts/sync.ts`, `bun engine/scripts/apply.ts`, `bun engine/scripts/check.ts`, then `bun engine/scripts/build.ts --args macos-arm64-dev --out MacDev --jobs 4` once that args file exists. Record peak swap, disk and elapsed time and tune the job count on the actual machine. Keep the checkout warm. For local automation use Chromium's `--use-mock-keychain` and `--disable-features=DialMediaRouteProvider` when appropriate to avoid blocking permission dialogs. Use the ordinary keychain in the separate credential persistence check. If the mini lacks disk space, use approved Depot builds and keep the mini for dylib iteration and window checks.

## What the Ardia memory changes mean for Windows

The [memory commit][memory] reports a reduction in Mac browser-process physical footprint for Ardia's workload. Its default `BGRA8Unorm` drawables, conditional 16-bit glow, idle 1×1 drawable parking after two seconds, 512×512 Metal atlas tiles and a smaller shared instance-buffer pool apply to its Metal renderer. The framework weak link changes which macOS image pages dyld can share. jaal's Windows path uses DirectX/DirectComposition with DXGI swap chains, and the Chromium launcher owns its DLL load path. jaal's renderer already uses the 8-bit `DXGI_FORMAT_B8G8R8A8_UNORM` render target. The Mac format change has no corresponding format change on Windows. Only consider Windows buffer/atlas retention work after a local profile shows a cost and a real-tab reopen test checks the first frame after idle. Encoded thumbnails, bounded decoding and eviction on tab close can be useful on either platform if jaal starts retaining enough thumbnail data to measure. Port the Mac renderer changes separately after M2, then measure private memory and GPU resources, first frame after idle, and resize behavior with a fixed workload. [jaal DirectX renderer](../third_party/gpui/src/platform/windows/directx_renderer.rs) · [Ardia Metal renderer][metal] · [Ardia atlas][atlas] · [Drawable parking][parking]

## Decisions before implementation or distribution

1. Confirm the earliest macOS version to test for the Apple Silicon alpha and identify a machine or VM that runs it.
2. Choose the initial tester distribution. The recommended first cut is an ad-hoc ZIP. Decide if Velopack restart/update and the Gatekeeper download path block alpha or can follow it.
3. Choose the stable bundle ID and Safe Storage service/account strings before saving real alpha data.
4. Confirm free disk for the Mac mini engine loop and decide whether to move the GitHub repo to an organization for Depot. Paid runs still need approval individually.
5. Set any alpha exceptions up front, particularly full extension/native messaging parity on an ad-hoc app and interactive IME, VoiceOver and mixed-display coverage.

[pin]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/build/helium-pins.ini
[main]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/main.rs
[boot]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/boot.rs
[architecture]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/.agents/guides/architecture.md
[bridge-build]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-engine/build.rs
[mac-engine]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-engine/src/macos/mod.rs
[loader]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-engine/src/loader.rs
[app-build]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/build.rs
[ac-api]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/chromium/src/chrome/browser/ardia/public/ac_engine.h
[bridge]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-engine/src/macos/bridge.mm
[api]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/spec/engine/api.md
[core-entry]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ardiacore_engine.mm
[core-apply]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/apply.sh
[ardia-layer]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-ardia-layer.patch
[delegate]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_main_delegate.cc
[lifetime]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_lifetime.mm
[app-urls]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_app_urls.mm
[platform]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-engine/src/macos/platform.rs
[profile-hook]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-profile-acquired-hook.patch
[gpui-platform]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_platform/src/gpui_platform.rs
[gpui-mac]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_macos/src/platform.rs
[reconcile]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/reconcile.rs
[core-window]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ardiacore_window.mm
[window-host]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_window_host.mm
[shell]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/shell.rs
[gpui-host]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_macos/src/window/hosted.rs
[host-patch]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-window-hosted-mac.patch
[window-tabs]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_window_host_tabs.mm
[ui-window]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-ui/src/window/browser_window.rs
[native-views]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_macos/src/window/native_views.rs
[gpui-window]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_macos/src/window.rs
[metal]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_apple/src/metal_renderer.rs
[engine-guide]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/.agents/guides/engine.md
[build-spec]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/spec/engine/build.md
[win-spec]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/spec/engine/build-windows.md
[ci-spec]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/spec/engine/ci.md
[series]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/series
[notice]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/NOTICE
[apache]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/LICENSE.Apache-2.0
[gpui-license]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/LICENSE
[selector]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/series.py
[cef]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-cef-carryover-mac.patch
[ungoogled]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-ungoogled-disable-default-extensions.patch
[core-build]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/BUILD.gn
[core-keyboard]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_browser_window_keyboard.mm
[downloads]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/chromium/src/chrome/browser/ardia/ac_downloads.cc
[popup]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-action-open-popup-without-active-tab.patch
[native-messaging]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/native_messaging.rs
[import]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/import.rs
[import-readers]: https://github.com/ardia-browser/ardia/tree/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/import_readers
[autofill]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_autofill_bubble_handler.mm
[dialogs]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/ardiacore/src/ardia/core/ac_window_host_dialogs.mm
[suggest]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/chromium/src/chrome/browser/ardia/ac_search_suggest.cc
[discard]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-mac-discard-keeps-pagehide.patch
[background]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-background-instance-no-default-handlers.patch
[safe-storage]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/chromium-safe-storage-name.patch
[host-input]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/hosted_input.rs
[mac-menu]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-engine/src/macos/menu.rs
[contrast]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/system_contrast.rs
[system-setup]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/system_setup.rs
[system-probe]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/system_probe.rs
[native-ui]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/native_ui.rs
[app-icons]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/crates/ardia-app/src/app_icons.rs
[release]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/scripts/release.sh
[gn]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/engine/patches/build/gn_defines.sh
[bundle]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/scripts/build-gpui-macos.sh
[sign]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/scripts/release/export-sign.sh
[dmg]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/scripts/release/package.sh
[notarize]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/scripts/release/notarize.sh
[atlas]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_apple/src/metal_atlas.rs
[parking]: https://github.com/ardia-browser/ardia/blob/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f/third_party/gpui/gpui_macos/src/window/drawable_parking.rs
[ardia]: https://github.com/ardia-browser/ardia/tree/40d77a2b050a7367ddbc5edd3743ee8c9907ae3f
[memory]: https://github.com/ardia-browser/ardia/commit/e53581b1ff733f94fbbca1837cbeacb024989955
[updater-pr]: https://github.com/kausthubh-coder/jaal/pull/53
[chromium-mac]: https://chromium.googlesource.com/chromium/src/+/main/docs/mac_build_instructions.md
[chromium-launcher]: https://chromium.googlesource.com/chromium/src/+/8954d18543712dc11b97c3aca0a6e714aa2d7dcd/chrome/app/chrome_exe_main_mac.cc
[apple]: https://developer.apple.com/macos/distribution/
[gatekeeper]: https://developer.apple.com/news/?id=saqachfa
[velopack]: https://docs.velopack.io/packaging/operating-systems/macos
[velopack-sign]: https://docs.velopack.io/packaging/signing
[velopack-channels]: https://docs.velopack.io/packaging/channels
[depot-runners]: https://depot.dev/docs/github-actions/runner-types
[depot-org]: https://depot.dev/docs/github-actions/overview
