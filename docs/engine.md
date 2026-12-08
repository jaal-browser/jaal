# Engine guide

Chromium owns the browser process, native Views windows, tabs and profiles. `JaalMainDelegate` loads `jaal_ui.dll` in the Windows browser process, checks the ABI before a profile opens, then posts GPUI startup to Chromium's UI thread. Helper processes skip the UI library. GPUI runs inside Chromium's message loop. See the [Mac port plan](engine-mac.md) for the AppKit path.

## The C API

[jaal_engine.h](../engine/public/jaal_engine.h) defines the only boundary between Chromium and GPUI. `jaal_engine_get_api(abi_major, struct_size)` returns a function table with a stable prefix. Append new functions for a compatible minor change. The Rust wrapper checks table size before using newer entries.

1. Call the API on the UI thread.
2. Post events and replies to the loop to avoid re-entering a GPUI update. The reserved-shortcut filter is synchronous and must return its decision inline. Defer a Views change if it can send GPUI a synchronous resize or focus message.
3. Handles use slots and generations. Stale handles return `JAAL_ERR_GONE`. Chromium tab and window IDs are separate from jaal handles.
4. Use C structs for frequent calls and JSON for infrequent data queries such as `extensions_list`. Follow the size/copy contract in the header.
5. Strings passed into a call are borrowed for that call. Event strings and bytes are borrowed until the callback returns. Copy data the recipient keeps. Use image IDs for the current icon of a tab or extension. ABI 1.17 adds `tab_favicon_copy` for a tab's PNG and `request_page_favicon` for a PNG from local history.
6. Chromium's tab model owns tabs, including popups, extension-created tabs and restored tabs. Follow its lifecycle events and preserve the real tab so its navigation state and opener survive.
7. Return `JAAL_ERR_UNSUPPORTED` for unimplemented capabilities. Keep other failures distinguishable with the status codes in the header.

Regenerate the [Rust bindings](../crates/jaal-engine-sys/src/bindings.rs) after a header change with `bun engine/scripts/bindgen.ts`. It needs `bindgen-cli` and libclang. Use `--check` to detect stale bindings.

ABI 1.21 adds guarded leases. `browser_open_leased` starts the lease before loading the URL in a background tab. `browser_screenshot` returns `{"png":"<base64>"}` through the reply callback. `browser_lease_pause` pauses agent input while preserving held requests. Resolve each browser-issued request ID once using its tab and lease epoch. See the [approval rules](ai.md) for covered requests.

## Where the code lives

| Path | Contents |
|---|---|
| [engine/chromium.lock](../engine/chromium.lock) | Chromium version and exact commit |
| [engine/src/jaal](../engine/src/jaal) | Browser window, startup, API, hook declarations and browser service adapters |
| [engine/patches/series](../engine/patches/series) | Ordered Chromium patches |
| [engine/args](../engine/args), [engine/scripts](../engine/scripts), [engine/test](../engine/test) | GN args, builds, checks and acceptance fixtures |
| [jaal-engine-sys](../crates/jaal-engine-sys), [jaal-engine](../crates/jaal-engine) | Generated C bindings and safe Rust API |
| [jaal-ui](../crates/jaal-ui), [jaal-ui-hello](../crates/jaal-ui-hello) | GPUI library and one-window test UI |

Keep the Chromium checkout outside this repo. On Windows it defaults to `C:\src\chromium\src`. Set `JAAL_CHROMIUM_SRC` to override it. Edit the jaal layer and patches here.

- Keep new behavior in the jaal layer. Use narrow `g_jaal_*` hooks in [hooks.h](../engine/src/jaal/hooks.h). A null hook keeps Chromium's behavior.
- Patching a widely included `content/public` header rebuilds most of `//content` when the patch is added and again when it is removed. Keep new hooks in `//jaal` headers.
- Apply patches in series order without fuzz. Replace binaries by path. Record provenance for upstream patches and drop a backport once the pin contains its fix.
- `bun engine/scripts/build.ts` runs `apply.ts` (copy the jaal layer, reapply the ordered patches from the lock) and `check.ts` (compare the checkout against that result) before it builds. `apply.ts` writes only files whose bytes change, because the build compares mtimes: a new mtime on the patched `BRANDING` alone recompiles about 200 Chromium files.

## Windows overlays

The default uses a GPUI child for the sidebar and dedicated windows where needed. Set `JAAL_UI_OVERLAYS=gpui` or pass `--jaal-overlays=gpui` to use the shared overlay on Windows. It requires ABI 1.15 and DirectComposition. If attachment fails, the window uses the default path.

- Chromium's Views HWND contains a `views::WebView` that hosts the active Aura page. Chromium keeps its native prompts, file pickers, tab-modal dialogs and extension popups.
- In shared mode, one transparent GPUI child HWND covers the client area. It draws the sidebar, command bar, find bar and in-window menus and popovers. The page stays in Views. GPUI leaves page pixels clear.
- GPUI publishes clipped hit regions with each completed layout. The child returns `HTCLIENT` over those regions and `HTTRANSPARENT` over bare page and shadow pixels. The GPUI child, Views host and Chromium page helper share the UI thread. The same regions guide wheel routing. Resize and DPI changes invalidate stale geometry.
- GPUI sends blur bodies and clips via `window_set_overlay_blurs`. Chromium blurs the page below them. GPUI draws tint and shadow above them. UI that extends beyond the browser window uses an owned popup.
- See the [GPUI patch notes](../third_party/gpui/JAAL.md) and [Ardia attribution](../third_party/ardia/NOTICE) before editing this integration.

Before changing the default, run the browser suite and M2 in both modes. Verify page input, focus, resize, scale changes, native prompt stacking and popup edges with real input and screenshots. Compare both modes on the same optimized engine with `bun engine/scripts/bench.ts --runs 5 --compare-overlays`. The benchmark writes under `target/bench/`.

## Build and ship

`bun engine/scripts/build.ts` builds `out/Release` on Windows. Use `--release` for the daily driver in `out/Daily`. Worktrees share one checkout, so a build first waits for the build slot: `--status` prints who holds it, the queue and the build's progress. A standalone `apply.ts` waits for the slot too. A successful build is saved under `C:\src\chromium\jaal-engines\<key>`, where the key hashes `engine/src`, `engine/public`, `engine/patches`, `chromium.lock` and the args file. The newest four are kept. The daily build expects Chrome and V8 PGO profiles. Fetch them through `sync.ts` for a new checkout. For an existing checkout, run these commands from the Chromium source root with `depot_tools` on PATH.

```powershell
python3 tools/update_pgo_profiles.py --target=win64 update --gs-url-base=chromium-optimization-profiles/pgo_profiles
python3 v8/tools/builtins-pgo/download_profiles.py download --depot-tools C:\src\depot_tools
```

`package.ts` writes `jaal-engine-<chromium>-<n>-<os>-<arch>.tar.gz`, its checksum and manifest. See [Depot](depot.md) for packaging, artifacts and the update feed.

For a local install, build `cargo build -p jaal-ui --release` and run `bun engine/scripts/install.ts`. Use the normal browser profile only for personal use.

## Running the browser checks

Build `jaal_ui.dll` with `bun run ui`, then mirror the engine so checks have their own UI DLL. The mirror links the saved engine built from this worktree's engine sources, or else the newest saved engine whose ABI covers this worktree's header, which is right for UI-only work.

```powershell
bun engine/scripts/mirror-engine.ts
$env:JAAL_ENGINE_OUT = (Resolve-Path target/engine-mirror).Path
bun engine/scripts/checks.ts
bun engine/scripts/checks.ts --only address-bar,sidebar --jobs 1
```

The mirror hardlinks a saved engine and copies the UI DLL. Never point checks at `out/Release`: the build rewrites `chrome.exe`, `resources.pak` and the V8 snapshot in place, so a running check would mix two builds. If replacing the DLL by hand, verify it is a separate file with `fsutil hardlink list`.

The suite runs on inactive Windows desktops with fresh profiles and separate ports. It holds a slot in the heavy-job queue it shares with Rust and Chromium builds; a `check-*.ts` run on its own queues the same way. A failed attempt retries alone. Both `FAIL` and `FLAKY` return a nonzero exit. Logs under `target/profiles/check-runs/` point to each check's artifacts. Run `bun engine/scripts/check-daily.ts` separately for the live-site soak. It needs network access and at least 3 GiB of available RAM, and writes under `target/daily/`.

The following acceptance checks drive the foreground. Run one at a time with the desktop free. If a screen saver blocks input, use `engine/scripts/win-input.ps1 wake` before a run.

- M1 checks startup, ABI rejection and beforeunload. Build `cargo build -p jaal-ui-hello --release` and again with `--features wrong-abi --target-dir target/wrong-abi`, then run `bun engine/scripts/acceptance.ts`.
- M2 checks the real GPUI shell. Run `bun engine/scripts/acceptance-m2.ts` with the release UI built. For the stack sample, also build `cargo build -p jaal-ui --release --target-dir target/symbols --config "profile.release.debug='line-tables-only'"`. Logs and screenshots go to `target/acceptance/m2/`. Pass `--save-screens` to copy named screenshots under its `screens/` subdirectory.
