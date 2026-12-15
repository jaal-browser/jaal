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

ABI 1.25 adds `open_agent_window` after the vault calls. It opens an inactive window in the dedicated `Jaal Agent` profile and creates that profile on first use. It accepts no profile or path argument. An accepted call replies once on the browser UI thread with `{"window":{"slot":N,"generation":N}}` or an error.

ABI 1.27 appends the browser live-view calls after `history_delete_url` at 1.26. The action and user-edit event payloads are in [jaal_events.h](../engine/public/jaal_events.h). Call `browser_lease_changes` while the lease is paused. Use the epoch from `browser_lease_resume` for later calls. ABI 1.28 lets `rewind_read_page` return a 960 px WebP.

ABI 1.29 adds `adblock_get` and `adblock_set`, the switch for the built-in uBlock Origin in a window's profile. See [the Helium plan](engine-helium.md#built-in-ublock-origin).

ABI 1.30 marks a tab a leased page opened with the opener's lease epoch in `JAAL_EVENT_TAB_INSERTED`, and appends `vault_fill_value(tab, epoch, ref, value, reply)`. It types a value the app holds, such as a code from a message, into one text field, password fields included, without submitting. It seals the tab once typing starts, masks that field until the page goes, and replies `{status}`: `filled`, `stale_ref`, `unsupported_target`, `wrong_site` (also any plain `http://` site but localhost), `locked` or `failed`.

ABI 1.30 also adds sub-profiles ([sub_profile.cc](../engine/src/jaal/sub_profile.cc)). `sub_profile_open(window, out_window)` opens an unfocused window whose tabs have cookies and storage of their own, apart from the user's and from every other sub-profile's. Leases and vault fills work there, with the regular profile's saved passwords and vault lock. `sub_profile_close(window)` closes every window of that sub-profile without asking its pages. Its data goes when its last window closes, however that happens. The app keeps the window handle to badge its tabs, and runs any idle timeout itself.

ABI 1.31 lets several tabs of one site hold guarded leases at once. Each page has its own request guard. The site's service workers share one ([site_worker_guard.cc](../engine/src/jaal/site_worker_guard.cc)), which stays until the last guarded tab of that site in that profile lets go. A worker's write is asked once, through the leased tab the agent used last. If that lease ends first, the write stays held and is asked again through another. Older engines refuse a second guarded lease on the same site.

ABI 1.31 also holds an agent's downloads ([agent_files.cc](../engine/src/jaal/agent_files.cc)). A page is the agent's from the agent's input until the user's own, so a download it starts long after a click, after the lease ended, or in a tab it opened still counts. The download waits before Chromium gives it an ID, a list entry or a file, as `JAAL_EVENT_BROWSER_APPROVAL` with `kind: "download"`, and `browser_approval_resolve` answers it. The event's `file` has the `name`, `type`, `host` and, when the server gave one, `size` in bytes, and `fields` has the same for the card. Its `url` has no query, since that can carry a token. Any file type on Chromium's dangerous list for the system, such as an exe, msi or script, is refused: the event has `outcome: "refused"` and `reason: "program"`, and its ID can't be approved. With no guarded lease left to ask through, the download is dropped. `browser_open_leased` with a URL that downloads keeps its lease until the user answers, then ends it.

No file dialog opens for an agent's page either. A file input sends the same event with `kind: "upload"` and `upload` `{multiple, accept}`. ABI 1.31 appends `browser_upload_supply(tab, epoch, request_id, paths_json, reply)` for the files the user then picks in jaal, as a JSON array of absolute paths. It replies `{status}`: `supplied`, or `missing_file` with the upload still held. `browser_approval_resolve` with 0 cancels an upload and refuses 1, so an approval alone never hands over a file. The app must never pass on a path an agent named. Folder uploads and the File System Access pickers are refused with `reason: "unavailable"`, because the first gives away more than a card can show and the second gives lasting access.

On a background tab, `browser_screenshot` waits for a submitted frame and copies the page surface at up to 1,024 pixels on the long edge. It never activates the tab. The engine cancels a stalled capture after three seconds and keeps the lease open.

From ABI 1.31 a visible page can appear on its approval card. While an approval is pending, hidden or covered tabs refuse pictures, as do visible tabs with a pending upload or held form navigation. The card stays open without a picture. Reads and actions stay refused until the user answers.

## The vault

ABI 1.24 adds agent sign-in ([docs/ai.md section 6](ai.md#6-the-vault)). The engine fills secrets into the page itself. No call, reply or event carries a password, a one-time code, a passkey or a cookie, and GPUI never holds one. GPUI owns the policy: grants, per-login rules, the picker, the approval card and the log. The engine owns the secrets and refuses a fill that its own checks don't allow, whatever GPUI asked.

| Call or event | Does |
|---|---|
| `vault_list_accounts(tab, epoch)` | The saved logins that may fill the leased tab, with the sign-in field's box for the picker. JSON: `{origin, form, field: {x, y, width, height}, accounts: [{id, username, label, source}]}` |
| `vault_list_logins(window)` | Every saved login in the profile, for Settings: `[{id, origin, username, label}]` |
| `vault_fill(tab, epoch, account_id, submit, reply)` | Fills one login, submits it when `submit` is 1, seals the tab, and replies `{status}` |
| `vault_clear(tab, epoch)` | Empties every field the vault filled in the document, after a failed sign-in |
| `vault_seal_state(tab)` | 1 from a fill until the tab leaves the filled document |
| `vault_authenticate(window, reason, reply)` | Windows Hello through Chrome's `DeviceAuthenticator`; replies `{ok}` |
| `vault_lock(window)` | Locks the profile's vault: fills answer `locked` until `vault_authenticate` succeeds |
| `JAAL_EVENT_VAULT_SEAL` | `tab` and `active` (1 sealed, 0 unsealed) |
| `JAAL_EVENT_VAULT_LOCKED` | `window`; the vault locked because the user locked Windows or called `vault_lock` |

The native side lives in `engine/src/jaal/vault.cc`, one `WebContentsUserData` per tab beside `BrowserService`. It needs no Chromium patch and no shared header change. Its deps are public targets: `//components/password_manager/content/browser`, `//components/password_manager/core/browser/actor_login:frame_util`, `//chrome/browser/device_reauth` and `//ui/base/idle`. The browser service asks `VaultTab::IsSealed` while it builds a snapshot.

- **Which logins.** `ContentPasswordManagerDriver::GetForRenderFrameHost` on each frame, then the `PasswordManager`'s form managers. A login qualifies when `password_manager_util::GetMatchType` is `kExact` or `kAffiliated`. PSL and grouped matches never fill, as in actor login.
- **Which frame.** `actor_login::IsValidFrameAndOriginToFill`: the primary main frame or a same-site child, never a fenced frame or one under a cross-origin ancestor. The main frame must be potentially trustworthy (HTTPS or localhost).
- **The check before the fill.** The tab's lease epoch must match, the committed origin must be the one `vault_list_accounts` reported, and the login must be one of the sign-in form's best matches with match type `kExact` or `kAffiliated`. The form fetcher already resolved affiliations for that origin, so the engine doesn't ask `AffiliationService` again. A moved page answers `wrong_site`, a login that isn't a match `no_account`, and neither fills anything.
- **Filling.** `PasswordManagerDriver::FillField` with `FieldPropertiesFlags::kAutofilledActorLogin` for the username and password. `TriggerFormSubmission` is Android-only, so a submit runs a script in Chrome's isolated world that clicks the filled form's submit button, or calls `requestSubmit()` when it has none. The script sees which fields hold text, never the text. A username-first form fills the username, and the next `vault_fill` on the same origin fills the password.
- **Status.** After a submit the engine looks at the page once a second for up to 10 seconds, skipping seconds while it loads. `signed_in`: no password field shows. `needs_code`: a field with `autocomplete="one-time-code"` shows. `needs_user`: a reCAPTCHA, hCaptcha or Cloudflare challenge shows, or the password field is still there after a navigation. `filled`: filled without a submit, no button or form to submit, or the password field still there and nothing navigated.
- **Seal.** From the fill until the primary page changes, the browser service's snapshot drops `value` from every text field whose value is masked bullets or whose name says password, passcode, one-time, OTP, verification code, security code or PIN, and marks it `"secret": true`. `browser_act` refuses `fill` on any `type=password` field with `Use sign_in`, sealed or not. The UI masks the same fields again and also refuses `read`, `find` and `screenshot` while sealed ([vault.rs](../crates/jaal-ui/src/vault.rs)).
- **Lock.** `vault_lock` and a locked Windows session lock every regular profile's vault. The engine polls `ui::CheckIdleStateIsLocked` every 5 seconds once a vault call has run.
- **Private profiles** answer `JAAL_ERR_DENIED` to every vault call.
- **One-time-code seeds** (A6b) sit beside the profile's logins, encrypted with OSCrypt. They aren't in 1.24.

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

The default uses a GPUI child for the sidebar and dedicated windows where needed. With overlay hit testing, the right sidebar reserves room for its widest popover. Opening a submenu keeps the child window stationary so Windows never presents the previous sidebar frame at a new origin. Only the visible controls take clicks and scrolls.

Set `JAAL_UI_OVERLAYS=gpui` or pass `--jaal-overlays=gpui` to put the other controls in the same full-window overlay on Windows. Both modes use ABI 1.15 and DirectComposition for hit testing. If overlay attachment fails, the sidebar falls back to resizing a regular child window for popovers.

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

### jaal Dev on Windows

Close Dev, then run `bun engine/scripts/dev-install.ts --engine <saved-engine-folder>`. The installer builds the UI, AI process and CLI. The Dev command lives at `%LOCALAPPDATA%\jaal-dev\Application\jaal.exe`. Installing Dev leaves PATH alone.

Dev starts with its own profile. To share normal jaal's profile, close both browsers, back up `%LOCALAPPDATA%\jaal\User Data` and append `--profile jaal` to the install command. The Desktop and Start menu shortcuts then open the same data as normal jaal. Both builds can change that data. Close one before starting the other, since Chromium can send a second launch to the running browser.

Updates remember the choice. Use `--profile dev` to switch the shortcuts back to `%LOCALAPPDATA%\jaal-dev\User Data`. Switching leaves both profile folders in place. Browser checks always use disposable profiles.

## Running the browser checks

A PR's browser checks run on a Depot Windows runner, not on the laptop. From the PR's worktree, after pushing:

```sh
bun scripts/pr-checks.ts --pr 159 --checks sidebar,favicons
bun scripts/pr-checks.ts --pr 159 --checks release --runner windows-2025
```

It dispatches [pr-checks-windows.yml](../.github/workflows/pr-checks-windows.yml) on the PR's head commit, waits, downloads the logs and screenshots to `target/pr-checks/<pr>/<run ID>/` and prints PASS, FLAKY or FAIL per check. It exits 0 only when every check passed. `--checks` takes a suite, one check or a comma list. The runner builds the UI on the engine of the release the workflow names (0.1.0-alpha.4 now; move `engine_release` and `engine_artifact` when a new engine ships), installs it with Velopack and runs `checks.ts --runner-desktop`. `--engine-run <id> --engine-artifact <name>` or `--engine-release <tag> --engine-artifact <name>` picks another engine. A PR whose engine inputs differ from that engine's commit fails at "Check the engine against this commit" with a "UI-only release refused" message; it needs a new engine build. Asking again for the same commit and checks cancels the earlier run. The default runner is `depot-windows-2025-8` (paid, $0.032 a minute) until the Depot plan ends on Dec 11 and the free, twice as slow `windows-2025` from then; [PR browser checks](depot.md#pr-browser-checks) has the timings. If the script stops, `--pr <n> --run <run ID>` waits for the same run again. Each run's job summary repeats the table.

Run checks locally only for quick iteration while editing. Build `jaal_ui.dll` with `bun run ui`, then mirror the engine so checks have their own UI DLL. The mirror links the saved engine built from this worktree's engine sources, or else the newest saved engine whose ABI covers this worktree's header, which is right for UI-only work.

```powershell
bun engine/scripts/mirror-engine.ts
$env:JAAL_ENGINE_OUT = (Resolve-Path target/engine-mirror).Path
bun engine/scripts/checks.ts
bun engine/scripts/checks.ts --only address-bar,sidebar --jobs 1
```

The mirror hardlinks a saved engine and copies the UI DLL. Never point checks at `out/Release`: the build rewrites `chrome.exe`, `resources.pak` and the V8 snapshot in place, so a running check would mix two builds. If replacing the DLL by hand, verify it is a separate file with `fsutil hardlink list`.

The Depot runner's browser window has a 764x524 client, so rows that fit on a laptop can fall below the fold there. Set `$env:JAAL_CHECK_WINDOW_SIZE = "780,532"` to open check windows at that size.

The suite runs on inactive Windows desktops with fresh profiles and separate ports. `--suite release` runs the short list a UI-only release uses. `--jobs auto` takes the machine's limit: on the laptop a quarter of the cores and at most three, since other worktrees share the slots; on a CI runner (`--runner-desktop`) half the cores, at most eight, and 1 GiB of memory per check. On a runner every check shares the runner's desktop, because Chromium's network service can fail to start on an inactive one. Checks still run side by side there because a browser check only posts input to its own windows and captures them with `print`. `accept.ts` refuses the win-input commands that act on the whole screen, such as `click`, `key`, `pixel` and `shot`, in any `check-*.ts`. It holds a slot in the heavy-job queue it shares with Rust and Chromium builds; a `check-*.ts` run on its own queues the same way. A failed attempt retries alone. Both `FAIL` and `FLAKY` return a nonzero exit. Logs under `target/profiles/check-runs/` point to each check's artifacts. Run `bun engine/scripts/check-daily.ts` separately for the live-site soak. It needs network access and at least 3 GiB of available RAM, and writes under `target/daily/`.

The following acceptance checks drive the foreground. Run one at a time with the desktop free. If a screen saver blocks input, use `engine/scripts/win-input.ps1 wake` before a run.

- M1 checks startup, ABI rejection and beforeunload. Build `cargo build -p jaal-ui-hello --release` and again with `--features wrong-abi --target-dir target/wrong-abi`, then run `bun engine/scripts/acceptance.ts`.
- M2 checks the real GPUI shell. Run `bun engine/scripts/acceptance-m2.ts` with the release UI built. For the stack sample, also build `cargo build -p jaal-ui --release --target-dir target/symbols --config "profile.release.debug='line-tables-only'"`. Logs and screenshots go to `target/acceptance/m2/`. Pass `--save-screens` to copy named screenshots under its `screens/` subdirectory.
- Glass checks that a space at 0% opacity shows the windows behind it, active or not, and that 100% paints solid. Run `bun engine/scripts/acceptance-glass.ts` with transparency effects on in Windows settings. Screenshots go to `target/acceptance/glass/`.
